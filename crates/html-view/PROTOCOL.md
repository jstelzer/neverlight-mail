# The HTML view helper protocol, version 1

A client (the TUI, COSMIC) shows a message's original HTML (#35) by running a
helper, `nl-html-view`, built on the platform's own web engine: WPE WebKit on
Linux, `WKWebView` on macOS (#36). This is what a helper implements. The Rust
side is this crate; `src/protocol.rs` is the same contract in types, and its
tests pin the exact JSON.

## Transport

- The client starts the helper with no arguments and talks over its stdin
  (requests) and stdout (events).
- One message per line: a JSON object, UTF-8, ending in `\n`. Blank lines are
  ignored. Nothing else may be written to stdout; diagnostics go to stderr,
  which the client logs.
- Every message has a `type`. A field holding bytes is standard base64 (with
  padding) in a JSON string; `\/` escapes are fine.
- Lines from the helper are at most 128 MiB.
- The helper exits on `close`, and when its stdin ends.

## Startup

The helper's first line, before reading anything:

```json
{"type":"hello","protocol":1,"modes":["window","snapshot"]}
```

`modes` lists what it can do here, now: `window` only with a desktop session
to open one in, `snapshot` only if it can render offscreen. A client refuses
any other `protocol` and never asks for a mode that isn't listed.

## Requests (client to helper)

### `show`

```json
{"type":"show","html":"<p>…</p>","parts":[{"content_id":"logo@x","mime_type":"image/png","data":"iVBOR…"}],
 "remote":"blocked","mode":{"kind":"window","title":"Spring sale"}}
```

Show this message, replacing whatever was shown.

- `html`: prepared by core (`get_original`, html-safe-md's
  `prepare_original`): every `<link>` but a stylesheet already removed.
- `parts`: what `cid:<content_id>` references in the HTML resolve to. A `cid:`
  naming no part loads nothing.
- `remote`: `blocked` or `allowed` (below).
- `mode`:
  - `{"kind":"window","title":…}`: the helper's own window. Link clicks and
    the window closing come back as events.
  - `{"kind":"snapshot","width":800,"scale":2.0}`: no window. Lay the page
    out `width` CSS pixels wide, render its **whole** height at `scale`
    device pixels per CSS pixel, and send one `snapshot` event. A snapshot
    never waits on the network for long: a page still loading after 10 s is
    stopped and drawn as it is, and images get 5 s more at most, so a host
    that takes a connection and never answers can't hold it.

### `remote`

```json
{"type":"remote","remote":"allowed"}
```

Show the current message again with remote content allowed (or blocked
again): a window reloads in place, snapshot mode sends a new `snapshot`.

### `resize`

```json
{"type":"resize","width":640}
```

Snapshot mode: render the current message again at this width and send a new
`snapshot`.

### `close`

```json
{"type":"close"}
```

Close the window, if any, and exit.

## Events (helper to client)

| Event | When |
|---|---|
| `{"type":"snapshot","png":"…","width":1600,"height":9000}` | A snapshot request is done. `width` and `height` in device pixels. |
| `{"type":"link","url":"https://…"}` | The reader followed a link in the window. The helper doesn't open it; the client does. |
| `{"type":"closed"}` | The reader closed the window. The helper then exits. |
| `{"type":"error","message":"…"}` | A request failed (bad base64, no display). The helper keeps running. |

## What `blocked` must guarantee

Nothing in the message reaches the network: no request, no DNS lookup, no
preconnect, to any host, loopback included. A helper meets this with
independent layers, each enough by itself, as the macOS app does (#119) and
both helpers do (#36):

1. The engine's content rules block every network scheme (`http`, `https`,
   `ws`, `wss`, `ftp`, `file`, `blob`), leaving `data:`, `cid:` and the
   message's own scheme.
2. A Content-Security-Policy on the message: `default-src 'none'`, images,
   media and fonts from `data:` and `cid:` only, inline styles.
3. A network session sent through a dead proxy, with no failover.

In both modes:

- JavaScript is off.
- Storage is ephemeral (no cookies, cache or history kept).
- No file access.
- Every navigation is refused except the message's own load. A followed link
  becomes a `link` event; frames, `<object>`, `<embed>` and `<meta refresh>`
  load nothing.

`allowed` drops layers 1 and 3 and widens the CSP to remote images, media,
fonts and styles, with `upgrade-insecure-requests`: a plain `http:` URL is
asked for as `https:`, so nothing from the message travels in the clear, on
any platform (#202). A host with no HTTPS stays broken. Scripts, frames,
forms and objects stay off.

A helper proves `blocked` with a leak test: a hostile message pointing every
vector at a local listener, which must see nothing (macOS:
`OriginalHTMLLeakTests`). Allowed, the listener sees only TLS handshakes,
never a request in the clear, and a message whose only remote parts are
scripts, frames and objects reaches nothing.

## Command line

A helper also renders without a client, for checking fidelity by hand and for
tests:

```sh
nl-html-view snapshot --width 1200 [--scale 2] [--allow-remote] < message.html > page.png
nl-html-view snapshot --width 1200 < message.html | wezterm imgcat
```

The HTML comes from stdin as is (no parts, so `cid:` images are missing),
blocked unless `--allow-remote`.
