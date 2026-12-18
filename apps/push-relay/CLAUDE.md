# Claude Context: push-relay (#311)

The APNs relay: a Cloudflare Worker at `https://apn.neverlight.com` that turns
a mail server's Web Push notice (JMAP PushSubscription, RFC 8620 §7.2; RFC
8030) into a visible APNs push to the iOS app. Plain JavaScript modules, no
dependencies, no build step. Node is pinned in `mise.toml` and used only for
the tests.

## Design

- **Stateless.** An endpoint URL's path is a capability:
  AES-256-GCM(RELAY_KEY) over version | environment | device token
  (`src/capability.js`). The relay has no KV, no table of devices and nothing
  to leak. A path that doesn't open answers 404, as for a gone subscription.
- **Blind.** Notices are RFC 8291 `aes128gcm`, encrypted to the device. The
  relay forwards the bytes in `nl.c` (at most 3000 bytes) and never sees the
  keys. Plaintext bodies aren't carried.
- **Visible push** (`src/apns.js`): a generic alert with `mutable-content: 1`.
  The app's Notification Service Extension decrypts `nl.c` and rewrites it.
- **Logs nothing.** Observability and invocation logs are off (`deploy.json`).
  Cloudflare's built-in request metrics show activity.
- **Answers to the mail server:** APNs 200 → 201; device gone (410,
  BadDeviceToken, DeviceTokenNotForTopic) → 410; 429 or 5xx → 503; the
  relay's own fault (no key, bad key, APNs unreachable) → 502.
- The provider JWT (ES256, the `.p8` key) is cached per isolate for 50
  minutes. Apple refuses renewal more often than every 20 minutes.

## Deploying

- Worker `neverlight-push-relay` on the free plan. Custom domain
  `apn.neverlight.com`; the `workers.dev` route is off.
- `just relay-deploy` uploads the three modules and `deploy.json`'s settings.
  Secrets set before are kept. Needs `CLOUDFLARE_API_TOKEN` (Workers Scripts:
  Edit) and `CLOUDFLARE_ACCOUNT_ID` in the environment.
- Secrets: `RELAY_KEY` (32 random bytes, base64url; set at the first deploy and
  never seen; rotating it invalidates every endpoint), `APNS_KEY` (the `.p8`
  PEM) and `APNS_KEY_ID`. Set them with `just relay-secret NAME`, which reads
  the value from stdin, never from an argument.
- Variables in `deploy.json`: `APNS_TEAM_ID`, `APNS_TOPIC` (the bundle ID).

## Tests

`just relay-test` (part of `just check`): `node --test`, with fetch mocked and
a P-256 key made per test.
