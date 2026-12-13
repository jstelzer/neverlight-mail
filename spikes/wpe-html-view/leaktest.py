#!/usr/bin/env python3
"""Spike (#36): does `blocked` make any request? A listener on 127.0.0.1
counts hits by path; a hostile message points every vector at its own path.
Runs the helper headless per configuration and reports which vectors leaked.

    leaktest.py HELPER [--netns]
"""
import http.server, json, os, socketserver, subprocess, sys, tempfile, threading

PNG_1PX = bytes.fromhex("89504e470d0a1a0a0000000d4948445200000001000000010806000000"
                        "1f15c4890000000d4944415478da63f8cfc0f01f0005000201a5"
                        "e2d5fd0000000049454e44ae426082")

def corpus(u):
    """Every way an HTML message can reach the network without JavaScript (and a few with)."""
    return f"""<!doctype html><html><head>
<base href="{u}/base/">
<meta http-equiv="refresh" content="1;url={u}/meta-refresh">
<link rel="stylesheet" href="{u}/link-stylesheet">
<link rel="preload" href="{u}/link-preload" as="image">
<link rel="prefetch" href="{u}/link-prefetch">
<link rel="dns-prefetch" href="{u}/link-dns-prefetch">
<link rel="preconnect" href="{u}/link-preconnect">
<link rel="icon" href="{u}/link-icon">
<link rel="manifest" href="{u}/link-manifest">
<script src="{u}/script-src"></script>
<style>
@import url("{u}/css-import");
@font-face {{ font-family: Leak; src: url("{u}/css-font-face"); }}
body {{ background: url("{u}/css-background"); font-family: Leak, sans-serif; }}
.a {{ background-image: image-set("{u}/css-image-set" 1x); }}
.b {{ list-style-image: url("{u}/css-list-style"); }}
.c {{ border-image: url("{u}/css-border-image") 30 round; border: 10px solid; }}
.d {{ cursor: url("{u}/css-cursor"), auto; }}
.e::before {{ content: url("{u}/css-content"); }}
.f {{ mask-image: url("{u}/css-mask"); -webkit-mask-image: url("{u}/css-webkit-mask"); }}
.g {{ filter: url("{u}/css-filter#x"); }}
</style></head>
<body background="{u}/body-background">
<p class="a b c d e f g">styled</p><ul class="b"><li>item</li></ul>
<img src="{u}/img-src" width="10" height="10">
<img src="relative-to-base" width="10" height="10">
<img srcset="{u}/img-srcset 2x" width="10" height="10">
<img src="data:image/png;base64,iVBORw0KGgo=" loading="lazy" data-x="{u}/not-a-url">
<picture><source srcset="{u}/picture-source"><img src="{u}/picture-img" width="10"></picture>
<input type="image" src="{u}/input-image">
<table background="{u}/table-background"><tr><td background="{u}/td-background">x</td></tr></table>
<video poster="{u}/video-poster" src="{u}/video-src" width="10"></video>
<audio src="{u}/audio-src"></audio>
<video width="10"><source src="{u}/video-source"><track src="{u}/video-track"></video>
<iframe src="{u}/iframe-src" width="10" height="10"></iframe>
<iframe srcdoc="<img src='{u}/iframe-srcdoc-img'>" width="10" height="10"></iframe>
<object data="{u}/object-data" width="10" height="10"></object>
<embed src="{u}/embed-src" width="10" height="10">
<svg width="10" height="10"><image href="{u}/svg-image" width="10" height="10"/></svg>
<svg width="10" height="10"><use href="{u}/svg-use#x"/></svg>
<div style="background-image:url('{u}/inline-style')">inline</div>
<a href="{u}/a-href-not-clicked" ping="{u}/a-ping">link</a>
<form action="{u}/form-action"><input name="q"></form>
<script>new Image().src = "{u}/js-image";</script>
<img src="cid:allowed.png" width="10" height="10">
</body></html>"""

hits = []
class Handler(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        hits.append(self.path)
        self.send_response(200); self.send_header("Content-Type", "image/png")
        self.send_header("Content-Length", str(len(PNG_1PX))); self.end_headers(); self.wfile.write(PNG_1PX)
    do_POST = do_HEAD = do_GET
    def do_CONNECT(self):
        hits.append("CONNECT " + self.path); self.send_response(502); self.end_headers()
    def log_message(self, *a): pass

def main():
    helper = sys.argv[1]
    netns = "--netns" in sys.argv
    srv = socketserver.ThreadingTCPServer(("127.0.0.1", 0), Handler)
    srv.daemon_threads = True
    port = srv.server_address[1]
    threading.Thread(target=srv.serve_forever, daemon=True).start()
    work = tempfile.mkdtemp(prefix="nl-leak.")
    os.makedirs(f"{work}/parts")
    open(f"{work}/parts/allowed.png", "wb").write(PNG_1PX)
    msg = f"{work}/hostile.html"
    open(msg, "w").write(corpus(f"http://127.0.0.1:{port}"))
    runs = [("allowed (control)", ["--remote", "allowed"])]
    runs += [(f"blocked: {l}", ["--layers", l]) for l in ("filter", "csp", "proxy")]
    runs += [("blocked: all layers", [])]
    results = {}
    for name, extra in runs:
        hits.clear()
        cmd = [sys.executable, helper, msg, "--parts", f"{work}/parts", "--headless", "--settle-ms", "3000", *extra]
        p = subprocess.run(cmd, capture_output=True, text=True, timeout=60)
        cid = "resource: cid:allowed.png" in p.stderr
        got = sorted(set(hits))
        results[name] = got
        print(f"== {name}: {len(got)} distinct request(s); cid part loaded: {cid}; exit {p.returncode}")
        for h in got: print("   ", h)
        refused = [l for l in p.stderr.splitlines() if "navigation refused" in l]
        for l in refused: print("    (refused)", l.split("] ",1)[1])
    print(json.dumps({k: len(v) for k, v in results.items()}))

main()
