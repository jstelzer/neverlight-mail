# Spike: original HTML in WKWebView (#119, for #35)

Throwaway code from the spike; not built, packaged or used by the app.
Results are on #119. Kept as a reference for the real view and its test.
The Linux counterpart is `spike-wpe` (#36).

- `main.swift`: a macOS command-line harness. It shows a message in an
  offscreen `WKWebView`. The message is served by a scheme handler at
  `nl-msg://message/`, which can carry a real `Content-Security-Policy`
  header, and `cid:` parts come from a second handler. Each network vector
  points at its own path on a local listener, and every connection and
  request is recorded. It runs six configurations:
  0. a control, with JavaScript on;
  1. JavaScript off;
  2. the content rule list;
  3. the CSP header;
  4. a dead proxy (`WKWebsiteDataStore.proxyConfigurations`, failover off);
  5. all three.

  Every navigation except the message itself is refused, in every
  configuration.
- `corpus.html`: the hostile message (the WPE spike's vectors), with `{u}`
  replaced by the listener's URL.
- `links.html`: one hostname per resource hint, to see which one escapes
  the CSP (read the result in a firewall's connection log, e.g. Little
  Snitch).
- `proxy_observer.py`: a stand-in proxy that prints what it's asked for, to
  check that loads go through the proxy configuration at all.

```sh
xcrun swiftc -swift-version 5 -O -o wkspike main.swift
./wkspike corpus.html [--snapshot-dir DIR] [--message FILE.html --parts DIR]
```

Environment, for the variants run on #119:
- `NL_RUNS=2,3`: only these configurations.
- `NL_HOST=<address>`: bind the listener there instead of 127.0.0.1.
- `NL_URL=http://host`: point the vectors at this URL instead of the
  listener (hostnames, public IP literals).
- `NL_PROXY_PORT=N`: the proxy configuration's port (9, nothing, by
  default; `proxy_observer.py` listens on 18999).
