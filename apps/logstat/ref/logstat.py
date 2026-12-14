#!/usr/bin/env python3
"""Reference implementation: defines the output that the PG and Rust versions must match."""
import math, sys

def norm(path):
    path = path.split("?", 1)[0]
    return "/".join(":id" if s.isdigit() else s for s in path.split("/"))

def parse(line):
    """(ip, hour, path, status, bytes, latency) or None."""
    sp = line.split(" ")
    if len(sp) != 11 or not sp[3].startswith("[") or not sp[5].startswith('"') or not sp[7].endswith('"'):
        return None
    ts = sp[3][1:]
    if len(ts) != 20 or not ts[12:14].isdigit():
        return None
    hour = int(ts[12:14])
    if not sp[8].isdigit() or len(sp[8]) != 3:
        return None
    if sp[9] != "-" and not sp[9].isdigit():
        return None
    try:
        lat = float(sp[10])
    except ValueError:
        return None
    if not (lat >= 0 and math.isfinite(lat)) or hour > 23:
        return None
    return sp[0], hour, norm(sp[6]), int(sp[8]), 0 if sp[9] == "-" else int(sp[9]), lat

def top(d, k):
    return sorted(d.items(), key=lambda kv: (-kv[1], kv[0]))[:k]

def main():
    lines = open(sys.argv[1]).read().split("\n")
    if lines and lines[-1] == "":
        lines.pop()
    bad = total_bytes = 0
    status, paths, ips, hours, lats = {}, {}, {}, [0] * 24, []
    for line in lines:
        rec = parse(line)
        if rec is None:
            bad += 1
            continue
        ip, hour, path, st, size, lat = rec
        status[st] = status.get(st, 0) + 1
        paths[path] = paths.get(path, 0) + 1
        ips[ip] = ips.get(ip, 0) + 1
        hours[hour] += 1
        total_bytes += size
        lats.append(lat)
    lats.sort()
    def pct(p):
        return lats[max(0, math.ceil(p * len(lats)) - 1)] if lats else 0.0
    out = [f"lines {len(lines)}", f"malformed {bad}", f"bytes {total_bytes}"]
    out += [f"status {k} {v}" for k, v in sorted(status.items())]
    out.append("top paths")
    out += [f"  {v} {k}" for k, v in top(paths, 10)]
    out.append("top ips")
    out += [f"  {v} {k}" for k, v in top(ips, 5)]
    out.append("hours")
    out += [f"  {h:02d} {c}" for h, c in enumerate(hours)]
    out.append(f"latency p50 {pct(0.5):.4f} p95 {pct(0.95):.4f} p99 {pct(0.99):.4f}")
    print("\n".join(out))

main()
