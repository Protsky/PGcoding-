#!/usr/bin/env python3
"""Generates a deterministic test tree for snap.

    gen_tree.py OUT SIZE_KB [SEED]      write a fresh tree of about SIZE_KB kilobytes
    gen_tree.py --mutate OUT [SEED]     change an existing tree: edit, append to, delete
                                        and add a few files (for diff and dedup tests)

The tree has nested directories, empty directories and files, names with spaces and
non-ASCII characters, random binary files (incompressible), text files (compressible),
exact duplicates of other files, and one large file that gets most of the size.
"""
import os
import random
import sys

WORDS = ("alpha beta gamma delta epsilon zeta theta lambda backup snapshot chunk pack "
         "index manifest restore verify garbage collect deduplicate compress").split()


def text(rng, n):
    out = []
    size = 0
    while size < n:
        line = " ".join(rng.choice(WORDS) for _ in range(rng.randint(3, 14))) + "\n"
        out.append(line)
        size += len(line)
    return "".join(out)[:n].encode()


def binary(rng, n):
    return rng.randbytes(n)


def generate(out, size_kb, seed):
    rng = random.Random(seed)
    budget = size_kb * 1024
    dirs = ["", "docs", "docs/deep", "docs/deep/deeper", "src", "src/lib", "data",
            "with space", "ünïcödé dir", "empty", "empty/nested empty", "a/b/c/d/e"]
    for d in dirs:
        os.makedirs(os.path.join(out, d), exist_ok=True)
    files = {}
    # fixed special cases
    files["empty file"] = b""
    files["docs/zero"] = b""
    files["with space/file with spaces.txt"] = text(rng, 1000)
    files["ünïcödé dir/naïve – “quoted” ☃.txt"] = "snow ☃ and ünïcödé\n".encode() * 20
    files["a/b/c/d/e/deep.bin"] = binary(rng, 3000)
    files["one byte"] = b"x"
    files[".hidden"] = text(rng, 200)
    big = max(budget // 3, 1)
    files["data/large.bin"] = binary(rng, big)
    used = sum(len(v) for v in files.values())
    k = 0
    pool = [d for d in dirs if not d.startswith("empty")]
    originals = []
    while used < budget:
        d = rng.choice(pool)
        n = min(int(rng.expovariate(1 / 40000)) + 1, budget - used + 1)
        if rng.random() < 0.5:
            name, data = f"file{k}.txt", text(rng, n)
        else:
            name, data = f"blob{k}.bin", binary(rng, n)
        path = os.path.join(d, name) if d else name
        files[path] = data
        originals.append(path)
        used += len(data)
        k += 1
        # every tenth file also gets an identical copy elsewhere (dedup across files)
        if k % 10 == 0:
            files[os.path.join("data", f"copy{k}.dup")] = data
            used += len(data)
    for p, data in files.items():
        with open(os.path.join(out, p), "wb") as f:
            f.write(data)


def mutate(out, seed):
    rng = random.Random(seed + 1000)
    all_files = []
    for root, _, names in os.walk(out):
        for n in names:
            all_files.append(os.path.join(root, n))
    all_files.sort()
    regular = [p for p in all_files if os.path.getsize(p) > 100]
    # edit bytes in the middle of the large file (most chunks unchanged)
    large = os.path.join(out, "data/large.bin")
    with open(large, "r+b") as f:
        f.seek(os.path.getsize(large) // 2)
        f.write(b"EDITED IN THE MIDDLE")
    # insert bytes near the start of another file (content-defined chunks resync)
    target = rng.choice(regular)
    with open(target, "rb") as f:
        data = f.read()
    with open(target, "wb") as f:
        f.write(data[:10] + b"inserted!" + data[10:])
    # delete one, add one
    victim = rng.choice([p for p in regular if p != target and p != large])
    os.remove(victim)
    with open(os.path.join(out, "src/new file.txt"), "wb") as f:
        f.write(text(rng, 5000))
    os.makedirs(os.path.join(out, "new dir"), exist_ok=True)


def main():
    if sys.argv[1] == "--mutate":
        mutate(sys.argv[2], int(sys.argv[3]) if len(sys.argv) > 3 else 1)
    else:
        generate(sys.argv[1], int(sys.argv[2]), int(sys.argv[3]) if len(sys.argv) > 3 else 1)


if __name__ == "__main__":
    main()
