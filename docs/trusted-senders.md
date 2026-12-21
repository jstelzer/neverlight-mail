# Trusted senders

Mail is shown as text (see the [README](../README.md)). Show Original opens a
message's own HTML, with remote content blocked until you load it. For a
sender whose mail you always want that way, a newsletter, a shop, a bank,
you can **trust the sender**. Their messages then show as their original by
themselves, in the conversation, with a "Show as Text" button to switch one
back.

There are two levels, set per address:

- **Always show the original.** The page shows with remote content still
  blocked: nothing reaches the network, and the sender learns nothing.
- **Always show it with remote content.** Its images and styles load too,
  so the sender learns that you opened it, when, and your IP address, as in
  any mail app that loads images.

The list is per account and per device: each client (macOS/iOS, COSMIC, the
terminal) keeps its own, and nothing about it is sent anywhere. In the
terminal, `t` sets it, and a trusted sender's newest message replaces the
reading pane with its original (`Esc` shows the text), in terminals that
show the original inline. Trust is for
**one exact address** (`news@shop.example`), never a whole domain.

## Why a trusted sender's message may still show as text

Anyone can write any address in a From line. So a message shows as its
original only if **your own mail server** confirmed who sent it: its DMARC
check (RFC 7489) passed for the From's domain. Otherwise it shows as text,
with the reason above it:

- the server's check failed, or it found no DMARC policy for that domain;
- the server didn't check, or its result can't be read;
- the check passed for another domain than the From's;
- the From names more than one address;
- Neverlight Mail can't tell your mail server's check from one a sender wrote
  (below).

## Which check is believed

Each server a message passes through may record its checks in an
`Authentication-Results` header (RFC 8601). They're plain text, and a
sender can write one too, claiming any result. So only your own provider's
is read. Your provider deletes incoming headers that claim its name, then
adds its own on top. Neverlight Mail reads only that run of headers at the
top, and only while each starts with the provider's server name spelled
exactly as the provider writes it (a lowercase host name, nothing around
it). It stops at the first header that doesn't, and ignores the rest of the
message. That matters: Fastmail deletes most spellings of its name, but
kept `mx.messagingengine.com(c)` (a comment attached), which a looser
reading would take for Fastmail's own.

That works only for providers Neverlight Mail knows, whose server names
it has and whose deletion of forgeries has been tested:

| Provider | Recognized by | Its servers' name | Checked |
|---|---|---|---|
| Fastmail | `fastmail.com` session URL | `messagingengine.com` | 2026-12-20: forged headers in its name removed on delivery, except one with a comment attached (below its own, so ignored); DMARC read from its own (it writes several) |

On any other server, trusted senders' mail shows as text with that reason.
The Fastmail check runs again every week, in the Fastmail test workflow
(`only_the_delivering_servers_sender_check_is_believed`), which sends mail
between two test accounts with forged headers and checks what core believes.

## What this doesn't protect against

- **Mail written into your account, not delivered.** A provider removes
  forged headers from mail it receives. A message put straight into a
  mailbox (by you, by another app or script signed in to your account, by
  an import, or by someone you share a writable folder with) keeps whatever
  headers it was given, and one claiming your provider's name is believed.
  A stranger who only sends you mail can't do this.
- **A sender you trust.** If a trusted address's own domain sends something
  hostile, it shows as its original. The page still runs no scripts and,
  at the first level, reaches nothing.
- **Look-alike addresses.** `news@shop-example.com` isn't
  `news@shop.example`, and isn't trusted, but it can pass DMARC for its own
  domain. Trust shows only what you trusted; it doesn't vouch for a
  similar name.
