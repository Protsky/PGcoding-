# Tools

Testing and measurement tools that live outside the compiler. None of them is
needed to build or use PG; they look for bugs and measure.

| Tool | What it does |
|---|---|
| `difftest/difftest.py` | builds every program in `tests/run` and `examples` in debug and release, with gcc and clang, with moves off, in 4 C units, without contracts, and under AddressSanitizer + UBSan; all outputs must match the expected output |

Run from the repository root after `cargo build --release`.
