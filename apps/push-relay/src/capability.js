// A push endpoint's path is its capability (#311): the APNs device token
// and environment, sealed with the relay's key (AES-256-GCM). Only the
// relay can make or open one, so the relay stores nothing: no table of
// devices, nothing to fill up, nothing to leak.
//
// Sealed bytes: version (1) | environment (1) | device token (32..100).
// Path: base64url(nonce (12) | ciphertext | tag (16)).

const VERSION = 1;
const AAD = new TextEncoder().encode("neverlight push-relay capability v1");

/** APNs environments, as the endpoint records them. */
export const Environment = Object.freeze({ production: 1, development: 2 });

const MIN_TOKEN_BYTES = 32;
const MAX_TOKEN_BYTES = 100;

/** The relay's sealing key, from its RELAY_KEY secret (32 bytes, base64url). */
export async function sealingKey(secret) {
  const raw = fromBase64url(secret);
  if (raw.length !== 32) throw new Error("RELAY_KEY must be 32 bytes");
  return crypto.subtle.importKey("raw", raw, "AES-GCM", false, ["encrypt", "decrypt"]);
}

/** A device token as APNs gives it to the app: hex, 32 to 100 bytes. */
export function parseDeviceToken(hex) {
  if (typeof hex !== "string" || !/^([0-9a-fA-F]{2})+$/.test(hex)) return null;
  const bytes = new Uint8Array(hex.length / 2);
  for (let i = 0; i < bytes.length; i++) bytes[i] = parseInt(hex.slice(i * 2, i * 2 + 2), 16);
  if (bytes.length < MIN_TOKEN_BYTES || bytes.length > MAX_TOKEN_BYTES) return null;
  return bytes;
}

/** Seal `token` (bytes) for `environment` into a path segment. */
export async function seal(key, token, environment) {
  const plain = new Uint8Array(2 + token.length);
  plain[0] = VERSION;
  plain[1] = environment;
  plain.set(token, 2);
  const nonce = crypto.getRandomValues(new Uint8Array(12));
  const sealed = new Uint8Array(
    await crypto.subtle.encrypt({ name: "AES-GCM", iv: nonce, additionalData: AAD }, key, plain),
  );
  const out = new Uint8Array(12 + sealed.length);
  out.set(nonce);
  out.set(sealed, 12);
  return toBase64url(out);
}

/** The device a path segment was sealed for, or null if it isn't one of ours. */
export async function open(key, segment) {
  let bytes;
  try {
    bytes = fromBase64url(segment);
  } catch {
    return null;
  }
  if (bytes.length < 12 + 2 + MIN_TOKEN_BYTES + 16) return null;
  let plain;
  try {
    plain = new Uint8Array(
      await crypto.subtle.decrypt(
        { name: "AES-GCM", iv: bytes.subarray(0, 12), additionalData: AAD },
        key,
        bytes.subarray(12),
      ),
    );
  } catch {
    return null;
  }
  if (plain[0] !== VERSION) return null;
  const environment = plain[1];
  if (environment !== Environment.production && environment !== Environment.development) return null;
  return { environment, token: toHex(plain.subarray(2)) };
}

export function toBase64url(bytes) {
  let s = "";
  for (const b of bytes) s += String.fromCharCode(b);
  return btoa(s).replaceAll("+", "-").replaceAll("/", "_").replace(/=+$/, "");
}

export function fromBase64url(text) {
  if (!/^[A-Za-z0-9_-]*$/.test(text)) throw new Error("not base64url");
  const padded = text.replaceAll("-", "+").replaceAll("_", "/") + "=".repeat((4 - (text.length % 4)) % 4);
  const s = atob(padded);
  const out = new Uint8Array(s.length);
  for (let i = 0; i < s.length; i++) out[i] = s.charCodeAt(i);
  return out;
}

function toHex(bytes) {
  return Array.from(bytes, (b) => b.toString(16).padStart(2, "0")).join("");
}
