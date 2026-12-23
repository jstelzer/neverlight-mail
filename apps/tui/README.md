# neverlight-mail-tui

Terminal email client powered by [neverlight-mail-core](https://github.com/neverlight/neverlight-mail-core). Built with [ratatui](https://ratatui.rs/) and [crossterm](https://crates.io/crates/crossterm).

Shares the same email engine, config files, and credential resolution as [neverlight-mail](https://github.com/jstelzer/neverlight-mail) (COSMIC desktop client).

![Compose overlay](screenshots/compose.png)
![Inline image rendering](screenshots/inline-image.png)
![Message list](screenshots/message-list.png)

## Features

- Three-pane layout (folders, messages, body preview)
- Mouse support (click to select, scroll wheel navigation)
- Inline image rendering (Sixel, Kitty, iTerm2, halfblocks fallback)
- Multi-account support with instant switching
- SQLite cache for offline reading and instant startup
- IMAP IDLE for live mailbox updates
- Message threading with collapsible threads
- Search: the cache as you type, the server on Enter, merged; operators, snippets, "did you mean"
- Flag operations (read/unread, star)
- Trash and archive
- Compose, reply, reply all, and forward; drafts with attachments; JMAP send
- Received attachments: list, save, open
- Auto-reply (vacation response): on or off, dates, subject and text
- Contacts: To and Cc suggest from the account's address books while you type; `C` lists them (names and addresses) to look one up and write
- Fastmail Masked Email: a message to a masked address names its site; list them, make one, disable, enable or delete one
- Sorting rules: new mail in the Inbox sorted by from, to or cc, subject, list, or a sender in your contacts (`S`)
- Body scrolling
- Messages sorted newest-first

## Installing

- **macOS:** the app's DMG carries it, signed and notarized with the app, in
  `NeverlightMail.app/Contents/Helpers`. Install the app, then link the client
  onto your `PATH`:

  ```sh
  ln -s /Applications/NeverlightMail.app/Contents/Helpers/neverlight-mail-tui ~/.local/bin/
  ```

  The link follows the app, so updating the app updates the client. The
  first time it reads a stored token, macOS asks whether to let it use the
  keychain item.
- **Linux:** the release tarball's `install.sh` installs it with the COSMIC
  client.
- **From source:** `cargo install --locked --path apps/tui` in a checkout.

## Usage

```bash
# Configure credentials (same env vars as neverlight-mail)
export NEVERLIGHT_MAIL_SERVER=mail.example.com
export NEVERLIGHT_MAIL_USER=you@example.com
export NEVERLIGHT_MAIL_PASSWORD=yourpassword

cargo run
```

Or start it and sign in; the account is kept in
`~/.config/neverlight-mail-tui/config.json` (on macOS
`~/Library/Application Support/neverlight-mail-tui/`), its sign-in in the
keyring.

### Accounts

```bash
neverlight-mail-tui accounts            # list them, numbered
neverlight-mail-tui accounts add        # sign in to another
neverlight-mail-tui accounts remove 2   # says what's only on this machine, then asks
```

All of them are connected at start. Press `1`-`9` to switch between them. At
start it asks about each one that isn't signed in; answer `n` to go on
without it.

The TUI's accounts are its own: the desktop app (COSMIC or the Mac app) has
a config and sign-ins of its own, and adding or removing an account in one
does nothing in the other. Up to v0.9.1 they shared them. The first start
after that copies the accounts, with app passwords and API tokens. For an
account signed in with the browser it asks for a new sign-in, because two
apps using one can get it revoked; on a machine where no desktop app has
run, the sign-in moves instead. Your cached mail, drafts and outbox stay. An
older TUI started after that won't have the vault, or a sign-in that moved.

### A host with no keyring

Sign-ins are kept in the OS keyring. Where there's none (a server reached
over ssh, no Secret Service), they're kept in memory and asked for again at
the next start, unless you make a vault: a file encrypted under a
passphrase.

```bash
neverlight-mail-tui vault create   # once; asks for the passphrase twice (12+ characters)
neverlight-mail-tui                # asks for it at each start
```

The passphrase needs at least 12 characters; a few unrelated words is
easiest to type and hardest to guess. There are no rules about digits or
symbols. Nothing is written in clear text. One `neverlight-mail-tui` at a time has
the vault open: two would share its refresh tokens and race to renew them,
which a server may answer by signing both out. A forgotten passphrase can't
be recovered; delete `vault.key` and `vault.age` from
`~/.config/neverlight-mail-tui/` and sign in again.

### Signing in a host with no browser

A browser sign-in needs a browser on the machine running the TUI. For a
host you reach over ssh, sign in on your desktop on the host's behalf:

1. On the host (with a working keyring, or a vault): `neverlight-mail-tui
   import-grant`. It shows a one-time key and its fingerprint, and waits.
2. On the desktop: `neverlight-mail-tui grant-for <session-url>`. Paste the
   key, check the fingerprint matches the host's, and sign in in the
   browser. It prints the sign-in, encrypted to the host's key.
3. Paste that into the waiting `import-grant`. The host renews it, checks it
   with the server and saves the account.

The host gets a sign-in of its own (the server sees two devices, and
signing one out leaves the other), and the desktop keeps nothing. The key
exists only in the waiting `import-grant`: what you pasted can't be opened
once it ends. The encryption keeps the sign-in secret, but only the
fingerprint says the key is your host's, so copy the key over a connection
you trust (your ssh session) and check the fingerprint.

## Keybindings

### Navigation

| Key                 | Action                                 |
|---------------------|----------------------------------------|
| `Tab` / `Shift-Tab` | Cycle focus: Folders → Messages → Body |
| `j` / `↓`           | Move down (scroll body when focused)   |
| `k` / `↑`           | Move up (scroll body when focused)     |
| `Enter`             | Open (load messages / view body)       |
| `q`                 | Quit                                   |

### Mouse

| Action       | Effect                                    |
|--------------|-------------------------------------------|
| Click        | Select folder/message, focus pane          |
| Scroll wheel | Navigate folders/messages, scroll body     |

### Message Actions

| Key     | Action                        |
|---------|-------------------------------|
| `s`     | Toggle star                   |
| `R`     | Toggle read/unread            |
| `T`     | Step through when an opened conversation is marked read |
| `t`     | Trusted senders (below, after the original) |
| `N`     | Step through how new mail is announced |
| `S`     | Sorting rules (below)         |
| `d`     | Move to Trash                 |
| `a`     | Move to Archive               |
| `m`     | Move to any folder: type part of its name, `↑` `↓` pick, `Enter` moves, `Esc` cancels |
| `Space` | Toggle thread collapse/expand |

An opened conversation with unread mail is marked read after 5 seconds if
it's still open and selected. `T` steps through the choices (immediately,
after 2, 5 or 10 seconds, or never: only by `R`) and saves the TUI's own
choice in `tui.json`, in the config directory. `R` before the wait ends
cancels it.

### New-mail notices

Off until you turn them on. `N` steps through the choices, sends a sample of
each, and saves the choice in `tui.json`. Keep the first one you see:

| Choice  | Shown by                                                   |
|---------|------------------------------------------------------------|
| OSC 9   | iTerm2, WezTerm, Ghostty, kitty, Windows Terminal; Zellij passes it on |
| OSC 777 | foot, Ghostty, WezTerm, rxvt-unicode                       |
| Bell    | Every terminal, as it's set to: a sound, a flash, a badge  |

Your terminal shows the notice, so this works over ssh. It names the account
and how many messages came in ("New mail: 2 messages in Inbox"), never who
or what. Every connected account is covered, not only the one on screen.
Junk, Trash, Drafts, Sent and your own moves and unread marks don't count.

In tmux, OSC 9 and 777 also need `set -g allow-passthrough on` (`all` for
panes that aren't visible) in `tmux.conf`; the bell doesn't.

### Folders

`F` opens a panel on the selected folder:

| Key   | Action                                                        |
|-------|---------------------------------------------------------------|
| `n`   | New top-level folder                                          |
| `s`   | New subfolder in it                                           |
| `r`   | Rename it                                                     |
| `x`   | Delete it (`y` confirms): its mail moves to Trash first, except mail that's in another folder too |
| `Esc` | Back, then close                                              |

System folders (Inbox, Sent, Trash…) can't be renamed or deleted, nor a
folder deleted while it has subfolders.

### Sorting rules

`S` opens the sorting rules: rules that sort new mail arriving in the
Inbox, by From (optionally only when your mail server's DMARC check passed
for the sender), To or Cc, Subject, List-Id, or a sender in your contacts;
then they move it to a folder, mark it read, star it, or stop later rules.
There's one set for every account and every Neverlight Mail app, kept in
your own mail: a message in a folder named Neverlight in one account, which
the client hides. They run while one of the apps is open; mail they've
sorted, or that you move back to the Inbox, isn't sorted again. If another
app saved first, yours isn't saved: your edit stays, and `u` shows theirs.

In the list of rules:

| Key        | Action                                                     |
|------------|------------------------------------------------------------|
| `Enter`    | Open the rule                                              |
| `n`        | New rule                                                   |
| `x`        | Delete the rule (`x` again confirms)                       |
| `J` / `K`  | Move the rule down / up (the first that moves mail wins)   |
| `a`        | The account to keep them in, before the first save         |
| `u`        | Undo every change since the last save                      |
| `Ctrl-S`   | Save                                                       |
| `Esc`      | Close (asks again when there are changes)                  |

In a rule: `Enter` types its name or a condition's text, or adds a
condition or action; `←` `→` change the account, all/any, a condition's
field or an action; `t` switches `contains` and `is`; `v` asks for the
sender to be verified (From); `f` / `F` pick a move's folder; `x` removes a
condition or action; `Esc` goes back to the list.

### Search

The cached mail is searched as you type. Enter also asks the server, so
mail that was never cached is found; its hits are merged in, one row per
thread, with what matched shown under each. If the server can't be reached,
the status line says the results are the cache's only.

| Key     | Action                                                        |
|---------|---------------------------------------------------------------|
| `/`     | Type a search (the current one's words kept, to refine)       |
| `Enter` | Ask the server too, and move to the results                   |
| `Tab`   | Take the "Did you mean" on the status line                    |
| `o`     | On the results: newest first, oldest first, best match first  |
| `Esc`   | Back to the folder                                            |

The last row loads the server's next page. Words match anywhere (a word of
three or more letters also matches words it starts); everything typed must
match. Operators narrow:

| Operator                       | Finds                                              |
|--------------------------------|----------------------------------------------------|
| `"q3 plan"`                    | These words, in this order                         |
| `from:` `to:` `cc:` `subject:` | A word or `"phrase"` in that field                 |
| `in:inbox`                     | A folder, by name, path or role                    |
| `in:all`                       | Every account (with `in:`, that folder in each)    |
| `has:attachment`               | Mail with attachments                              |
| `is:unread` `is:read` `is:starred` |                                                |
| `before:2026-12-01` `after:…`  | Received before / on or after that day (local)     |
| `-term`                        | Excludes any of the above                          |

Best match first ranks the cached hits (a word in the subject counts most);
the server can't rank, so its other hits follow, newest first.

### Compose

| Key      | Action                           |
|----------|----------------------------------|
| `c`      | Compose new message              |
| `r`      | Reply to selected message        |
| `g`      | Reply to all                     |
| `f`      | Forward selected message         |
| `e`      | Edit a draft (in the Drafts folder) |
| `Ctrl-S` | Send (in compose mode): queued in the Outbox, it goes now, or when the account reconnects |
| `Ctrl-A` | Attach a file by path            |
| `Esc`    | Close compose, keeping the draft |
| `Ctrl-X` | Discard the draft (`y` confirms) |
| `Tab`    | Next field (To → Cc → Bcc → Subject → Body → Attachments); Bcc: blind copies, delivered, never shown to the others (your Sent copy keeps them) |
| `←` `→` `Delete` | Pick and remove an attachment (Attachments field) |
| `↑` `↓` `Enter` | In To or Cc, while contacts are suggested: pick one, fill it in (`Esc` hides them) |

#### Mail links

`neverlight-mail-tui 'mailto:bob@example.com?subject=Hi&body=Hello'` starts with compose open on that link's recipients, subject and text (quote the link: `&` and `?` mean something to the shell). A `mailto:` link followed in a message's original (its number, or a click in its window) opens compose here too, not another app. Nothing is sent until you send it. The link only fills compose: it can't change your sender, attach files or reach anything, and the status line names any blind copies (Bcc) it adds and says what it left out (fields other than recipients, subject and text). A message you're writing is kept: the link opens when you close it. A link that can't be read is refused with the reason, before the terminal is taken.

### Outbox

While a message waits to send or failed, an Outbox row sits under the folders.
Select it to list them; in the list:

| Key           | Action                                  |
|---------------|-----------------------------------------|
| `r`           | Retry now                               |
| `e` / `Enter` | Edit: back to a draft, open in compose  |
| `d`           | Discard, here and from Drafts           |

### Attachments

| Key            | Action                                                     |
|----------------|------------------------------------------------------------|
| `v`            | List the open conversation's attachments                   |
| `j` / `k`      | Pick one                                                   |
| `s`            | Save it to Downloads (never replaces a file)               |
| `o` / `Enter`  | Open it in the system's app (documents and media only)     |
| `Esc`          | Close the list                                             |

Images and text attachments (Markdown, plain text, CSV, JSON, …) show in
the preview under their message; text up to 64 KB, the rest via `v`.

Open saves a copy under your cache folder (`neverlight-mail/opened`) first.
Programs, scripts, installers, archives, HTML and SVG don't open; save them
and decide.

### Auto-reply

| Key            | Action                                                     |
|----------------|------------------------------------------------------------|
| `A`            | Open the account's auto-reply                              |
| `Tab` / `Shift-Tab` | Next / previous field                                 |
| `Space`        | Turn it on or off (on the first field)                     |
| `Ctrl-S`       | Save it                                                    |
| `Esc`          | Close without saving                                       |

The first day away and the day back are local dates, `YYYY-MM-DD`; replies
stop as the day back starts. Leave either blank for "from now" or "until
turned off", and the subject blank for the server's. While an account's
auto-reply is on, the status line says so and the account list marks it
`↩ away`.

The account's server has to offer it (JMAP's vacation response). On Fastmail,
an account signed in with the browser has it, and one with an API token if
the token was made with the Vacation response scope.

### Masked Email

Fastmail's per-site addresses, usually made by a password manager at
sign-up; `n` makes one here. A message sent to one says so under its date: `To: your masked address for
shop.example.com (on; M)`.

| Key            | Action                                                     |
|----------------|------------------------------------------------------------|
| `M`            | List the account's masked addresses, the open message's first |
| `↑` / `↓`      | Select                                                     |
| `n`            | New address: the site (`example.com` or the sign-up page's URL; Tab) and an optional note; Enter makes it, enabled. The status line shows it, to copy with the terminal's selection |
| `d`            | Disable: its mail goes straight to Trash                   |
| `e`            | Enable again                                               |
| `x` `x`        | Delete: its mail bounces (asks first)                      |
| `Esc`          | Close                                                      |

The list shows what still receives mail first, then disabled, then deleted
addresses. It's kept in the cache, so a message names its site offline.

On Fastmail, an account signed in with the browser has it, and one with an
API token if the token was made with the Masked Email scope. An account
signed in with the browser before this version asked for it: `M` offers a new
sign-in (Enter), which leaves the screen for the browser, then connects the
account again. Mail works either way.

### Contacts

Typing in To or Cc lists the contacts whose address, or a word of whose
name, starts with what you typed; Enter fills in `Name <address>, `. They come
from every address book the account's server offers (on Fastmail, your own
and your organization's shared one), synced when its folders load. Only
names and addresses are kept.

| Key            | Action                                                     |
|----------------|------------------------------------------------------------|
| `C`            | The account's contacts                                     |
| typing         | Search names and addresses                                 |
| `↑` / `↓`      | Select                                                     |
| `Enter`        | Write to the selected contact                              |
| `Esc`          | Close                                                      |

On Fastmail, an account signed in with the browser in this version has
them, and one with an API token if the token was made with the Contacts
scope. One signed in with the browser before gets them at its next sign-in.

### The original

The reading pane shows a message as safe text. Its original HTML, as the
sender made it, is shown by the HTML view helper `nl-html-view`, a separate
program around the system's web engine. The macOS app has it, at
`NeverlightMail.app/Contents/Helpers`; on Linux it's `apps/html-view-wpe` (WPE
WebKit; see the main README's optional runtime dependencies). The TUI finds it
there, beside its own binary, or on `PATH`. Remote content is blocked until you load it: loading it
tells the sender you read the message, and when. Without the helper, the
original isn't offered.

It's shown in a window when there's a desktop session (Wayland on Linux;
a local login on macOS, not ssh), or inline, as an image in the reading pane,
in terminals that show images (kitty, WezTerm, iTerm2, sixel; not
half-blocks). The newest message in the open conversation is shown.

| Key            | Action                                                     |
|----------------|------------------------------------------------------------|
| `O`            | Show the original, the preferred way (else the other)      |
| `W`            | Show it in a window                                        |
| `I`            | Show it inline                                             |
| `P`            | Switch which way `O` shows it (saved in `view.json`)       |
| `L`            | Load remote content in the original shown                  |

Inline:

| Key            | Action                                                     |
|----------------|------------------------------------------------------------|
| `↑` / `↓`, `k` / `j` | Scroll a line (the mouse wheel scrolls too)          |
| `PgUp` / `PgDn`, `b` / `Space` | Scroll a page                              |
| `g` / `G`      | Top / bottom                                               |
| a number, `Enter` | Open that link in the browser (listed under the page, with what it says) |
| `Esc` / `q`    | Close                                                      |

### Trusted senders

`t` lists the account's trusted senders, with the open message's sender on
top. `Enter` steps the selected address through *Ask each time*, *Always show
the original* and *Always show it with remote content*. `Esc` closes the
list and applies the levels it shows (one stepped past on the way never
applies), saved in `tui.json` (this client's own list, per account). A trusted sender's
newest message then shows as its original, inline, by itself, when your mail
server checked who sent it; otherwise it stays as text and the status line
says why. `Esc` shows the text. In a terminal that can't show the original
inline, the status line says so and `O` shows it as usual. How the sender is
checked: [Trusted senders](../../docs/trusted-senders.md).

### Multi-Account

| Key     | Action              |
|---------|---------------------|
| `1`-`9` | Switch to account N |


## Layout

```
┌──────────┬───────────────────┬────────────────────────┐
│ Folders  │ Messages          │ Preview [2 att, 1 img] │
│          │                   │                        │
│ INBOX(3) │ ● ★ From — Subj  │ Message body text...   │
│ Sent     │   [-3] From — Re: │                        │
│ Drafts   │     From — Re:   ├────────────────────────┤
│ Trash    │     From — Re:   │ ┌────────────────────┐ │
│ Archive  │   From — Subj    │ │  (inline image)    │ │
│          │                   │ └────────────────────┘ │
└──────────┴───────────────────┴────────────────────────┘
 Status bar / /search query_
```

## Architecture

```
src/
├── main.rs      — Terminal setup/restore, async event loop (tokio::select!)
├── app.rs       — App state, IMAP/cache/SMTP integration, key handling
├── compose.rs   — Compose state, quote/forward helpers
└── ui.rs        — Three-pane ratatui layout + compose overlay
```

All IMAP and SMTP operations run as background tasks via `tokio::spawn`, communicating results through an `mpsc` channel. The UI never blocks on network I/O.

Cache provides instant display of previously-seen folders, messages, and bodies while IMAP fetches authoritative data in the background.

## Dependencies

| Crate              | Purpose                                               |
|--------------------|-------------------------------------------------------|
| neverlight-mail-core     | Email engine (IMAP, SMTP, MIME, cache, config)        |
| ratatui            | TUI framework                                         |
| crossterm          | Terminal backend (raw mode, alternate screen, events) |
| ratatui-textarea   | Multiline text editor for compose                     |
| ratatui-image      | Inline image rendering (Sixel, Kitty, iTerm2, halfblocks) |
| image              | Image decoding (PNG, JPEG, GIF, etc.)                 |
| tokio              | Async runtime                                         |
| futures            | Stream utilities (IMAP IDLE)                          |
| anyhow             | Error handling                                        |
| log / env_logger   | `RUST_LOG` logging                                    |


## Terminal matters

Inline image quality depends entirely on what your terminal negotiates with `ratatui-image`. The app auto-detects the best available protocol at startup — same code, very different results:

| Terminal        | Protocol    | Image quality               |
|-----------------|-------------|-----------------------------|
| WezTerm         | Kitty/Sixel | Full-fidelity inline images |
| Kitty           | Kitty       | Full-fidelity inline images |
| iTerm2          | iTerm2      | Full-fidelity inline images |
| COSMIC Terminal | Halfblocks  | Block-based approximation   |
| Most others     | Halfblocks  | Block-based approximation   |
| Ghostty         | Kitty/Sixel | Full-fidelity inline images |


If your images look low-resolution or blocky, your terminal likely does not support an inline image protocol. Try WezTerm, Kitty, or iTerm2 for the full experience.

On iTerm2, inline image rendering uses OSC 1337 and may trigger a one-time permission prompt
(`Allow "<app>" to display inline images`). Choose `Allow` to enable rendering.

## Related

- [neverlight-mail-core](https://github.com/neverlight/neverlight-mail-core) — Headless email engine
- [neverlight-mail](https://github.com/jstelzer/neverlight-mail) — COSMIC desktop email client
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
