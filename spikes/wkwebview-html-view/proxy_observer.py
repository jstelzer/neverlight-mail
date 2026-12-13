import socket, threading, sys
s = socket.socket(); s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1); s.bind(("127.0.0.1", 18999)); s.listen(64)
def h(c):
    d = c.recv(4096).split(b"\r\n")[0]
    print("PROXY SAW:", d.decode(errors="replace"), flush=True); c.close()
s.settimeout(float(sys.argv[1]))
try:
    while True:
        c,_ = s.accept(); threading.Thread(target=h, args=(c,)).start()
except Exception: pass
