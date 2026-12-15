"""measure.py CMD...: runs CMD, then prints its wall time, CPU time (user+sys of all
children) and peak RSS (getrusage ru_maxrss of the largest child) to stderr."""
import resource
import subprocess
import sys
import time

t = time.perf_counter()
p = subprocess.run(sys.argv[1:])
w = time.perf_counter() - t
r = resource.getrusage(resource.RUSAGE_CHILDREN)
print(f"wall={w:.3f}s cpu={r.ru_utime + r.ru_stime:.2f}s maxrss={r.ru_maxrss / 1024:.1f}MiB rc={p.returncode}",
      file=sys.stderr)
sys.exit(p.returncode)
