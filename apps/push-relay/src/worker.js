// The push relay (#311): turns a mail server's Web Push notice (JMAP
// PushSubscription, RFC 8620 §7.2; RFC 8030) into an APNs push to the
// device, so iOS can wake the app. It reads nothing: a notice is
// encrypted to the device (RFC 8291), and the relay forwards its bytes.
// It stores nothing and logs nothing.
//
//   POST /v1/endpoints  {"token": "<APNs device token, hex>",
//                        "environment": "production" | "development"}
//                       -> 201 {"url": "https://<host>/p/<capability>"}
//   POST /p/<capability>  a mail server's notice -> forwarded to APNs
//   GET  /health        -> 200
//
// Secrets: RELAY_KEY (32 bytes, base64url; seals endpoints), APNS_KEY
// (the .p8), APNS_KEY_ID. Variables: APNS_TEAM_ID, APNS_TOPIC.

import { answer, send } from "./apns.js";
import { Environment, open, parseDeviceToken, seal, sealingKey } from "./capability.js";

/** RFC 8030 push messages are small; APNs carries at most 4 KB anyway. */
export const MAX_NOTICE_BYTES = 4096;

export default {
  async fetch(request, env) {
    const url = new URL(request.url);
    const parts = url.pathname.split("/").filter(Boolean);
    if (request.method === "GET" && url.pathname === "/health") {
      return new Response("ok", { status: 200 });
    }
    if (request.method === "POST" && parts.length === 2 && parts[0] === "v1" && parts[1] === "endpoints") {
      return endpoint(request, env, url);
    }
    if (request.method === "POST" && parts.length === 2 && parts[0] === "p") {
      return notice(request, env, parts[1]);
    }
    return new Response(null, { status: 404 });
  },
};

/** Make an endpoint for a device: the URL a mail server pushes to. */
async function endpoint(request, env, url) {
  let asked;
  try {
    asked = await request.json();
  } catch {
    return new Response(null, { status: 400 });
  }
  const token = parseDeviceToken(asked?.token);
  const environment = Environment[asked?.environment];
  if (!token || !environment) return new Response(null, { status: 400 });
  const capability = await seal(await sealingKey(env.RELAY_KEY), token, environment);
  return Response.json({ url: `${url.origin}/p/${capability}` }, { status: 201 });
}

/** Forward a mail server's notice to the device its endpoint was made for. */
async function notice(request, env, capability) {
  const device = await open(await sealingKey(env.RELAY_KEY), capability);
  // Not one of ours: as for a subscription that has gone (RFC 8030 §7.3).
  if (!device) return new Response(null, { status: 404 });
  const declared = Number(request.headers.get("content-length") ?? "0");
  if (declared > MAX_NOTICE_BYTES) return new Response(null, { status: 413 });
  const body = await readCapped(request.body, MAX_NOTICE_BYTES);
  if (!body) return new Response(null, { status: 413 });
  const ttl = Number.parseInt(request.headers.get("ttl") ?? "0", 10) || 0;
  const now = Math.floor(Date.now() / 1000);
  let sent;
  try {
    sent = await send(env, device, body, request.headers.get("content-encoding"), ttl, now);
  } catch {
    // The relay's own fault (no APNs key, a bad one, APNs unreachable):
    // the server may try again.
    return new Response(null, { status: 502 });
  }
  return new Response(null, { status: answer(sent) });
}

/** The whole body, or null once it passes `max` bytes: a chunked body has no
 * length to check first, so stop reading rather than buffer it. */
async function readCapped(stream, max) {
  if (!stream) return new Uint8Array(0);
  const reader = stream.getReader();
  const chunks = [];
  let total = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    total += value.length;
    if (total > max) {
      await reader.cancel();
      return null;
    }
    chunks.push(value);
  }
  const out = new Uint8Array(total);
  let at = 0;
  for (const chunk of chunks) {
    out.set(chunk, at);
    at += chunk.length;
  }
  return out;
}
