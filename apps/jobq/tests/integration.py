#!/usr/bin/env python3
"""End-to-end tests of jobq: a real server over localhost, driven by the jobq client and
by raw HTTP. Usage: integration.py JOBQ WORKDIR [STRESS]

Covers authentication and ownership, every route's errors, running jobs (output, exit
codes, standard input, binary output, timeouts, retries with backoff, output limits,
missing commands), priorities, cancelling, workers running at once, a graceful stop
(SIGTERM finishes the running job), crash recovery (SIGKILL in the middle of a job),
a slow client, many concurrent clients (every job runs exactly once), descriptor leaks,
memory growth and the integrity of the database at the end.
"""

import hashlib
import http.client
import json
import os
import signal
import socket
import sqlite3
import subprocess
import sys
import threading
import time

JOBQ = os.path.abspath(sys.argv[1])
WORK = os.path.abspath(sys.argv[2])
STRESS = int(sys.argv[3]) if len(sys.argv) > 3 else 400
SECRET = "integration-secret-0123456789"

failures = 0


def check(cond, what):
    global failures
    if cond:
        print("  ok   " + what)
    else:
        failures += 1
        print("  FAIL " + what)


class Server:
    def __init__(self, name, workers=3, extra=""):
        self.dir = os.path.join(WORK, name)
        os.makedirs(self.dir, exist_ok=True)
        self.cfg = os.path.join(self.dir, "jobq.toml")
        self.db = os.path.join(self.dir, "jobq.db")
        with open(self.cfg, "w") as f:
            f.write(
                f"""[server]
port = 0
port_file = "{self.dir}/port"
request_timeout_ms = 1000
[store]
db = "{self.db}"
[workers]
count = {workers}
poll_ms = 10
[jobs]
retry_delay_ms = 50
max_output_bytes = 4096
max_input_bytes = 65536
default_timeout_ms = 20000
{extra}
[auth]
secret = "{SECRET}"
admins = ["root"]
"""
            )
        self.proc = None
        self.log = None

    def start(self):
        pf = os.path.join(self.dir, "port")
        if os.path.exists(pf):
            os.remove(pf)
        self.log = open(os.path.join(self.dir, "server.log"), "ab")
        self.proc = subprocess.Popen([JOBQ, "--config", self.cfg, "serve"], stdout=self.log, stderr=self.log)
        with open(os.path.join(WORK, "pids"), "a") as f:
            f.write(f"{self.proc.pid}\n")
        for _ in range(500):
            if os.path.exists(pf):
                txt = open(pf).read().strip()
                if txt:
                    self.port = int(txt)
                    return self
            if self.proc.poll() is not None:
                raise RuntimeError("server exited: " + self.logtext())
            time.sleep(0.01)
        raise RuntimeError("server did not start")

    def stop(self, sig=signal.SIGTERM, timeout=30):
        self.proc.send_signal(sig)
        code = self.proc.wait(timeout=timeout)
        self.log.close()
        return code

    def logtext(self):
        p = os.path.join(self.dir, "server.log")
        return open(p, "rb").read().decode("utf-8", "replace") if os.path.exists(p) else ""

    def url(self):
        return f"http://127.0.0.1:{self.port}"

    def token(self, name):
        r = subprocess.run([JOBQ, "--config", self.cfg, "token", name], capture_output=True, text=True)
        assert r.returncode == 0, r.stderr
        return r.stdout.strip()

    def http(self, method, path, user=None, body=None, headers=None):
        c = http.client.HTTPConnection("127.0.0.1", self.port, timeout=30)
        h = dict(headers or {})
        if user is not None:
            h["Authorization"] = "Bearer " + self.token(user)
        data = None
        if body is not None:
            data = body if isinstance(body, (bytes, str)) else json.dumps(body)
            h["Content-Type"] = "application/json"
        c.request(method, path, body=data, headers=h)
        r = c.getresponse()
        raw = r.read()
        c.close()
        try:
            j = json.loads(raw)
        except ValueError:
            j = None
        return r.status, j, raw

    def cli(self, user, *args, stdin=None):
        env = dict(os.environ, JOBQ_URL=self.url(), JOBQ_TOKEN=self.token(user))
        return subprocess.run([JOBQ, *args], capture_output=True, env=env, input=stdin, timeout=120)

    def submit(self, user, body):
        st, j, raw = self.http("POST", "/jobs", user, body)
        assert st == 201, (st, raw)
        return j["id"]

    def job(self, user, jid):
        st, j, _ = self.http("GET", f"/jobs/{jid}", user)
        assert st == 200, st
        return j

    def wait(self, user, jid, states=("done", "failed", "cancelled"), timeout=60):
        t0 = time.time()
        while time.time() - t0 < timeout:
            j = self.job(user, jid)
            if j["state"] in states:
                return j
            time.sleep(0.02)
        raise RuntimeError(f"job {jid} still {j['state']}")

    def output(self, user, jid):
        st, j, raw = self.http("GET", f"/jobs/{jid}/output", user)
        assert st == 200, (st, raw)
        return j


def fd_count(pid):
    return len(os.listdir(f"/proc/{pid}/fd"))


def rss_kb(pid):
    for line in open(f"/proc/{pid}/status"):
        if line.startswith("VmRSS:"):
            return int(line.split()[1])
    return 0


def section(name):
    print("== " + name)


# ------------------------------------------------------------------------------------
section("configuration and command-line errors")
bad = os.path.join(WORK, "bad.toml")
open(bad, "w").write('[auth]\nsecret = "short"\n')
r = subprocess.run([JOBQ, "--config", bad, "serve"], capture_output=True, text=True)
check(r.returncode == 1 and "auth.secret" in r.stderr, "a short secret is refused (exit 1)")
open(bad, "w").write(f'[auth]\nsecret = "{SECRET}"\n[server]\nprot = 1\n')
r = subprocess.run([JOBQ, "--config", bad, "serve"], capture_output=True, text=True)
check(r.returncode == 1 and "unknown setting `server.prot`" in r.stderr, "a misspelt setting is refused")
r = subprocess.run([JOBQ, "--config", os.path.join(WORK, "missing.toml"), "serve"], capture_output=True, text=True)
check(r.returncode == 1 and "cannot read" in r.stderr, "a missing configuration file is reported")
r = subprocess.run([JOBQ, "frobnicate"], capture_output=True, text=True)
check(r.returncode == 2, "an unknown command exits 2")
r = subprocess.run([JOBQ], capture_output=True, text=True)
check(r.returncode == 2 and "submit" in r.stderr, "no command prints the usage and exits 2")
r = subprocess.run([JOBQ, "list"], capture_output=True, text=True, env={k: v for k, v in os.environ.items() if k != "JOBQ_TOKEN"})
check(r.returncode == 2 and "no token" in r.stderr, "the client without a token exits 2")
r = subprocess.run([JOBQ, "--config", bad, "token", "bad name"], capture_output=True, text=True)
check(r.returncode != 0, "a token for an invalid name is refused")

# ------------------------------------------------------------------------------------
section("authentication, ownership and validation")
s = Server("main", workers=3).start()
st, _, raw = s.http("GET", "/health")
check(st == 200 and raw == b"ok", "/health needs no token")
st, _, _ = s.http("GET", "/jobs")
check(st == 401, "no token: 401")
st, _, _ = s.http("GET", "/jobs", headers={"Authorization": "Bearer ann.0000"})
check(st == 401, "a forged token: 401")
other = "ann." + "0" * 64
st, _, _ = s.http("GET", "/jobs", headers={"Authorization": "Bearer " + other})
check(st == 401, "a token with a wrong MAC: 401")
st, _, _ = s.http("GET", "/jobs", headers={"Authorization": "Basic abc"})
check(st == 401, "a non-bearer scheme: 401")
jid = s.submit("ann", {"cmd": "echo", "args": ["mine"]})
check(s.http("GET", f"/jobs/{jid}", "bob")[0] == 404, "bob cannot see ann's job")
check(s.http("GET", f"/jobs/{jid}/output", "bob")[0] == 404, "bob cannot read ann's output")
check(s.http("POST", f"/jobs/{jid}/cancel", "bob")[0] == 404, "bob cannot cancel ann's job")
check(s.http("GET", f"/jobs/{jid}", "root")[0] == 200, "an admin sees every job")
st, j, _ = s.http("GET", "/jobs", "bob")
check(st == 200 and j["jobs"] == [], "bob's list is empty")
check(s.http("GET", "/stats", "ann")[0] == 403, "/stats is for admins")
for body, what in [
    ({}, "no cmd"),
    ({"cmd": ""}, "an empty cmd"),
    ({"cmd": "x", "args": [1]}, "a non-string argument"),
    ({"cmd": "x", "timeout_ms": 0}, "a zero timeout"),
    ({"cmd": "x", "timeout_ms": 10**9}, "a timeout over the maximum"),
    ({"cmd": "x", "max_attempts": 0}, "zero attempts"),
    ({"cmd": "x", "priority": 5000}, "a priority out of range"),
    ({"cmd": "x", "input": "y" * 70000}, "input over max_input_bytes"),
    ({"cmd": "x", "bogus": 1}, "an unknown field"),
    ({"cmd": "a\u0000b"}, "a NUL in cmd"),
    ([1, 2], "a JSON array"),
    ("{not json", "malformed JSON"),
]:
    st, j, _ = s.http("POST", "/jobs", "ann", body)
    check(st == 400 and j and "error" in j, "rejected with 400: " + what)
check(s.http("GET", "/jobs/xyz", "ann")[0] == 400, "a non-numeric id: 400")
check(s.http("GET", "/jobs?state=nope", "ann")[0] == 400, "an unknown state filter: 400")
check(s.http("GET", "/jobs?limit=-1", "ann")[0] == 400, "a bad limit: 400")
check(s.http("DELETE", "/jobs", "ann")[0] == 405, "a wrong method: 405")
check(s.http("GET", "/nowhere", "ann")[0] == 404, "an unknown path: 404")
st, _, _ = s.http("POST", "/jobs", "ann", body=b"\xff\xfe")
check(st == 415, "a body that is not UTF-8: 415")

# ------------------------------------------------------------------------------------
section("running jobs")
j = s.wait("ann", jid)
check(j["state"] == "done" and j["exit_code"] == 0 and j["attempts"] == 1, "echo runs once and is done")
o = s.output("ann", jid)
check(o["stdout"] == "mine\n" and o["encoding"] == "utf-8", "its output is stored")
check(o["sha256"] == hashlib.sha256(b"mine\n").hexdigest(), "with the SHA-256 of the output")

jid = s.submit("ann", {"cmd": "sh", "args": ["-c", "tr a-z A-Z; echo warn >&2; exit 7"], "input": "hello stdin", "max_attempts": 1})
j = s.wait("ann", jid)
o = s.output("ann", jid)
check(j["state"] == "failed" and j["exit_code"] == 7 and j["error"] == "exit status 7", "a non-zero exit fails the job")
check(o["stdout"] == "HELLO STDIN" and o["stderr"] == "warn\n", "standard input reaches the command; stderr is kept")

jid = s.submit("ann", {"cmd": "printf", "args": ["\\377\\000\\001"]})
s.wait("ann", jid)
o = s.output("ann", jid)
check(o["encoding"] == "base64", "binary output comes back as base64")
r = s.cli("ann", "output", str(jid), "--out", os.path.join(WORK, "bin.out"))
data = open(os.path.join(WORK, "bin.out"), "rb").read() if r.returncode == 0 else b""
check(r.returncode == 0 and data == b"\xff\x00\x01", "the client writes the exact bytes to a file, verified against its SHA-256")
r = s.cli("ann", "output", str(jid))
check(r.returncode == 1 and b"not UTF-8" in r.stderr, "and refuses to print them as text")

pidfile = os.path.join(s.dir, "grandchild")
jid = s.submit("ann", {"cmd": "sh", "args": ["-c", f"sleep 30 & echo $! > {pidfile}; wait"], "timeout_ms": 300, "max_attempts": 1})
t0 = time.time()
j = s.wait("ann", jid)
check(j["state"] == "failed" and j["exit_code"] is None and "timed out" in j["error"] and time.time() - t0 < 5, "a command past its timeout is killed")
time.sleep(0.1)
gpid = int(open(pidfile).read())
alive = os.path.exists(f"/proc/{gpid}") and "State:\tZ" not in open(f"/proc/{gpid}/status").read()
check(not alive, "with every process it started")

jid = s.submit("ann", {"cmd": "no-such-command-jobq-test", "max_attempts": 1})
j = s.wait("ann", jid)
check(j["state"] == "failed" and "cannot run no-such-command-jobq-test: No such file" in j["error"], "a missing command is reported")

flag = os.path.join(s.dir, "flaky")
jid = s.submit("ann", {"cmd": "sh", "args": ["-c", f'if [ -e {flag} ]; then echo second; else touch {flag}; exit 1; fi'], "max_attempts": 3})
j = s.wait("ann", jid)
check(j["state"] == "done" and j["attempts"] == 2 and s.output("ann", jid)["stdout"] == "second\n", "a failed attempt is retried")

jid = s.submit("ann", {"cmd": "sh", "args": ["-c", "date +%s%N >> " + os.path.join(s.dir, "times") + "; exit 1"], "max_attempts": 3})
j = s.wait("ann", jid)
times = [int(x) for x in open(os.path.join(s.dir, "times")).read().split()]
gaps = [(b - a) / 1e6 for a, b in zip(times, times[1:])]
check(j["state"] == "failed" and j["attempts"] == 3 and len(times) == 3, "a job is tried max_attempts times, then failed")
check(len(gaps) == 2 and gaps[0] >= 45 and gaps[1] >= 95, f"retries back off: 50 ms, then 100 ms (gaps {[round(g) for g in gaps]} ms)")

jid = s.submit("ann", {"cmd": "sh", "args": ["-c", "yes x | head -c 10000; yes e | head -c 5000 >&2"]})
j = s.wait("ann", jid)
o = s.output("ann", jid)
check(len(o["stdout"]) == 4096 and len(o["stderr"]) == 4096 and "cut to 4096" in j["error"], "output is cut to max_output_bytes per stream")
check(j["state"] == "done" and j["output_bytes"] == 8192, "a cut output still counts as done")

r = s.cli("ann", "submit", "--input-file", "/etc/hostname", "--", "wc", "-c")
check(r.returncode == 0 and r.stdout.strip().isdigit(), "the client submits, with --input-file and `--`")
jid = int(r.stdout)
r = s.cli("ann", "wait", str(jid))
check(r.returncode == 0 and r.stdout.strip() == b"done", "jobq wait exits 0 for a done job")
r = s.cli("ann", "output", str(jid))
check(r.returncode == 0 and int(r.stdout) == os.path.getsize("/etc/hostname"), "jobq output prints the output")
fid = s.submit("ann", {"cmd": "false", "max_attempts": 1})
r = s.cli("ann", "wait", str(fid))
check(r.returncode == 3 and r.stdout.strip() == b"failed", "jobq wait exits 3 for a failed job")
r = s.cli("ann", "list", "--state", "failed")
check(r.returncode == 0 and b"false" in r.stdout and b"wc -c" not in r.stdout, "jobq list filters by state")
r = s.cli("root", "stats")
check(r.returncode == 0 and b"failed" in r.stdout, "jobq stats for an admin")
r = s.cli("ann", "show", "999999")
check(r.returncode == 1 and b"no job 999999" in r.stderr, "jobq show of a missing job exits 1")

# ------------------------------------------------------------------------------------
section("workers run at once; cancel; priorities")
t0 = time.time()
ids = [s.submit("ann", {"cmd": "sleep", "args": ["1"]}) for _ in range(3)]
for i in ids:
    s.wait("ann", i)
took = time.time() - t0
check(took < 1.9, f"three 1 s jobs on three workers take {took:.2f} s")

one = Server("single", workers=1).start()
blocker = one.submit("ann", {"cmd": "sleep", "args": ["1"]})
one.wait("ann", blocker, states=("running",))
low = one.submit("ann", {"cmd": "true", "priority": -5})
mid = one.submit("ann", {"cmd": "true"})
high = one.submit("ann", {"cmd": "true", "priority": 9})
gone = one.submit("ann", {"cmd": "true"})
st, j, _ = one.http("POST", f"/jobs/{gone}/cancel", "ann")
check(st == 200 and j["state"] == "cancelled", "a queued job is cancelled")
starts = {k: one.wait("ann", k)["started_ms"] for k in (low, mid, high)}
check(starts[high] <= starts[mid] <= starts[low], "higher priority runs first, then by age")
check(one.job("ann", gone)["state"] == "cancelled" and one.job("ann", gone)["attempts"] == 0, "the cancelled job never ran")
check(one.http("GET", f"/jobs/{gone}/output", "ann")[0] == 404, "a job that never ran has no output")
check(one.http("POST", f"/jobs/{low}/cancel", "ann")[0] == 409, "a job that ended cannot be cancelled (409)")

pidfile = os.path.join(one.dir, "victim.pid")
marker = os.path.join(one.dir, "victim.done")
long = one.submit("ann", {"cmd": "sh", "args": ["-c", f"echo $$ > {pidfile}; sleep 30; touch {marker}"], "max_attempts": 3})
one.wait("ann", long, states=("running",))
deadline = time.time() + 5
while not (os.path.exists(pidfile) and os.path.getsize(pidfile) > 0) and time.time() < deadline:
    time.sleep(0.01)
victim_pid = int(open(pidfile).read())
t0 = time.time()
st, j, _ = one.http("POST", f"/jobs/{long}/cancel", "ann")
check(st == 202 and j["state"] == "running", "cancelling a running job is accepted (202)")
j = one.wait("ann", long)
took = time.time() - t0
check(j["state"] == "cancelled" and j["error"] == "cancelled while running" and took < 2, f"a running job is killed and marked cancelled ({took:.2f} s)")
check(j["attempts"] == 1, "a cancelled job is not retried")
try:
    os.kill(victim_pid, 0)
    alive = True
except ProcessLookupError:
    alive = False
check(not alive and not os.path.exists(marker), "its process is gone")
check(one.http("POST", f"/jobs/{long}/cancel", "ann")[0] == 200, "cancelling it again is idempotent")

# ------------------------------------------------------------------------------------
section("slow clients (4 HTTP threads)")


def stall():
    k = socket.create_connection(("127.0.0.1", one.port))
    k.settimeout(10)
    k.sendall(b"GET /health HTTP/1.1\r\n")  # and nothing more
    return k


stalled = [stall()]
time.sleep(0.1)
t0 = time.time()
st, _, _ = one.http("GET", "/health")
took = time.time() - t0
check(st == 200 and took < 0.5, f"a client that stalls does not hold others up ({took:.2f} s)")
stalled += [stall() for _ in range(3)]
time.sleep(0.1)
t0 = time.time()
st, _, _ = one.http("GET", "/health")
took = time.time() - t0
check(st == 200 and 0.4 < took < 3, f"with every HTTP thread held, a request waits only for the request timeout ({took:.2f} s)")
check(all(k.recv(100) == b"" for k in stalled), "and the stalled connections are closed")
for k in stalled:
    k.close()

# ------------------------------------------------------------------------------------
section("graceful stop and crash recovery")
running = one.submit("ann", {"cmd": "sh", "args": ["-c", "sleep 1; echo finished"]})
one.wait("ann", running, states=("running",))
queued = one.submit("ann", {"cmd": "echo", "args": ["later"]})
code = one.stop(signal.SIGTERM)
check(code == 0, "SIGTERM: the server exits 0")
db = sqlite3.connect(one.db)
row = db.execute("SELECT state FROM jobs WHERE id = ?", (running,)).fetchone()
check(row[0] == "done", "the job running at SIGTERM was finished first")
check(db.execute("SELECT state FROM jobs WHERE id = ?", (queued,)).fetchone()[0] == "queued", "a queued job stays queued")
db.close()
check("msg=stopped" in one.logtext(), "the threads report what they did")

one.start()
check(one.wait("ann", queued)["state"] == "done", "after a restart the queued job runs")
victim = one.submit("ann", {"cmd": "sh", "args": ["-c", "sleep 2; echo survived"], "max_attempts": 2})
one.wait("ann", victim, states=("running",))
one.stop(signal.SIGKILL)
db = sqlite3.connect(one.db)
check(db.execute("SELECT state FROM jobs WHERE id = ?", (victim,)).fetchone()[0] == "running", "SIGKILL leaves the job marked running")
db.close()
one.start()
j = one.wait("ann", victim)
check(j["state"] == "done" and j["attempts"] == 2 and one.output("ann", victim)["stdout"] == "survived\n", "a restart requeues it and it runs again (attempt 2)")
check("requeued=1" in one.logtext(), "the restart logs the requeued job")
one.stop()

# ------------------------------------------------------------------------------------
section(f"stress: {STRESS} jobs from 8 concurrent clients")
marks = os.path.join(s.dir, "marks")
pid = s.proc.pid
fds0 = fd_count(pid)
rss0 = rss_kb(pid)
errors = []
submitted = []
lock = threading.Lock()


def client(k):
    try:
        for n in range(STRESS // 8):
            tag = f"{k}-{n}"
            jid = s.submit(f"user{k}", {"cmd": "sh", "args": ["-c", f"echo {tag} >> {marks}; echo {tag}"], "input": "x" * (n % 50)})
            with lock:
                submitted.append((k, jid, tag))
            if n % 10 == 0:
                st, j, _ = s.http("GET", "/jobs?limit=5", f"user{k}")
                if st != 200 or any(x["owner"] != f"user{k}" for x in j["jobs"]):
                    errors.append(f"list for user{k}: {st}")
    except Exception as e:  # noqa: BLE001
        errors.append(repr(e))


t0 = time.time()
threads = [threading.Thread(target=client, args=(k,)) for k in range(8)]
for t in threads:
    t.start()
for t in threads:
    t.join()
sub_s = time.time() - t0
for k, jid, tag in submitted:
    j = s.wait(f"user{k}", jid, timeout=300)
    if j["state"] != "done" or s.output(f"user{k}", jid)["stdout"] != tag + "\n":
        errors.append(f"job {jid}: {j['state']}")
total_s = time.time() - t0
check(not errors, f"every job done with its own output ({len(errors)} errors{': ' + errors[0] if errors else ''})")
lines = open(marks).read().split()
check(len(lines) == len(submitted) and len(set(lines)) == len(lines), f"each of the {len(submitted)} jobs ran exactly once")
print(f"       submitted in {sub_s:.2f} s ({len(submitted) / sub_s:.0f}/s); all finished in {total_s:.2f} s ({len(submitted) / total_s:.0f} jobs/s)")
for _ in range(STRESS):
    s.http("GET", "/health")
fds1 = fd_count(pid)
rss1 = rss_kb(pid)
check(fds1 <= fds0 + 2, f"no descriptor leak ({fds0} -> {fds1})")
check(rss1 < rss0 + 64 * 1024, f"memory stays bounded (RSS {rss0} -> {rss1} KiB)")

code = s.stop()
check(code == 0, "the server stops cleanly after the stress run")
db = sqlite3.connect(s.db)
check(db.execute("PRAGMA integrity_check").fetchone()[0] == "ok", "the database passes integrity_check")
check(db.execute("SELECT count(*) FROM jobs WHERE state IN ('queued', 'running')").fetchone()[0] == 0, "no job is left queued or running")
orphans = db.execute("SELECT count(*) FROM outputs WHERE job NOT IN (SELECT id FROM jobs)").fetchone()[0]
check(orphans == 0, "every output belongs to a job")
db.close()

logs = "".join(Server(n).logtext() for n in ("main", "single"))
check("Sanitizer" not in logs and "runtime error:" not in logs, "no sanitizer report in the server logs")

print(f"{failures} failure(s)")
sys.exit(1 if failures else 0)
