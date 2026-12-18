// Sending to APNs (#311): the provider token, the visible push and how
// APNs answers map back to the mail server.

import { Environment, toBase64url } from "./capability.js";

const HOSTS = {
  [Environment.production]: "https://api.push.apple.com",
  [Environment.development]: "https://api.sandbox.push.apple.com",
};

/** A provider token is good for an hour; Apple refuses one renewed more
 * often than every 20 minutes. Renew at 50. */
export const TOKEN_LIFETIME_SECONDS = 50 * 60;

/** Room left for the mail server's ciphertext in APNs's 4 KB payload. */
export const MAX_CARRIED_BYTES = 3000;

/** How long APNs keeps trying a device: the mail server's TTL, at most a day. */
export const MAX_EXPIRATION_SECONDS = 24 * 60 * 60;

let cached = null; // { kid, iat, jwt }: per isolate

/** The ES256 provider token, signed with the `.p8` key (APNS_KEY), cached. */
export async function providerToken(env, now) {
  if (cached && cached.kid === env.APNS_KEY_ID && now - cached.iat < TOKEN_LIFETIME_SECONDS) {
    return cached.jwt;
  }
  const key = await crypto.subtle.importKey(
    "pkcs8",
    pemBody(env.APNS_KEY),
    { name: "ECDSA", namedCurve: "P-256" },
    false,
    ["sign"],
  );
  const encode = (value) => toBase64url(new TextEncoder().encode(JSON.stringify(value)));
  const unsigned = `${encode({ alg: "ES256", kid: env.APNS_KEY_ID })}.${encode({ iss: env.APNS_TEAM_ID, iat: now })}`;
  // WebCrypto's ECDSA signature is r || s, as JWS wants.
  const signature = await crypto.subtle.sign(
    { name: "ECDSA", hash: "SHA-256" },
    key,
    new TextEncoder().encode(unsigned),
  );
  cached = { kid: env.APNS_KEY_ID, iat: now, jwt: `${unsigned}.${toBase64url(new Uint8Array(signature))}` };
  return cached.jwt;
}

/** Forget the cached provider token (tests; a rejected token). */
export function forgetProviderToken() {
  cached = null;
}

/**
 * The visible push for one mail server notice. The alert is generic: the
 * app's Notification Service Extension decrypts `nl.c` and rewrites it.
 * Only an encrypted body is carried; a larger one is left for the
 * extension to fetch.
 */
export function payload(body, contentEncoding) {
  const push = {
    aps: {
      alert: { title: "New Mail", body: "You have new mail." },
      sound: "default",
      "mutable-content": 1,
    },
  };
  if (contentEncoding === "aes128gcm" && body.length > 0 && body.length <= MAX_CARRIED_BYTES) {
    push.nl = { c: toBase64url(body) };
  }
  return JSON.stringify(push);
}

/** Send one push. Returns APNs's status and reason. */
export async function send(env, device, body, contentEncoding, ttlSeconds, now) {
  const expiration = now + Math.min(Math.max(ttlSeconds, 0), MAX_EXPIRATION_SECONDS);
  const response = await fetch(`${HOSTS[device.environment]}/3/device/${device.token}`, {
    method: "POST",
    headers: {
      authorization: `bearer ${await providerToken(env, now)}`,
      "apns-topic": env.APNS_TOPIC,
      "apns-push-type": "alert",
      "apns-priority": "10",
      "apns-expiration": String(expiration),
      "content-type": "application/json",
    },
    body: payload(body, contentEncoding),
  });
  let reason = "";
  if (response.status !== 200) {
    try {
      reason = (await response.json()).reason ?? "";
    } catch {
      reason = "";
    }
  }
  return { status: response.status, reason };
}

/**
 * What the mail server is told (RFC 8030 §5): 201 delivered; 410 the
 * device is gone, so the server can drop the subscription; 503 try again
 * later; 502 the relay's own fault (its key, its topic).
 */
export function answer({ status, reason }) {
  if (status === 200) return 201;
  if (status === 410 || reason === "BadDeviceToken" || reason === "DeviceTokenNotForTopic") return 410;
  if (status === 429 || status >= 500) return 503;
  return 502;
}

function pemBody(pem) {
  const base64 = pem.replace(/-----(BEGIN|END) PRIVATE KEY-----/g, "").replace(/\s+/g, "");
  const s = atob(base64);
  const out = new Uint8Array(s.length);
  for (let i = 0; i < s.length; i++) out[i] = s.charCodeAt(i);
  return out;
}
