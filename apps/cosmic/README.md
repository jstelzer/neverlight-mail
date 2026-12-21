<p align="center">
  <img src="images/neverlight-mail-128.png" alt="Neverlight Mail icon" />
</p>

# Neverlight Mail

A COSMIC desktop email client for Linux, built in Rust.

Built for users who prefer native, privacy-respecting desktop software over webmail.

**Status:** Alpha — JMAP-native client with compose, search, threading, drag-and-drop, and HTML rendering. Daily-driveable on JMAP providers (Fastmail validated).

<p align="center">
  <img src="images/screenshot.png" alt="Neverlight Mail screenshot" width="800" />
</p>

## Features

- **Three-pane layout** — folder sidebar, message list, preview pane
- **JMAP-native** — built on RFC 8620/8621, no IMAP/SMTP translation layer
- **SQLite cache** — offline browsing, fast pagination
- **Search** — the cache as you type, the server on Enter, merged one row per thread with what matched; operators (`from:`, `in:`, `is:unread`, `before:`…), "Did you mean", newest / oldest / best match; `?` lists the operators
- **Threading** — JMAP thread IDs, collapsible in the list
- **HTML mail** — sanitized HTML → markdown → native rich text (no embedded web engine)
- **Show original** — each message's own HTML, as its sender made it, in a locked-down web view: first in a dialog, a picture of the page under a banner (remote content blocked, with **Load remote content**; once loaded, it says the sender can see that you read it), the message's links listed under it. **Open in a window** goes a step further: a page you can click, in a window of its own, with remote content as you left it. Plain-HTTP remote content is fetched over HTTPS or not at all; no scripts. Needs the HTML view helper (WPE WebKit; see the main README's optional runtime dependencies); the window also needs a Wayland session. Without it, messages are shown as above
- **Compose / reply / forward** — with attachments, multiple From addresses, quoted text; To, Cc and Bcc (blind copies: delivered, never shown to the others; your Sent copy keeps them)
- **Trusted senders** — each message's **Trust sender** choice (Ask each time, Always show the original, Always show it with remote content) makes that exact address's messages show as their original by themselves, in the conversation, in place of the text: the page under a banner, with **Load remote content** (when blocked) and **Show as text**, its links listed under it. They do only when your own mail server confirmed who sent the message (DMARC), on a provider Neverlight Mail knows (Fastmail for now); otherwise the text shows, and the card says why. Settings lists each account's trusted senders; it's this app's own list, in `cosmic.json`. Needs the HTML view helper, as Show original does. How it decides: [Trusted senders](../../docs/trusted-senders.md)
- **Mail links** — a `mailto:` link opens compose with its recipients, subject and text: from another app (the desktop entry handles `mailto:`; choose Neverlight Mail as the default email app in your desktop's settings) or followed in a message. Nothing is sent until you send it. The link only fills compose: it can't change your sender, attach files or reach anything, and the status bar names any blind copies (Bcc) it adds and says what it left out (fields other than recipients, subject and text). A message you're writing is kept: the link opens when you close it. A second launch hands its link to the running app
- **Drag and drop** — attach files to compose, move messages between folders
- **Folders** — right-click a folder to add a subfolder, rename or delete it; the folder button in the account's header adds a top-level one. Deleting a folder asks first, then moves its mail to Trash, except mail that's in another folder too. System folders, and folders with subfolders, can't be deleted
- **Flags & actions** — read/unread, star, archive, trash with optimistic UI
- **Mark as read** — an opened conversation is marked read after 5 seconds; Settings (bottom of the sidebar) changes that: immediately, after 2 or 10 seconds, or never (only by hand). It's this app's own choice, saved in `cosmic.json`; the terminal client keeps its own
- **Auto-reply** — the account's vacation response: on or off, the first day away and the day back, subject and text. The reply button in the account's header opens it (only where the server offers one: on Fastmail, a browser sign-in, or an API token made with its scope); while it's on, the sidebar says so under the account
- **Masked Email** (Fastmail) — a message sent to one of your masked addresses says which site it was made for, with a Manage button. The shield button in the account's header lists them. **New address** makes one for a site (example.com, or paste the sign-up page's URL) with an optional note, and copies it, ready to paste into the sign-up form; Copy puts any of them on the clipboard. Disable one (its mail goes to Trash), enable it, or delete it (its mail bounces; asks first). An account signed in with the browser before this version is offered a new sign-in there and in its edit dialog; mail keeps working either way
- **Sorting rules** — rules that sort new mail arriving in the Inbox: from, to or cc, subject, list, or a sender in your contacts (a From rule can also require your mail server's DMARC pass for the sender), then move it to a folder, mark it read, star it, or stop later rules. One set for every account and every Neverlight Mail app, kept in your own mail: a message in a folder named Neverlight in one account, which the app hides. Settings → **Edit sorting rules…**. They run while one of the apps is open; mail they've sorted, or that you move back to the Inbox, isn't sorted again. Two apps saving at once: the second is told and its edit kept
- **JMAP EventSource** — real-time push notifications via SSE (replaces IMAP IDLE)
- **Keyboard driven** — the terminal client's keys: j/k, archive, delete, star, read, reply, search with `/`; `?` lists them
- **OS keyring** — credentials stored in gnome-keyring/libsecret, setup dialog on first run
- **Desktop notifications** — off until you turn them on in Settings (bottom of the sidebar). While the app runs, new mail shows the account's name and how many messages, never a sender or subject. Spam doesn't count
- **OAuth 2.0** — via [neverlight-mail-oauth](../../crates/oauth) for providers that require it

## Stack

| Layer       | Crate                                                                      | Role                                              |
|-------------|----------------------------------------------------------------------------|---------------------------------------------------|
| UI          | [libcosmic](https://github.com/pop-os/libcosmic)                           | COSMIC desktop toolkit (iced fork)                |
| Mail engine | [neverlight-mail-core](../../crates/core)                                  | JMAP client, MIME parsing, cache                  |
| OAuth       | [neverlight-mail-oauth](../../crates/oauth)                                | OAuth 2.0 (RFC draft-ietf-mailmaint-oauth-public) |
| HTML render | [neverlight-mail-html-safe-md](../../crates/html-safe-md)                                          | Sanitize + convert HTML → markdown                |
| Sending     | JMAP `EmailSubmission/set`                                                 | Outbound mail via JMAP (no SMTP)                  |
| Push        | JMAP EventSource (SSE)                                                     | Real-time notifications (no IMAP IDLE)            |
| Cache       | [rusqlite](https://crates.io/crates/rusqlite)                              | Local SQLite message cache + FTS5                 |
| Credentials | [keyring](https://crates.io/crates/keyring)                                | OS keyring (libsecret/gnome-keyring)              |
| DnD portals | [ashpd](https://crates.io/crates/ashpd)                                    | Wayland xdg-portal file transfer                  |
| Async       | [tokio](https://crates.io/crates/tokio)                                    | Async runtime                                     |

## Architecture

```
crates/core/                        Headless JMAP engine (zero COSMIC deps)
├── src/
│   ├── client.rs                   JmapClient: HTTP transport, request batching
│   ├── session.rs                  JMAP session discovery, capability negotiation
│   ├── config.rs                   Config resolution (env → file+keyring → setup)
│   ├── email.rs                    Email/query, Email/get, Email/set
│   ├── mailbox.rs                  Mailbox/get, find_by_role
│   ├── submit.rs                   EmailSubmission/set (replaces SMTP)
│   ├── push.rs                     EventSource SSE (replaces IMAP IDLE)
│   ├── parse.rs                    RFC 5322 body extraction via mail-parser
│   ├── mime.rs                     render_body, render_body_markdown, open_link
│   ├── keyring.rs                  OS keyring credential backend
│   ├── models.rs                   Folder, MessageSummary, AttachmentData
│   ├── setup/                      UI-agnostic setup: sign in, confirm, save
│   └── store/                      SQLite cache (schema, flags, queries, handle)

neverlight-mail/                    COSMIC desktop GUI
├── src/
│   ├── main.rs                     Entry point, env_logger init
│   ├── app/
│   │   ├── mod.rs                  AppModel, Message enum, COSMIC trait impl, dispatcher
│   │   ├── actions.rs              Flag/move handlers (read, star, trash, archive)
│   │   ├── body.rs                 Body/attachment viewing
│   │   ├── compose.rs              Compose handlers + quote/forward helpers
│   │   ├── navigation.rs           Keyboard nav, visibility filtering
│   │   ├── original.rs             Show original: the dialog (a snapshot) or the helper's window
│   │   ├── trusted.rs              Trusted senders: their originals in the cards
│   │   ├── search.rs               Search: cache as you type, servers on Enter, merged
│   │   ├── setup/                  Setup dialog: messages, browser sign-in, view
│   │   ├── sync.rs                 Connection, sync, folder handlers
│   │   └── watch.rs                JMAP EventSource watch stream + event handlers
│   └── ui/
│       ├── sidebar.rs              Folder list + diagnostics panel
│       ├── message_list.rs         Message headers; search bar, Sort, snippets
│       ├── message_view.rs         Message body preview pane
│       └── compose_dialog.rs       Compose/reply/forward dialog
```

The app follows the COSMIC MVU (Model-View-Update) pattern:
- **Model**: `AppModel` holds all state (folders, messages, selection, sync status)
- **View**: Three-pane layout (sidebar | message list | message preview)
- **Update**: `Message` enum drives all state transitions — UI widgets never call core directly

Data flows: JMAP (via neverlight-mail-core) → domain models → SQLite cache → COSMIC widgets.

### Design principles

- **Cache is the UI source of truth.** The list renders from SQLite, not from live JMAP state. Background sync updates the cache, then the UI refreshes.
- **Optimistic UI with reconciliation.** Flag toggles and moves update the UI immediately, write to cache, then enqueue the JMAP operation. Failures roll back.
- **Core stays UI-independent.** No COSMIC types leak into the mail engine.
- **Credentials resolve gracefully.** Env vars override everything. Config file + keyring is the default. Missing credentials show a setup dialog — no panics.

### HTML rendering: no web engine

Most email today is HTML. Most email clients embed a full web engine (WebKit, Chromium, Gecko) to render it. Neverlight Mail doesn't.

HTML email is a surveillance vector. Tracking pixels, remote image loads, JavaScript, and CSS callbacks all phone home to tell senders when, where, and on what device you opened their message. An embedded browser makes all of that work by default. Turning it off becomes a game of whack-a-mole against an engine designed to fetch remote resources.

Neverlight Mail sidesteps this entirely:

1. HTML is sanitized (scripts, iframes, tracking pixels, remote images stripped) and converted to markdown
2. **iced's markdown widget** renders that as native rich text

You see the message — formatted text, links, structure. What you don't get is pixel-perfect newsletter layouts, and what senders don't get is a read receipt.

## Keyboard shortcuts

The same keys as the terminal client. `?` lists them in the app. Keys held
with Ctrl, Alt or Super are left to the system, and none of these act while
you type in a field or compose is open.

| Key       | Action                          |
|-----------|---------------------------------|
| `j` / `↓` | Next conversation               |
| `k` / `↑` | Previous conversation           |
| `Enter`   | Open it                         |
| `a`       | Archive                         |
| `d`       | Delete (to Trash)               |
| `s`       | Star / unstar                   |
| `R`       | Mark read / unread              |
| `c`       | Compose new message             |
| `r`       | Reply                           |
| `g`       | Reply all                       |
| `f`       | Forward                         |
| `O`       | Show the original (the active message, else the newest) |
| `L`       | Load remote content in the original |
| `Escape`  | Close the original's dialog |
| `/`       | Search (Enter asks the server)  |
| `Escape`  | Clear search, close the key list |
| `F5`      | Refresh                         |
| `?`       | List the keys                   |

Message actions (buttons in preview pane): reply, reply all, forward, toggle read, toggle star, archive, trash, copy body, save attachment, and on each message Show original (its dialog: Load remote content, the links, Open in a window).

The **connection status pill** at the bottom of the sidebar shows current JMAP state (Connected / Syncing / Error). Click to force a reconnect.

## Building

Requires Rust nightly and system dependencies for libcosmic (Wayland dev libraries).

```sh
cargo build            # debug (large, ~600M+ — normal for wgpu debug builds)
cargo build --release  # release (~44M)
```

## Configuration

On first run, a setup dialog prompts for JMAP session URL, username, and token (app password). Credentials are stored in the OS keyring (gnome-keyring/libsecret), never in a file: without a working keyring they last until the app quits. The rest of the account is in `~/.config/neverlight-mail/config.json`.

For providers that support OAuth 2.0, authentication is handled by [neverlight-mail-oauth](../../crates/oauth), which implements the draft-ietf-mailmaint-oauth-public spec for native public clients.

Environment variables override everything (useful for development/testing):

```sh
export NEVERLIGHT_JMAP_URL=https://api.fastmail.com/jmap/session
export NEVERLIGHT_JMAP_USER=you@fastmail.com
export NEVERLIGHT_JMAP_TOKEN=your-app-password
```

## Known Limitations

- **Fastmail validated only** — other JMAP providers should work but are untested
- **No mailbox management** — create/rename/delete mailboxes not supported
- **Offline send** — Send queues the message in the Outbox; it goes when the account reconnects

## On AI-Assisted Development

This library was built by a human and a rotating cast of LLMs — primarily
Claude (Anthropic), affectionately referred to as the Chaos Goblins.

Here's what that actually means in practice:

**The human** ([@jstelzer](https://github.com/jstelzer)) drives architecture,
reads the RFCs, makes design calls, and owns every line that ships. He decided
this crate should exist, what it should and shouldn't do, and how the layers
fit together across four repositories and three platforms. He cold-emailed the
spec's co-author to make sure he was reading it right. None of that is
automatable.

**The goblins** accelerate. We draft implementations from spec descriptions,
catch type mismatches across crate boundaries, propagate breaking changes
through consumer code, and occasionally get told "this isn't rocket surgery"
when we overcomplicate things. Fair.

What we *don't* do: make design decisions, choose dependencies, decide what
gets published, or write code the human hasn't reviewed and understood. Every
commit is his. We're the pair programmer that doesn't need coffee but also
doesn't remember yesterday's session.

**Why say this out loud?**

Because "AI-generated code" has become a scare phrase, and "I used AI" has
become a boast, and neither is honest about what the work actually looks like.
The work looks like this: a person who knows what they're building, working
with a tool that's fast at the mechanical parts. The architecture is human. The
velocity is collaborative. The license is open so you can judge the output on
its own merits.

If you're evaluating this code: read it. It either implements the spec
correctly or it doesn't. How it got typed is the least interesting question
you could ask.


## License

MIT OR Apache-2.0
