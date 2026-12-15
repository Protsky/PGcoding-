#!/usr/bin/env python3
"""Baseline for the benchmark: the same GET/PUT/DELETE /kv/{key} API as kvd, in memory
only (no log), on the standard library's ThreadingHTTPServer with HTTP/1.1 keep-alive.

    python3 bench/py_kv.py PORT_FILE
"""
import sys
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import unquote

store = {}
lock = threading.Lock()
version = [0]


class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    disable_nagle_algorithm = True  # headers and body are written separately

    def log_message(self, *args):
        pass

    def key(self):
        if not self.path.startswith("/kv/") or len(self.path) == 4:
            self.reply(404, b"not found")
            return None
        return unquote(self.path[4:])

    def reply(self, status, body=b"", etag=None):
        self.send_response(status)
        self.send_header("Content-Length", str(len(body)))
        if etag is not None:
            self.send_header("ETag", '"%d"' % etag)
        self.end_headers()
        if body and self.command != "HEAD":
            self.wfile.write(body)

    def do_GET(self):
        k = self.key()
        if k is None:
            return
        with lock:
            e = store.get(k)
        if e is None:
            self.reply(404, b"not found")
        else:
            self.reply(200, e[0], e[1])

    do_HEAD = do_GET

    def do_PUT(self):
        n = int(self.headers.get("Content-Length", "0"))
        body = self.rfile.read(n)
        k = self.key()
        if k is None:
            return
        with lock:
            version[0] += 1
            new = k not in store
            store[k] = (body, version[0])
            v = version[0]
        self.reply(201 if new else 200, b"", v)

    def do_DELETE(self):
        k = self.key()
        if k is None:
            return
        with lock:
            found = store.pop(k, None) is not None
        self.reply(204 if found else 404)


def main():
    srv = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    srv.daemon_threads = True
    with open(sys.argv[1], "w") as f:
        f.write("%d\n" % srv.server_address[1])
    srv.serve_forever()


if __name__ == "__main__":
    main()
