# Spike: original HTML in WPE WebKit (#36, for #35)

Throwaway code from the spike; not built, packaged or used by any client.
Results are on #36. Kept as a reference for the real helper.

- `nl_html_view.py`: shows one message's HTML in WPE WebKit 2.0 (GObject
  bindings), from a string, with `cid:` parts from a directory. Remote
  content is blocked by three layers, each sufficient alone: a content
  filter, a default CSP, and a dead proxy. JavaScript is off, every
  navigation is refused, and link clicks print as JSON on stdout. Headless
  (`--headless --snapshot out.png`) or a Wayland window.
- `leaktest.py`: a hostile message with each network vector pointing at
  its own path on a local listener. It runs the helper with remote content
  allowed (the control) and blocked, per layer, and reports every request.

Needs the WPE WebKit 2.0 API and PyGObject (Arch: `wpewebkit`,
`python-gobject`). Always start the helper with a private
`XDG_CACHE_HOME`: WebKit's sandbox otherwise gives the web process the
user's cache directory read-write.

    python3 leaktest.py nl_html_view.py            # or under: unshare -rn sh -c 'ip link set lo up && …'
    XDG_CACHE_HOME=$(mktemp -d) python3 nl_html_view.py message.html --parts parts/
