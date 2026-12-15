#!/usr/bin/env python3
"""End-to-end tests of kvd and kvload over real localhost sockets.

    python3 tests/integration.py KVD KVLOAD WORKDIR [STRESS]

Starts kvd on a free port (--port 0 --port-file) in fresh data directories under
WORKDIR and drives it with raw sockets, so that malformed and adversarial input can be
sent byte by byte. STRESS (default 2000) scales the connection-churn and kvload runs.
Exits non-zero if any check fails.
"""
import hashlib
import json
import os
import signal
import socket
import struct
import subprocess
import sys
import time

KVD, KVLOAD, WORK = sys.argv[1], sys.argv[2], sys.argv[3]
STRESS = int(sys.argv[4]) if len(sys.argv) > 4 else 2000
failures = []
checks = 0


def check(cond, what):
    global checks
    checks += 1
    if not cond:
        failures.append(what)
        print("FAIL:", what, flush=True)


class Server:
    n = 0
    all = []

    def __init__(self, *extra, data=None):
        Server.n += 1
        self.dir = data or os.path.join(WORK, "data%d" % Server.n)
        os.makedirs(self.dir, exist_ok=True)
        self.port_file = os.path.join(WORK, "port%d" % Server.n)
        if os.path.exists(self.port_file):
            os.remove(self.port_file)
        self.err = open(os.path.join(WORK, "kvd%d.err" % Server.n), "w+")
        self.proc = subprocess.Popen([KVD, "--dir", self.dir, "--port", "0", "--port-file", self.port_file] + list(extra),
                                     stdout=subprocess.DEVNULL, stderr=self.err)
        for _ in range(500):
            if os.path.exists(self.port_file) and open(self.port_file).read().endswith("\n"):
                break
            if self.proc.poll() is not None:
                break
            time.sleep(0.01)
        Server.all.append(self)
        with open(os.path.join(WORK, "pids"), "a") as f:  # for run_tests.sh to clean up
            f.write("%d\n" % self.proc.pid)
        self.port = int(open(self.port_file).read()) if os.path.exists(self.port_file) else None

    def alive(self):
        return self.proc.poll() is None

    def stderr(self):
        self.err.flush()
        self.err.seek(0)
        return self.err.read()

    def kill(self):
        if self.alive():
            self.proc.kill()
        self.proc.wait()

    def shutdown(self):
        try:
            status, _, _ = request(self.port, "POST", "/admin/shutdown")
        except OSError:
            status = None
        try:
            code = self.proc.wait(timeout=10)
        except subprocess.TimeoutExpired:
            self.kill()
            code = None
        return status, code

    def fds(self):
        return len(os.listdir("/proc/%d/fd" % self.proc.pid))

    def rss_kb(self):
        for line in open("/proc/%d/status" % self.proc.pid):
            if line.startswith("VmRSS:"):
                return int(line.split()[1])
        return -1

    def hwm_kb(self):
        for line in open("/proc/%d/status" % self.proc.pid):
            if line.startswith("VmHWM:"):
                return int(line.split()[1])
        return -1


def connect(port, timeout=10):
    s = socket.create_connection(("127.0.0.1", port), timeout=timeout)
    return s


LEFTOVER = {}  # bytes read past the end of a response, per socket


def read_response(s, head_request=False):
    """Reads one response from socket s; returns (status, headers, body) or None at EOF."""
    buf = LEFTOVER.pop(s, b"")
    while b"\r\n\r\n" not in buf:
        chunk = s.recv(65536)
        if not chunk:
            return None
        buf += chunk
    head, _, rest = buf.partition(b"\r\n\r\n")
    lines = head.decode("latin-1").split("\r\n")
    status = int(lines[0].split(" ")[1])
    headers = {}
    for line in lines[1:]:
        k, _, v = line.partition(":")
        headers[k.strip().lower()] = v.strip()
    n = 0 if head_request or status in (100, 204, 304) else int(headers.get("content-length", "0"))
    while len(rest) < n:
        chunk = s.recv(1 << 20)
        if not chunk:
            break
        rest += chunk
    body = rest[:n]
    if len(rest) > n:
        LEFTOVER[s] = rest[n:]
    if status == 100:
        return read_response(s, head_request)
    return status, headers, body


def raw(port, data, timeout=10):
    """Sends raw bytes on a fresh connection, returns the first response and whether
    the server then closed the connection."""
    s = connect(port, timeout)
    s.sendall(data)
    r = read_response(s)
    s.settimeout(2)
    try:
        closed = s.recv(1) == b""
    except socket.timeout:
        closed = False
    except ConnectionResetError:
        closed = True
    s.close()
    return r, closed


def request(port, method, target, body=b"", headers=None, sock=None):
    own = sock is None
    s = sock or connect(port)
    h = "".join("%s: %s\r\n" % kv for kv in (headers or {}).items())
    cl = "Content-Length: %d\r\n" % len(body) if body or method in ("PUT", "POST") else ""
    s.sendall(("%s %s HTTP/1.1\r\nHost: t\r\n%s%s\r\n" % (method, target, h, cl)).encode() + body)
    r = read_response(s, method == "HEAD")
    if own:
        s.close()
    return r


def stats(port):
    return json.loads(request(port, "GET", "/stats")[2])


# ---------------------------------------------------------------------------------

def test_basics(srv):
    p = srv.port
    st, h, _ = request(p, "PUT", "/kv/hello", b"world")
    check(st == 201 and h.get("etag") == '"1"', "PUT new key gives 201 and ETag \"1\"")
    st, h, b = request(p, "GET", "/kv/hello")
    check(st == 200 and b == b"world" and h.get("content-type") == "application/octet-stream", "GET returns the value")
    st, h, b = request(p, "HEAD", "/kv/hello")
    check(st == 200 and h.get("content-length") == "5" and b == b"", "HEAD gives the length, no body")
    allbytes = bytes(range(256)) * 4
    st, _, _ = request(p, "PUT", "/kv/bin%2Fkey%20%C3%A9", allbytes)
    check(st == 201, "PUT binary value under an encoded key")
    st, _, b = request(p, "GET", "/kv/bin%2Fkey%20%C3%A9")
    check(b == allbytes, "binary value round trips byte for byte")
    st, _, _ = request(p, "PUT", "/kv/hello", b"again", {"If-Match": '"999"'})
    check(st == 412, "If-Match with a stale ETag gives 412")
    st, h, _ = request(p, "PUT", "/kv/hello", b"again", {"If-Match": '"1"'})
    check(st == 200 and h.get("etag") == '"3"', "If-Match with the current ETag replaces")
    st, _, _ = request(p, "PUT", "/kv/hello", b"x", {"If-None-Match": "*"})
    check(st == 412, "If-None-Match: * refuses to overwrite")
    st, _, _ = request(p, "GET", "/kv/hello", headers={"If-None-Match": '"3"'})
    check(st == 304, "conditional GET gives 304")
    st, _, _ = request(p, "DELETE", "/kv/hello")
    check(st == 204, "DELETE gives 204")
    st, _, _ = request(p, "DELETE", "/kv/hello")
    check(st == 404, "second DELETE gives 404")
    st, _, _ = request(p, "PATCH", "/kv/hello")
    check(st == 405, "unknown method gives 405")
    # TTL
    st, _, _ = request(p, "PUT", "/kv/ttl", b"soon gone", {"X-TTL": "1"})
    check(st == 201, "PUT with X-TTL")
    check(request(p, "GET", "/kv/ttl")[0] == 200, "value readable before its TTL")
    time.sleep(1.3)
    check(request(p, "GET", "/kv/ttl")[0] == 404, "value gone after its TTL")
    check(request(p, "PUT", "/kv/ttl", b"x", {"X-TTL": "-3"})[0] == 400, "bad X-TTL gives 400")
    # listing
    for i in range(30):
        request(p, "PUT", "/kv/list/%02d" % i, b"v%d" % i)
    st, _, b = request(p, "GET", "/kv?prefix=list/&limit=10")
    j = json.loads(b)
    check(st == 200 and j["count"] == 10 and j["truncated"] and j["next_after"] == "list/09", "listing with a limit")
    j2 = json.loads(request(p, "GET", "/kv?prefix=list/&after=list/09&limit=100")[2])
    check(j2["count"] == 20 and not j2["truncated"], "listing continues after a key")
    check(request(p, "GET", "/kv?limit=abc")[0] == 400, "bad limit gives 400")
    # batch
    ops = [{"op": "put", "key": "b1", "value": "one"}, {"op": "put", "key": "b2", "value_b64": "AAEC/w=="},
           {"op": "delete", "key": "list/00"}]
    st, _, b = request(p, "POST", "/batch", json.dumps(ops).encode())
    check(st == 200 and json.loads(b)["applied"] == 3, "batch applies all operations")
    check(request(p, "GET", "/kv/b2")[2] == b"\x00\x01\x02\xff", "batch value_b64 is decoded")
    ops = [{"op": "put", "key": "b3", "value": "x"}, {"op": "delete", "key": "b1", "if_match": '"1"'}]
    st, _, b = request(p, "POST", "/batch", json.dumps(ops).encode())
    check(st == 412 and json.loads(b)["index"] == 1, "failing batch names the operation")
    check(request(p, "GET", "/kv/b3")[0] == 404, "failing batch applies nothing")
    check(request(p, "POST", "/batch", b"[1,2")[0] == 400, "malformed batch JSON gives 400")
    check(request(p, "POST", "/batch", b"\xff\xfe")[0] == 400, "non-UTF-8 batch gives 400")
    # health and stats
    check(json.loads(request(p, "GET", "/health")[2])["status"] == "ok", "health is ok")
    s = stats(p)
    check(s["keys"] >= 30 and s["puts"] >= 30, "stats count keys and puts")


def test_big_values(srv):
    p = srv.port
    big = os.urandom(16 * 1024 * 1024)
    t0 = time.time()
    st, _, _ = request(p, "PUT", "/kv/big", big)
    t1 = time.time()
    check(st == 201, "PUT 16 MiB value")
    st, h, b = request(p, "GET", "/kv/big")
    t2 = time.time()
    check(st == 200 and hashlib.sha256(b).digest() == hashlib.sha256(big).digest(), "GET 16 MiB value back intact")
    print("  16 MiB PUT %.0f ms, GET %.0f ms" % ((t1 - t0) * 1000, (t2 - t1) * 1000))
    # Expect: 100-continue, as curl sends it
    s = connect(p)
    s.sendall(b"PUT /kv/cont HTTP/1.1\r\nHost: t\r\nExpect: 100-continue\r\nContent-Length: 5\r\n\r\n")
    first = s.recv(100)
    check(first.startswith(b"HTTP/1.1 100 Continue"), "Expect: 100-continue gets 100 Continue")
    s.sendall(b"hello")
    r = read_response(s)
    check(r and r[0] == 201, "body after 100 Continue is accepted")
    s.close()
    # chunked upload
    s = connect(p)
    s.sendall(b"PUT /kv/chunked HTTP/1.1\r\nHost: t\r\nTransfer-Encoding: chunked\r\n\r\n")
    for part in (b"hel", b"lo ", b"\x00\xff"):
        s.sendall(b"%x\r\n%s\r\n" % (len(part), part))
        time.sleep(0.01)
    s.sendall(b"0\r\n\r\n")
    r = read_response(s)
    check(r and r[0] == 201, "chunked PUT accepted")
    s.close()
    check(request(p, "GET", "/kv/chunked")[2] == b"hello \x00\xff", "chunked body stored exactly")


def test_pipelining_and_splits(srv):
    p = srv.port
    s = connect(p)
    reqs = b"".join(b"PUT /kv/pipe%d HTTP/1.1\r\nHost: t\r\nContent-Length: %d\r\n\r\n%s" % (i, len(b"v%d" % i), b"v%d" % i)
                    for i in range(100))
    reqs += b"".join(b"GET /kv/pipe%d HTTP/1.1\r\nHost: t\r\n\r\n" % i for i in range(100))
    s.sendall(reqs)
    ok = True
    for i in range(100):
        r = read_response(s)
        ok = ok and r is not None and r[0] == 201
    for i in range(100):
        r = read_response(s)
        ok = ok and r is not None and r[0] == 200 and r[2] == b"v%d" % i
    check(ok, "200 pipelined requests answered in order")
    s.close()
    # one request sent a byte at a time
    s = connect(p)
    s.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
    data = b"PUT /kv/split HTTP/1.1\r\nHost: t\r\nContent-Length: 4\r\n\r\n\x80\x00\xbf\n"
    for i in range(len(data)):
        s.sendall(data[i:i + 1])
        time.sleep(0.002)
    r = read_response(s)
    check(r and r[0] == 201, "request split into single bytes")
    s.close()
    check(request(p, "GET", "/kv/split")[2] == b"\x80\x00\xbf\n", "split request stored exactly")


def test_malformed(srv):
    p = srv.port
    cases = [
        (b"GARBAGE\r\n\r\n", 400, "request line without target"),
        (b"\x16\x03\x01\x02\x00\x01\x00\x01\xfc\x03\x03", 400, "TLS handshake bytes"),
        (b"GET / HTTP/1.1\nHost: t\n\n", 400, "bare LF line endings"),
        (b"GET / HTTP/2.0\r\nHost: t\r\n\r\n", 505, "HTTP/2.0"),
        (b"GET / HTTP/1.1\r\n\r\n", 400, "missing Host"),
        (b"GET / HTTP/1.1\r\nHost: t\r\nBad Header\r\n\r\n", 400, "header without colon"),
        (b"GET / HTTP/1.1\r\nHost: t\r\nX: \xff\xfe\r\n\r\n", 400, "invalid UTF-8 in a header"),
        (b"GET /\xc3\xa9 HTTP/1.1\r\nHost: t\r\n\r\n", 400, "non-ASCII target"),
        (b"GET / HTTP/1.1\r\nHost: t\r\nX: a\x00b\r\n\r\n", 400, "NUL in a header"),
        (b"PUT /kv/a HTTP/1.1\r\nHost: t\r\nContent-Length: -5\r\n\r\n", 400, "negative Content-Length"),
        (b"PUT /kv/a HTTP/1.1\r\nHost: t\r\nContent-Length: 99999999999999999999999\r\n\r\n", 413, "overflowing Content-Length"),
        (b"PUT /kv/a HTTP/1.1\r\nHost: t\r\nContent-Length: 1\r\nContent-Length: 2\r\n\r\nab", 400, "conflicting Content-Length"),
        (b"PUT /kv/a HTTP/1.1\r\nHost: t\r\nContent-Length: 3\r\nTransfer-Encoding: chunked\r\n\r\n", 400, "CL with TE"),
        (b"PUT /kv/a HTTP/1.1\r\nHost: t\r\nTransfer-Encoding: chunked\r\n\r\nzz\r\nab\r\n0\r\n\r\n", 400, "bad chunk size"),
        (b"PUT /kv/a HTTP/1.1\r\nHost: t\r\nTransfer-Encoding: chunked\r\n\r\n2\r\nabc\r\n0\r\n\r\n", 400, "chunk longer than its size"),
        (b"PUT /kv/a HTTP/1.1\r\nHost: t\r\nTransfer-Encoding: gzip\r\n\r\n", 501, "unknown transfer coding"),
        (b"GET /" + b"a" * 9000 + b" HTTP/1.1\r\nHost: t\r\n\r\n", 414, "9000-byte URI"),
        (b"GET / HTTP/1.1\r\nHost: t\r\nX: " + b"a" * 20000 + b"\r\n\r\n", 431, "20 KB header"),
        (b"GET / HTTP/1.1\r\nHost: t\r\n" + b"".join(b"X%d: v\r\n" % i for i in range(150)) + b"\r\n", 431, "150 headers"),
        (b"PUT /kv/a HTTP/1.1\r\nHost: t\r\nContent-Length: 200000000\r\n\r\n", 413, "body over the limit (refused before it is sent)"),
        (b"GET / HTTP/1.1\r\nHost: t\r\nExpect: 200-ok\r\n\r\n", 417, "unknown Expect"),
    ]
    for data, want, what in cases:
        r, closed = raw(p, data)
        check(r is not None and r[0] == want and closed, "%s -> %d and close (got %s)" % (what, want, r and r[0]))
    # keys
    check(request(p, "GET", "/kv/")[0] == 400, "empty key gives 400")
    check(request(p, "GET", "/kv/%zz")[0] == 400, "bad escape in key gives 400")
    check(request(p, "GET", "/kv/%ff")[0] == 400, "non-UTF-8 key gives 400")
    check(request(p, "GET", "/kv/" + "k" * 1100)[0] == 400, "over-long key gives 400")
    check(request(p, "GET", "/nothing")[0] == 404, "unknown path gives 404")
    # random garbage never kills the server
    import random
    rnd = random.Random(7)
    for i in range(200):
        data = bytes(rnd.randrange(256) for _ in range(rnd.randrange(1, 300)))
        try:
            s = connect(p, 5)
            s.sendall(data)
            s.shutdown(socket.SHUT_WR)
            s.settimeout(5)
            while s.recv(65536):
                pass
            s.close()
        except OSError:
            pass
    check(srv.alive() and request(p, "GET", "/health")[0] == 200, "server alive after malformed and random input")


def test_timeouts():
    srv = Server("--header-timeout-ms", "400", "--body-timeout-ms", "400", "--idle-timeout-ms", "600")
    p = srv.port
    # slowloris: 50 connections dribbling headers
    slow = []
    for i in range(50):
        s = connect(p)
        s.sendall(b"GET / HTTP/1.1\r\nHo")
        slow.append(s)
    t0 = time.time()
    r = request(p, "GET", "/health")
    check(r[0] == 200 and time.time() - t0 < 0.5, "other clients served while 50 slowloris connections are open")
    time.sleep(0.2)
    for s in slow:
        try:
            s.sendall(b"s")
        except OSError:
            pass
    got408 = 0
    for s in slow:
        s.settimeout(3)
        try:
            r = read_response(s)
            if r and r[0] == 408:
                got408 += 1
        except OSError:
            pass
        s.close()
    check(got408 == 50, "slowloris connections get 408 at the header timeout (%d/50)" % got408)
    # a body that stops arriving
    s = connect(p)
    s.sendall(b"PUT /kv/x HTTP/1.1\r\nHost: t\r\nContent-Length: 100\r\n\r\nabc")
    s.settimeout(3)
    r = read_response(s)
    check(r is not None and r[0] == 408, "stalled body gets 408")
    s.close()
    # an idle keep-alive connection is closed
    s = connect(p)
    s.sendall(b"GET /health HTTP/1.1\r\nHost: t\r\n\r\n")
    read_response(s)
    s.settimeout(3)
    t0 = time.time()
    try:
        closed = s.recv(1) == b""
    except OSError:
        closed = True
    check(closed and 0.4 < time.time() - t0 < 2.5, "idle keep-alive connection closed after the idle timeout")
    s.close()
    st = stats(p)
    check(st["timeouts"] >= 51, "timeouts counted in stats (%d)" % st["timeouts"])
    status, code = srv.shutdown()
    check(code == 0, "server exits 0 after shutdown")
    # A client that never reads its responses: kvd writes a response in one blocking
    # call (PG has no partial write, see FINDINGS.md), so other clients wait until the
    # write timeout closes the stuck connection. Checks that the wait is bounded by it.
    srv = Server("--write-timeout-ms", "1000")
    p = srv.port
    request(p, "PUT", "/kv/mb", os.urandom(1 << 20))
    s = connect(p)
    s.setsockopt(socket.SOL_SOCKET, socket.SO_RCVBUF, 4096)
    s.sendall(b"GET /kv/mb HTTP/1.1\r\nHost: t\r\n\r\n" * 64)
    time.sleep(0.2)
    t0 = time.time()
    r = request(p, "GET", "/health")
    dt = time.time() - t0
    check(r[0] == 200 and dt < 2.5, "server answers within the write timeout while a client refuses to read (%.0f ms)" % (dt * 1000))
    print("  /health while a client does not read (write timeout 1 s): %.0f ms" % (dt * 1000))
    st = stats(p)
    check(st["write_failures"] >= 1, "write timeout recorded (%d)" % st["write_failures"])
    s.close()
    status, code = srv.shutdown()
    check(code == 0, "server exits 0 after shutdown")


def test_reset_mid_request(srv):
    p = srv.port
    for i in range(50):
        s = connect(p)
        s.sendall(b"PUT /kv/r HTTP/1.1\r\nHost: t\r\nContent-Length: 100000\r\n\r\n" + b"x" * 1000)
        s.setsockopt(socket.SOL_SOCKET, socket.SO_LINGER, struct.pack("ii", 1, 0))
        s.close()  # RST
    s = connect(p)
    s.sendall(b"GET /kv/basics HTTP/1.1\r\nHost: t\r\n\r\n")
    s.setsockopt(socket.SOL_SOCKET, socket.SO_LINGER, struct.pack("ii", 1, 0))
    s.close()
    time.sleep(0.2)
    check(srv.alive() and request(p, "GET", "/health")[0] == 200, "server survives clients that reset mid-request")
    check(request(p, "GET", "/kv/r")[0] == 404, "an aborted upload stores nothing")


def test_fd_leaks_and_memory(srv):
    p = srv.port
    base = srv.fds()
    n = max(STRESS * 5, 1000)
    t0 = time.time()
    for i in range(n):
        s = connect(p)
        if i % 3 == 0:
            s.sendall(b"GET /kv/basics HTTP/1.1\r\nHost: t\r\nConnection: close\r\n\r\n")
            while s.recv(65536):
                pass
        elif i % 3 == 1:
            s.sendall(b"GET /health HTTP/1.1\r\nHost: t\r\n\r\n")
            read_response(s)
        s.close()
    dt = time.time() - t0
    time.sleep(0.3)
    request(p, "GET", "/health")
    time.sleep(0.1)
    after = srv.fds()
    print("  %d connections in %.1f s; fds before %d, after %d" % (n, dt, base, after))
    check(after <= base, "no fd leak after %d connections (%d -> %d)" % (n, base, after))
    st = stats(p)
    check(st["connections_open"] <= 2, "stats show no lingering connections (%d)" % st["connections_open"])


def test_kvload(srv):
    p = srv.port
    n = str(STRESS * 10)
    r = subprocess.run([KVLOAD, "-p", str(p), "-c", "8", "-n", n, "--check", "--binary", "--size-min", "0", "--size-max", "4096", "--json"],
                       capture_output=True, text=True, timeout=600)
    j = json.loads(r.stdout.strip().splitlines()[-1]) if r.stdout.strip() else {}
    check(r.returncode == 0 and j.get("mismatches") == 0 and j.get("ops") == int(n), "kvload --check: %s %s" % (r.stdout.strip(), r.stderr[-300:]))
    r = subprocess.run([KVLOAD, "-p", str(p), "-c", "4", "-n", "2000", "--mix", "1:1:1", "--check", "--size", "70000", "--json"],
                       capture_output=True, text=True, timeout=600)
    check(r.returncode == 0, "kvload --check with 70 KB values: %s" % r.stdout.strip())


def test_kvload_failures():
    # nothing listens on the port
    s = socket.socket()
    s.bind(("127.0.0.1", 0))
    port = s.getsockname()[1]
    s.close()
    t0 = time.time()
    r = subprocess.run([KVLOAD, "-p", str(port), "-n", "10", "--retries", "2"], capture_output=True, text=True, timeout=60)
    check(r.returncode == 2 and "cannot connect" in r.stderr and time.time() - t0 < 10, "kvload exits 2 when the server is down: %r" % r.stderr[-200:])
    # the server is killed during a run
    srv = Server()
    proc = subprocess.Popen([KVLOAD, "-p", str(srv.port), "-c", "4", "--duration-ms", "4000", "--retries", "3", "--timeout-ms", "1000", "--json"],
                            stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
    time.sleep(1.0)
    srv.kill()
    out, err = proc.communicate(timeout=60)
    check(proc.returncode == 1 and "cannot connect" in err, "kvload reports failure when the server dies: rc=%s %r" % (proc.returncode, err[-300:]))
    # a server that resets every connection
    lst = socket.socket()
    lst.bind(("127.0.0.1", 0))
    lst.listen(16)
    port = lst.getsockname()[1]
    proc = subprocess.Popen([KVLOAD, "-p", str(port), "-c", "2", "-n", "20", "--retries", "1", "--timeout-ms", "500"],
                            stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
    lst.settimeout(0.5)
    deadline = time.time() + 15
    while proc.poll() is None and time.time() < deadline:
        try:
            c, _ = lst.accept()
            c.setsockopt(socket.SOL_SOCKET, socket.SO_LINGER, struct.pack("ii", 1, 0))
            c.recv(100)
            c.close()
        except socket.timeout:
            pass
    out, err = proc.communicate(timeout=30)
    lst.close()
    check(proc.returncode == 1 and "errors 20" in out, "kvload counts reset connections as errors: rc=%s %r" % (proc.returncode, out[-300:]))


def test_recovery():
    srv = Server()
    p = srv.port
    for i in range(200):
        request(p, "PUT", "/kv/rec%03d" % i, b"value-%d" % i + bytes([0x80, i % 256]))
    request(p, "DELETE", "/kv/rec000")
    request(p, "POST", "/batch", json.dumps([{"op": "put", "key": "bat", "value": "b"}, {"op": "delete", "key": "rec001"}]).encode())
    srv.kill()  # kill -9: no shutdown
    logs = sorted(f for f in os.listdir(srv.dir) if f.startswith("kv-"))
    path = os.path.join(srv.dir, logs[-1])
    size = os.path.getsize(path)
    # restart as is
    srv2 = Server(data=srv.dir)
    p = srv2.port
    check(request(p, "GET", "/kv/rec199")[2] == b"value-199\x80\xc7", "values survive kill -9")
    check(request(p, "GET", "/kv/rec000")[0] == 404 and request(p, "GET", "/kv/rec001")[0] == 404, "deletes survive kill -9")
    check(request(p, "GET", "/kv/bat")[2] == b"b", "batch survives kill -9")
    request(p, "PUT", "/kv/last", b"the last record")
    srv2.kill()
    logs = sorted(f for f in os.listdir(srv.dir) if f.startswith("kv-"))
    path = os.path.join(srv.dir, logs[-1])
    size = os.path.getsize(path)
    # cut the last record in the middle, as a crash during the write would
    with open(path, "r+b") as f:
        f.truncate(size - 7)
    srv3 = Server(data=srv.dir)
    p = srv3.port
    check(srv3.alive(), "server starts on a log with a torn last record")
    check(request(p, "GET", "/kv/last")[0] == 404 and request(p, "GET", "/kv/rec199")[0] == 200, "torn record dropped, earlier ones kept")
    s = stats(p)
    check(s["recovery_dropped_bytes"] > 0 and s["recovery_problem"] != "", "stats report the recovery: %s" % s["recovery_problem"])
    check("recovery" in srv3.stderr(), "recovery is logged")
    srv3.kill()
    # damage a record in the middle
    logs = sorted(f for f in os.listdir(srv.dir) if f.startswith("kv-"))
    path = os.path.join(srv.dir, logs[-1])
    data = bytearray(open(path, "rb").read())
    i = data.find(b"\nrec050")
    check(i > 0, "record of rec050 found in the log")
    data[i + 1] = ord("R")
    open(path, "wb").write(bytes(data))
    srv4 = Server(data=srv.dir)
    time.sleep(0.3)
    check(not srv4.alive() and srv4.proc.returncode == 1 and "repair" in srv4.stderr(), "a damaged middle record stops the start: %r" % srv4.stderr()[-200:])
    srv5 = Server("--repair", data=srv.dir)
    check(srv5.alive() and request(srv5.port, "GET", "/kv/rec049")[0] == 200, "--repair keeps the records before the damage")
    check(request(srv5.port, "GET", "/kv/rec050")[0] == 404, "--repair drops the damaged record")
    srv5.shutdown()


def test_compaction():
    srv = Server("--compact-min-bytes", "100000")
    p = srv.port
    for i in range(400):
        request(p, "PUT", "/kv/same%d" % (i % 4), os.urandom(2000))
    time.sleep(1.2)
    request(p, "GET", "/health")
    s = stats(p)
    check(s["compactions"] >= 1 and s["log_bytes"] < 100000, "log compacted (gen %d, %d bytes, %d compactions)" % (s["log_generation"], s["log_bytes"], s["compactions"]))
    vals = {i: request(p, "GET", "/kv/same%d" % i)[2] for i in range(4)}
    logs = [f for f in os.listdir(srv.dir) if f.startswith("kv-")]
    check(len(logs) == 1, "old generations removed: %s" % logs)
    st, code = srv.shutdown()
    srv2 = Server(data=srv.dir)
    check(all(request(srv2.port, "GET", "/kv/same%d" % i)[2] == vals[i] for i in range(4)), "data intact after compaction and restart")
    st, _, _ = request(srv2.port, "POST", "/admin/compact")
    check(st == 200, "compaction on request")
    srv2.shutdown()


def test_shutdown():
    srv = Server()
    p = srv.port
    idle = connect(p)
    idle.sendall(b"GET /health HTTP/1.1\r\nHost: t\r\n\r\n")
    read_response(idle)
    busy = connect(p)
    busy.sendall(b"PUT /kv/inflight HTTP/1.1\r\nHost: t\r\nContent-Length: 10\r\n\r\n12345")
    time.sleep(0.1)
    t0 = time.time()
    st, _, _ = request(p, "POST", "/admin/shutdown")
    check(st == 200, "shutdown accepted")
    busy.sendall(b"67890")
    r = read_response(busy)
    check(r is not None and r[0] == 201 and r[1].get("connection") == "close", "request in flight completes during shutdown")
    code = srv.proc.wait(timeout=15)
    check(code == 0 and time.time() - t0 < 5, "server exits 0 promptly with an idle connection open (%.1f s)" % (time.time() - t0))
    idle.close()
    busy.close()
    srv2 = Server(data=srv.dir)
    check(request(srv2.port, "GET", "/kv/inflight")[2] == b"1234567890", "in-flight write persisted")
    srv2.shutdown()


def test_signals():
    # SIGTERM: like POST /admin/shutdown (FINDINGS.md 10)
    srv = Server()
    p = srv.port
    idle = connect(p)
    idle.sendall(b"GET /health HTTP/1.1\r\nHost: t\r\n\r\n")
    read_response(idle)
    busy = connect(p)
    busy.sendall(b"PUT /kv/sig HTTP/1.1\r\nHost: t\r\nContent-Length: 10\r\n\r\n12345")
    time.sleep(0.1)
    t0 = time.time()
    srv.proc.send_signal(signal.SIGTERM)
    time.sleep(0.2)
    check(srv.alive(), "SIGTERM: the server waits for the request in flight")
    busy.sendall(b"67890")
    r = read_response(busy)
    check(r is not None and r[0] == 201 and r[1].get("connection") == "close", "SIGTERM: request in flight completes")
    code = srv.proc.wait(timeout=15)
    check(code == 0 and time.time() - t0 < 5, "SIGTERM: exits 0 promptly with an idle connection open (%.1f s)" % (time.time() - t0))
    check("stop requested" in srv.stderr(), "SIGTERM: logged")
    idle.close()
    busy.close()
    # SIGINT on an idle server; the log is closed cleanly, so a restart recovers nothing
    srv2 = Server(data=srv.dir)
    check(request(srv2.port, "GET", "/kv/sig")[2] == b"1234567890", "SIGTERM: in-flight write persisted")
    srv2.proc.send_signal(signal.SIGINT)
    check(srv2.proc.wait(timeout=10) == 0, "SIGINT: exits 0")
    srv3 = Server(data=srv.dir)
    check("recovery" not in srv3.stderr(), "after SIGINT: nothing to recover")
    # a second signal ends a server that is still waiting for a request in flight
    busy = connect(srv3.port)
    busy.sendall(b"PUT /kv/sig2 HTTP/1.1\r\nHost: t\r\nContent-Length: 10\r\n\r\n12345")
    time.sleep(0.1)
    srv3.proc.send_signal(signal.SIGTERM)
    time.sleep(0.2)
    check(srv3.alive(), "first SIGTERM: still finishing")
    srv3.proc.send_signal(signal.SIGTERM)
    check(srv3.proc.wait(timeout=10) == -signal.SIGTERM, "second SIGTERM: terminated by the signal")
    busy.close()


def test_rss_long_run(srv):
    p = srv.port
    samples = []
    proc = subprocess.Popen([KVLOAD, "-p", str(p), "-c", "8", "--duration-ms", str(max(3000, STRESS * 3)), "--keys", "500", "--size-max", "8192", "--json"],
                            stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
    while proc.poll() is None:
        samples.append(srv.rss_kb())
        time.sleep(0.25)
    out, _ = proc.communicate()
    n = len(samples)
    first, last = samples[n // 4] if n else 0, max(samples[-3:]) if n else 0
    print("  RSS samples (KB): first quarter %d, end %d, max %d; %s" % (first, last, max(samples or [0]), out.strip()[:120]))
    check(n > 4 and last < first * 1.5 + 20000, "RSS stays bounded under a long run (%d -> %d KB)" % (first, last))


def main():
    srv = Server()
    check(srv.port is not None, "server starts and writes its port")
    try:
        for t in (test_basics, test_big_values, test_pipelining_and_splits, test_malformed, test_reset_mid_request,
                  test_fd_leaks_and_memory, test_kvload, test_rss_long_run):
            print(t.__name__, flush=True)
            t(srv)
        print("peak RSS of the main server: %d KB" % srv.hwm_kb())
        st, code = srv.shutdown()
        check(st == 200 and code == 0, "graceful shutdown of the main server")
        for t in (test_timeouts, test_kvload_failures, test_recovery, test_compaction, test_shutdown, test_signals):
            print(t.__name__, flush=True)
            t()
    finally:
        for s in Server.all:
            s.kill()
    print("%d checks, %d failed" % (checks, len(failures)))
    sys.exit(1 if failures else 0)


if __name__ == "__main__":
    main()
