# Push notifications (macOS and iOS)

The Apple apps can tell you about new mail while they aren't running. It's
**off until you turn it on**: Settings → Notifications ("Notify me of new
mail when the app isn't running"). Leave it off and nothing below happens:
the app finds new mail itself while it runs (and, on iOS, when the system
gives it background time), and talks to no server but your mail server.

## How it works

1. When you turn it on, the app makes a key pair and a secret for each
   account that exist only on this device (kept in its keychain, never
   backed up or synced), and asks Apple for a device token.
2. It sends the device token to the relay, `apn.neverlight.com`, which gives
   back a URL with the token sealed inside it. The relay keeps nothing.
3. It asks each of your mail servers to push to that URL when new mail
   arrives (a JMAP `PushSubscription`, RFC 8620 §7.2), with the public half
   of that account's key. The server confirms it by pushing a code, which the app sends
   back.
4. When mail arrives, your server encrypts a short notice to that key
   (Web Push, RFC 8291) and posts it to the URL. The relay opens the URL to
   find the device, and hands the encrypted notice to Apple, which delivers
   it.

Once an account's server has confirmed its subscription, that account's new
mail is announced by the push alone, whether the app is running, in front or
not: the app's own check for new mail leaves the account out, so you never get
two banners for one message. Accounts without push are announced as before,
when the app finds their new mail.

Turning it off deletes every subscription this device made on your servers,
and the keys.

**Reset Notifications…** (under the switch) starts over: it deletes this
device's subscriptions from every server it can reach and forgets everything
kept for push on the device (the keys, the account names, the relay URL). If
notifications are on, each account subscribes again with a new key and its
server confirms it again. A server that can't be reached keeps the old
subscription until it can be; it's replaced or deleted then.

## Who can see what

**The relay can't read anything, and neither can Apple.** Each notice is
encrypted by your mail server to a key that never leaves this device. The
relay and Apple carry ciphertext. The notice itself says only which kinds of
data changed (JMAP's `StateChange`): no sender, no subject, no message.

- **The relay** sees that a notice arrived, when, and the device token it
  goes to (only while passing it on). It stores nothing and logs nothing:
  no database, no request logs. The URL is the only place the token lives,
  sealed with a key only the relay has.
- **Apple** sees what it sees for any push: that this app got one, and when.
- **Your mail server** sees the relay URL and the public key, and pushes to
  it. It already knows when your mail arrives.

- **The notification extension** (part of the app, on this device) gets,
  through the keychain group it shares with the app, each account's server
  address, its Inbox, and its current credential: an access token and when
  to stop using it, or a token. It's readable after the device's first
  unlock (pushes come while it's locked), never leaves the device, and is
  deleted when notifications are turned off. The extension never renews
  an access token. It uses these to ask your server where new mail went
  (#365).

The banner names the account and says it has new mail. The relay's push
carries only a generic banner; a notification extension in the app decrypts
the notice on the device and puts the account's name in.

A notice doesn't say which account it's from in a way that can be relied on:
two servers can use the same id. The key does: each server was given only its
own account's, so the one that opens a notice names the account, and only
that account's server is asked about it. Up to v0.9.2 all accounts shared one
key. A notice sent to that one gets a banner without a name, and no server is
asked, until the app has been opened and has subscribed the account again.

## Signing in again

A push subscription belongs to the sign-in that made it: a later sign-in
can't see it or remove it. So before the app replaces an account's
credential (signing in again in the browser, a new token, another server
or username), it removes that account's subscription with the old one. If
the old one no longer works, the app says so: the old subscription keeps
pushing to this device, beside the new one, until you revoke the old
sign-in at your mail provider (on Fastmail, under Settings → Privacy &
Security, connected apps and API tokens). Revoking it removes its
subscription.

## What your servers hold

Settings → Notifications lists, for each account, every push subscription
its server has for this sign-in: this device's and any other install's,
where it pushes (the relay's host), what for, and until when. Another
install's can be removed there. A subscription made by an earlier
sign-in isn't listed (each sign-in sees only its own): revoke that
sign-in at your provider.

## Running your own relay

The relay is `apps/push-relay`, a small Cloudflare Worker with no
dependencies; its `CLAUDE.md` covers deploying it. Apple delivers a push only
when it's signed by the developer team that owns the app, so a relay of your
own also needs your own build of the app:

1. Build the app under your own Apple developer team and bundle ID
   (`apps/macos/NeverlightMail/project.yml`), with the Push Notifications
   capability.
2. Make an APNs key for that team, and deploy the relay with it, your team
   ID and your bundle ID (`deploy.json`, `just relay-secret`).
3. Point the app at your relay: `PushRelay.base` in
   `apps/macos/NeverlightMail/NeverlightMail/PushRelay.swift`.

## Servers

Push needs a server that supports JMAP `PushSubscription` and new-mail
pushes (`EmailDelivery`). Fastmail does. A server that refuses a
subscription shows why under Settings → Notifications; the app still finds
new mail while it runs.

## When a banner sounds

A push says only that mail was delivered to an account, not where it
went. So before showing it, the app asks your mail server once (with the
credential described above, still valid): is any of it new, unread mail
in the Inbox?

- **Yes:** the banner sounds and shows, as usual.
- **No** (mail your provider's filters or Junk put elsewhere, or mail
  already read): it's listed in Notification Center silently. No sound, no
  lit screen.
- **The check couldn't be made** (no network, the access token expired
  while the app wasn't running, the server refused): silently as well,
  unless you choose otherwise in Settings → Notifications ("When new mail
  can't be checked": Stay silent or Sound anyway). Nothing is lost
  either way; open the app to see.

Opening the app removes the silent ones: by then the mail is in front of
you. Banners that sounded stay until you clear them, and the badge is
unchanged.

The same delivery pushed twice keeps the first banner's loudness. Mail
your own sorting rules will move still counts as Inbox mail here: the
rules run in the app.

## Banners you didn't expect

Every push is written to the system log, so a banner can be traced. On
the Mac, open Console, pick the device (an iPhone needs to be plugged in
or on the same network), and filter on `subsystem:com.neverlight.mail
category:push`. Each push the notification extension handles is one line:

- `push <id>: new mail <account>@<state> …`: read, with each account's
  delivery state. The same account and state twice is one delivery told
  twice (#366), and its banner shows once; two states are two deliveries.
- `push <id>: unreadable`: not encrypted to this install's keys, such as
  a subscription left from an earlier install. It shows the relay's
  generic banner.
- `push <id>: no keys` or `not carried`: the keys couldn't be read, or
  the push carried no notice.
- `push <id>: a repeat; N banner(s) replaced`: a delivery already shown
  came again. Its banner was replaced, so it shows once.
- `push <id>: <account> new Inbox mail (N)`, `nothing new in the Inbox`
  or `couldn't check: <why>`: the check above, and so whether it sounded.
- `app banner <id>: …`: a banner the app posted itself, from its own
  check of the unread counts.

No names, addresses or mail are logged. An account (or subscription) is
a short hash of its id: the same account always has the same one, but it
can't be looked up. A state is the server's opaque token.
A delivery is any delivery to the account, including Junk and mail your
provider's own filters file elsewhere; banners only for the Inbox are
#365.
