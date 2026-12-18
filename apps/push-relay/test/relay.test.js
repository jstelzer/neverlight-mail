// The relay against a fake APNs: node --test (no dependencies).

import assert from "node:assert/strict";
import { beforeEach, test } from "node:test";

import { forgetProviderToken, MAX_CARRIED_BYTES, TOKEN_LIFETIME_SECONDS, providerToken } from "../src/apns.js";
import { fromBase64url, open, sealingKey, toBase64url } from "../src/capability.js";
import worker from "../src/worker.js";

const TOKEN = "ab".repeat(32);
const ORIGIN = "https://apn.example";

/** A throwaway .p8 and the public key that checks it. */
async function apnsKey() {
  const pair = await crypto.subtle.generateKey({ name: "ECDSA", namedCurve: "P-256" }, true, ["sign", "verify"]);
  const pkcs8 = new Uint8Array(await crypto.subtle.exportKey("pkcs8", pair.privateKey));
  const pem = `-----BEGIN PRIVATE KEY-----\n${btoa(String.fromCharCode(...pkcs8))}\n-----END PRIVATE KEY-----\n`;
  return { pem, publicKey: pair.publicKey };
}

let env;
let publicKey;
let sent; // what the fake APNs received
let apnsAnswer; // { status, reason }

beforeEach(async () => {
  forgetProviderToken();
  const key = await apnsKey();
  publicKey = key.publicKey;
  env = {
    RELAY_KEY: toBase64url(crypto.getRandomValues(new Uint8Array(32))),
    APNS_KEY: key.pem,
    APNS_KEY_ID: "KEY1234567",
    APNS_TEAM_ID: "TEAM123456",
    APNS_TOPIC: "com.neverlight.mail",
  };
  sent = [];
  apnsAnswer = { status: 200, reason: "" };
  globalThis.fetch = async (url, init) => {
    sent.push({ url, init });
    const { status, reason } = apnsAnswer;
    return new Response(status === 200 ? null : JSON.stringify({ reason }), { status });
  };
});

async function makeEndpoint(environment = "production", token = TOKEN) {
  const response = await worker.fetch(
    new Request(`${ORIGIN}/v1/endpoints`, { method: "POST", body: JSON.stringify({ token, environment }) }),
    env,
  );
  return { status: response.status, url: response.status === 201 ? (await response.json()).url : null };
}

function push(url, body, headers = { "content-encoding": "aes128gcm", ttl: "60" }) {
  return worker.fetch(new Request(url, { method: "POST", body, headers }), env);
}

test("an endpoint carries its device, and only the relay can read it", async () => {
  const { status, url } = await makeEndpoint("development");
  assert.equal(status, 201);
  assert.ok(url.startsWith(`${ORIGIN}/p/`));
  const capability = url.slice(`${ORIGIN}/p/`.length);
  assert.ok(!capability.includes(TOKEN), "the token is sealed, not in the path");
  assert.deepEqual(await open(await sealingKey(env.RELAY_KEY), capability), { environment: 2, token: TOKEN });
  const otherKey = await sealingKey(toBase64url(crypto.getRandomValues(new Uint8Array(32))));
  assert.equal(await open(otherKey, capability), null);
});

test("two endpoints for one device differ", async () => {
  const a = await makeEndpoint();
  const b = await makeEndpoint();
  assert.notEqual(a.url, b.url);
});

test("a bad device or environment makes no endpoint", async () => {
  assert.equal((await makeEndpoint("production", "xyz")).status, 400);
  assert.equal((await makeEndpoint("production", "ab".repeat(8))).status, 400);
  assert.equal((await makeEndpoint("staging")).status, 400);
  const notJson = await worker.fetch(new Request(`${ORIGIN}/v1/endpoints`, { method: "POST", body: "{" }), env);
  assert.equal(notJson.status, 400);
});

test("a notice goes to APNs as a visible push carrying its ciphertext", async () => {
  const { url } = await makeEndpoint("production");
  const ciphertext = crypto.getRandomValues(new Uint8Array(186));
  const response = await push(url, ciphertext);
  assert.equal(response.status, 201);
  assert.equal(sent.length, 1);
  assert.equal(sent[0].url, `https://api.push.apple.com/3/device/${TOKEN}`);
  const headers = sent[0].init.headers;
  assert.equal(headers["apns-topic"], "com.neverlight.mail");
  assert.equal(headers["apns-push-type"], "alert");
  assert.equal(headers["apns-priority"], "10");
  const expiration = Number(headers["apns-expiration"]);
  assert.ok(Math.abs(expiration - (Date.now() / 1000 + 60)) < 5);
  const payload = JSON.parse(sent[0].init.body);
  assert.equal(payload.aps["mutable-content"], 1);
  assert.ok(payload.aps.alert.title);
  assert.deepEqual(fromBase64url(payload.nl.c), ciphertext);
});

test("a development endpoint goes to the APNs sandbox", async () => {
  const { url } = await makeEndpoint("development");
  await push(url, new Uint8Array(10));
  assert.equal(sent[0].url, `https://api.sandbox.push.apple.com/3/device/${TOKEN}`);
});

test("an unencrypted or large notice is forwarded without its body", async () => {
  const { url } = await makeEndpoint();
  await push(url, new TextEncoder().encode('{"@type":"StateChange"}'), { "content-type": "application/json" });
  assert.equal(JSON.parse(sent[0].init.body).nl, undefined, "plaintext is never carried");
  await push(url, new Uint8Array(MAX_CARRIED_BYTES + 1));
  assert.equal(JSON.parse(sent[1].init.body).nl, undefined);
  assert.ok(sent[1].init.body.length < 4096);
});

test("a notice over 4 KB is refused", async () => {
  const { url } = await makeEndpoint();
  assert.equal((await push(url, new Uint8Array(4097))).status, 413);
  assert.equal(sent.length, 0);
});

test("a path that isn't ours reaches nothing", async () => {
  const { url } = await makeEndpoint();
  const capability = url.slice(`${ORIGIN}/p/`.length);
  const flipped = (capability[5] === "A" ? "B" : "A");
  const tampered = `${ORIGIN}/p/${capability.slice(0, 5)}${flipped}${capability.slice(6)}`;
  assert.equal((await push(tampered, new Uint8Array(10))).status, 404);
  assert.equal((await push(`${ORIGIN}/p/not!base64`, new Uint8Array(10))).status, 404);
  assert.equal((await push(`${ORIGIN}/p/`, new Uint8Array(10))).status, 404);
  assert.equal(sent.length, 0);
});

test("APNs's answer tells the mail server what to do", async () => {
  const { url } = await makeEndpoint();
  const cases = [
    [{ status: 410, reason: "Unregistered" }, 410],
    [{ status: 400, reason: "BadDeviceToken" }, 410],
    [{ status: 429, reason: "TooManyRequests" }, 503],
    [{ status: 503, reason: "ServiceUnavailable" }, 503],
    [{ status: 403, reason: "InvalidProviderToken" }, 502],
  ];
  for (const [apns, expected] of cases) {
    apnsAnswer = apns;
    assert.equal((await push(url, new Uint8Array(10))).status, expected, apns.reason);
  }
});

test("the provider token is ES256 from the .p8, and reused within its life", async () => {
  const { url } = await makeEndpoint();
  await push(url, new Uint8Array(10));
  await push(url, new Uint8Array(10));
  const first = sent[0].init.headers.authorization;
  assert.equal(sent[1].init.headers.authorization, first, "signed once, not per push");
  const jwt = first.replace(/^bearer /, "");
  const [header, claims, signature] = jwt.split(".");
  assert.deepEqual(JSON.parse(new TextDecoder().decode(fromBase64url(header))), { alg: "ES256", kid: "KEY1234567" });
  const decoded = JSON.parse(new TextDecoder().decode(fromBase64url(claims)));
  assert.equal(decoded.iss, "TEAM123456");
  const valid = await crypto.subtle.verify(
    { name: "ECDSA", hash: "SHA-256" },
    publicKey,
    fromBase64url(signature),
    new TextEncoder().encode(`${header}.${claims}`),
  );
  assert.ok(valid);
});

test("the provider token is renewed after its life", async () => {
  const now = 1_800_000_000;
  const a = await providerToken(env, now);
  assert.equal(await providerToken(env, now + TOKEN_LIFETIME_SECONDS - 1), a);
  assert.notEqual(await providerToken(env, now + TOKEN_LIFETIME_SECONDS), a);
});

test("only the three routes answer", async () => {
  assert.equal((await worker.fetch(new Request(`${ORIGIN}/health`), env)).status, 200);
  assert.equal((await worker.fetch(new Request(`${ORIGIN}/`), env)).status, 404);
  assert.equal((await worker.fetch(new Request(`${ORIGIN}/v1/endpoints`), env)).status, 404);
  assert.equal((await worker.fetch(new Request(`${ORIGIN}/p/x`), env)).status, 404);
});

test("a relay without its APNs key answers 502, not an error page", async () => {
  const { url } = await makeEndpoint();
  delete env.APNS_KEY;
  assert.equal((await push(url, new Uint8Array(10))).status, 502);
  assert.equal(sent.length, 0);
});

test("APNs out of reach answers 502", async () => {
  const { url } = await makeEndpoint();
  globalThis.fetch = async () => {
    throw new TypeError("network");
  };
  assert.equal((await push(url, new Uint8Array(10))).status, 502);
});

test("a chunked notice with no length stops being read past 4 KB", async () => {
  const { url } = await makeEndpoint();
  let pulled = 0;
  const stream = new ReadableStream({
    pull(controller) {
      pulled++;
      if (pulled > 1024) controller.close();
      else controller.enqueue(new Uint8Array(1024));
    },
  });
  const request = new Request(url, { method: "POST", body: stream, duplex: "half", headers: { "content-encoding": "aes128gcm" } });
  assert.equal(request.headers.get("content-length"), null);
  assert.equal((await worker.fetch(request, env)).status, 413);
  assert.ok(pulled < 10, `read ${pulled} KB of a 1 MB body`);
  assert.equal(sent.length, 0);
});
