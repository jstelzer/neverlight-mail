# Claude Context: nl-html-view on Linux (html-view-wpe)

The HTML view helper on Linux (#36): shows a message's original HTML in WPE
WebKit (the 2.0 API) for the clients, over `crates/html-view/PROTOCOL.md`.
Python through PyGObject, so it builds nothing; the clients never link WPE
(LGPL). The macOS helper (`apps/macos`, `WKWebView`) is the reference: the
same locked-down view, the same tests.

- **Running it:** `nl-html-view` is a launcher: `uv sync --frozen` into
  `~/.cache/neverlight-mail/nl-html-view/venv` (from `uv.lock`: PyGObject,
  pycairo; quick when nothing changed), then `python -m nl_html_view` with
  `src/` on `PYTHONPATH` (`[tool.uv] package = false`). Only the protocol goes
  to stdout. `nl-html-view snapshot --width N [--scale S] [--allow-remote] <
  message.html > page.png` without a client.
- **src/nl_html_view/:** `protocol.py` (requests in, events out; no engine),
  `png.py` (WebKit's BGRA to an RGB PNG, standard library), `wpe.py` (the GI
  versions), `view.py` (`Engine`: the web context, `nl-msg:` and `cid:`
  served per view, the compiled content filter; a view: page scripts off
  (`enable-javascript-markup`; our own scripts run through the API), an
  ephemeral session through a dead proxy, the CSP header, every navigation
  refused but the message's first load, links out), `snapshot.py` (headless:
  a view `width * scale` device pixels wide at zoom `scale`, one pixel tall,
  lazy images made eager, sized to the page, images waited for (5 s at most),
  measured again, captured; a page still loading after `LOAD_WAIT`, 10 s, is
  stopped and drawn as it is, so a host that never answers can't hold it), `window.py` (one Wayland window a session; the
  WPE view's `closed` signal is the protocol's `closed`), `session.py` (the
  hello, requests read on a thread and run in order on the main loop).
- **Modes:** `snapshot` always (WPE's headless platform: no display needed,
  ssh included); `window` only with `WAYLAND_DISPLAY` and a display WPE can
  open (WPE has no X11 platform).
- **Checks:** `just lint-wpe` (ruff, in `just check`); `just test-wpe` on a
  host with WPE 2.0 (abyss; CI's Ubuntu 24.04 has no 2.0 API): the protocol
  and PNG, then the helper over its pipes: hello, whole-page snapshots, a
  short page, `cid:` parts, a lazy image far down, scripts not running, the
  leak test (the macOS tests' hostile corpus at a loopback watcher, blocked:
  no request; allowed: only TLS handshakes reach it, never a request in the
  clear (`upgrade-insecure-requests`, #202), and `no_images`, scripts, frames
  and objects, reaches nothing), a host that never answers,
  resize and remote, a bad request, the command line.
- **Shipped** in the Linux release tarball (`just dist-linux`): the launcher,
  `pyproject.toml`, `uv.lock` and `src/nl_html_view/*.py` in
  `share/neverlight-mail/html-view/` (no tests, no dotfiles;
  `dist/verify-artifacts.sh` lists every file, so a new module goes in its
  spec too). `dist/linux/install.sh` copies them under the prefix and links
  `bin/nl-html-view` to the launcher (beside the clients, where `locate()`
  looks first); `--uninstall` removes them and the venv. The launcher writes
  nothing beside itself, so a root-owned prefix works.
- **Licenses:** WPE, PyGObject and pycairo are LGPL; only this helper, a
  separate program, loads them. The clients and their `cargo deny` are
  untouched.
- **Dependencies:** pinned in `pyproject.toml` and `uv.lock`; bump them
  deliberately (`uv lock --upgrade-package`), in their own PR.
  `just check-security` scans `uv.lock` with osv-scanner (advisories, and
  licenses against the justfile's `wpe_licenses`: deny.toml's plus LGPL and
  MPL), and `just sbom … linux` exports it as the tarball's third SBOM
  (`<artifact>.nl-html-view.cdx.json`, uv's CycloneDX export), attested
  with the others.
- **Licenses:** uv's export has none, so `licenses.toml` holds each
  dependency's SPDX expression, read from the package's own source at its
  locked version (deps.dev drops PyGObject's "or later"; its 0BSD part is a
  bundled header). `tools/licenses.py fill` writes them into the SBOM;
  `licenses.py check` (in `just check-security`) fails unless the table
  covers `uv.lock` at its versions, so a new dependency or version gets its
  license read in the same PR. Its tests run in `just lint-wpe`. Neither
  file ships in the tarball.
