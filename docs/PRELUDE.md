# std/prelude.pg

## trait `Eq`

Equality. Derived for every type except functions and `Io`;
implement it to customize `==`.

```pg
trait Eq {
    fn eq(self, other: Self) -> Bool
}
```


## trait `Ord`

Ordering: `cmp` returns a negative number, zero, or a positive number.
Derived for Int, Float, Str, Bool, and arrays and tuples of ordered types;
implement it to make `<`, `sort` and `Map` work with your types.

```pg
trait Ord {
    fn cmp(self, other: Self) -> Int
}
```


## trait `Show`

Text form used by string interpolation. Derived for every type except functions.

```pg
trait Show {
    fn show(self) -> Str
}
```


## trait `Hash`

Hashing, used by `HashMap`. Derived for every type that is `Eq`.

```pg
trait Hash {
    fn hash(self) -> Int
}
```


## enum `Option[T]`

An optional value. PG has no null.

```pg
enum Option[T] {
    None,
    Some(T),
}
```

## impl `Ord` for `Option[T: Ord]`

## impl `Hash` for `Option[T: Hash]`

## trait `Default`

Types with a default value: zero, `false`, `""`, `None`, empty collections.
`@derive(Default)` builds a struct from its fields' defaults.

```pg
trait Default {
    fn default() -> Self
}
```


## impl `Default` for `Int`

## impl `Default` for `Float`

## impl `Default` for `Bool`

## impl `Default` for `Str`

## impl `Default` for `Option[T]`

## enum `Result[T, E]`

The result of an operation that can fail.

```pg
enum Result[T, E] {
    Ok(T),
    Err(E),
}
```

## impl `Option[T]`

### `Option.is_some`

```pg
fn is_some(self) -> Bool
```

### `Option.is_none`

```pg
fn is_none(self) -> Bool
```

### `Option.unwrap`

Returns the value or panics with a message.

```pg
fn unwrap(self) -> T
```

### `Option.expect`

```pg
fn expect(self, msg: Str) -> T
```

### `Option.unwrap_or`

```pg
fn unwrap_or(self, default: T) -> T
```

### `Option.map`

```pg
fn map[U](self, f: fn(T) -> U) -> Option[U]
```

### `Option.and_then`

```pg
fn and_then[U](self, f: fn(T) -> Option[U]) -> Option[U]
```

### `Option.ok_or`

```pg
fn ok_or[E](self, err: E) -> Result[T, E]
```

## impl `Result[T, E]`

### `Result.is_ok`

```pg
fn is_ok(self) -> Bool
```

### `Result.is_err`

```pg
fn is_err(self) -> Bool
```

### `Result.unwrap`

Returns the value, or panics with the error's text.

```pg
fn unwrap(self) -> T
```

### `Result.expect`

Returns the value, or panics with `msg` and the error's text.

```pg
fn expect(self, msg: Str) -> T
```

### `Result.unwrap_or`

```pg
fn unwrap_or(self, default: T) -> T
```

### `Result.unwrap_err`

Returns the error, or panics with the value's text.

```pg
fn unwrap_err(self) -> E
```

### `Result.err`

The error, if there is one.

```pg
fn err(self) -> Option[E]
```

### `Result.map`

```pg
fn map[U](self, f: fn(T) -> U) -> Result[U, E]
```

### `Result.map_err`

```pg
fn map_err[F](self, f: fn(E) -> F) -> Result[T, F]
```

### `Result.and_then`

```pg
fn and_then[U](self, f: fn(T) -> Result[U, E]) -> Result[U, E]
```

### `Result.ok`

```pg
fn ok(self) -> Option[T]
```

## fn `map`

```pg
fn map[T, U](xs: [T], f: fn(T) -> U) -> [U]
```

## fn `filter`

```pg
fn filter[T](xs: [T], keep: fn(T) -> Bool) -> [T]
```

## fn `fold`

```pg
fn fold[T, A](xs: [T], init: A, f: fn(A, T) -> A) -> A
```

## fn `each`

```pg
fn each[T](xs: [T], f: fn(T) -> ())
```

## fn `any`

```pg
fn any[T](xs: [T], pred: fn(T) -> Bool) -> Bool
```

## fn `all`

```pg
fn all[T](xs: [T], pred: fn(T) -> Bool) -> Bool
```

## fn `find`

```pg
fn find[T](xs: [T], pred: fn(T) -> Bool) -> Option[T]
```

## fn `position`

```pg
fn position[T](xs: [T], pred: fn(T) -> Bool) -> Option[Int]
```

## fn `index_of`

```pg
fn index_of[T: Eq](xs: [T], x: T) -> Option[Int]
```

## fn `get`

The element at index `i`, or `None` when `i` is out of bounds (`xs[i]` panics instead).

```pg
fn get[T](xs: [T], i: Int) -> Option[T]
```

## fn `first`

```pg
fn first[T](xs: [T]) -> Option[T]
```

## fn `last`

```pg
fn last[T](xs: [T]) -> Option[T]
```

## fn `is_empty`

```pg
fn is_empty[T](xs: [T]) -> Bool
```

## fn `sorted`

```pg
fn sorted[T: Ord](xs: [T]) -> [T]
```

## fn `reversed`

```pg
fn reversed[T](xs: [T]) -> [T]
```

## fn `swap`

Swap two elements in place.

```pg
fn swap[T](inout xs: [T], i: Int, j: Int)
```

## fn `sort_by_key`

Stable sort by a key, computed once per element.

```pg
fn sort_by_key[T, K: Ord](xs: [T], key: fn(T) -> K) -> [T]
```

## fn `expect_panic`

In a `test` block: runs `f`, which must panic, and returns the panic's message
(`assert(expect_panic(fn() { check(-1) }).contains("negative"))`). Only allowed in
tests (E0327); a test fails if `f` returns normally. On the WASI targets a panic ends the
test run instead.

```pg
fn expect_panic(f: fn() -> ()) -> Str
```

## fn `sort_by`

Stable sort with a comparison: `cmp(a, b)` is negative when `a` goes before `b`,
positive when after, 0 when either order will do (equal elements keep their order).
Descending: `xs.sort_by(fn(a: Str, b: Str) -> Int { b.cmp(a) })`.

```pg
fn sort_by[T](xs: [T], cmp: fn(T, T) -> Int) -> [T]
```

## fn `take`

The first `n` elements (all of them if there are fewer).

```pg
fn take[T](xs: [T], n: Int) -> [T]
```

## fn `skip`

All but the first `n` elements (none if there are fewer).

```pg
fn skip[T](xs: [T], n: Int) -> [T]
```

## fn `words`

The words of `s`: the pieces between runs of ASCII whitespace (space, tab, newline,
carriage return), without empty pieces.

```pg
fn words(s: Str) -> [Str]
```

## fn `char_count`

The number of characters (Unicode code points) in `s`; `s.len()` counts bytes.

```pg
fn char_count(s: Str) -> Int
```

## fn `pad_left`

`s` with spaces added in front until it is `width` characters wide, for aligning
columns: `n.to_str().pad_left(6)`. A string already that wide is returned as it is.

```pg
fn pad_left(s: Str, width: Int) -> Str
```

## fn `pad_right`

`s` with spaces added after it until it is `width` characters wide. A string already
that wide is returned as it is.

```pg
fn pad_right(s: Str, width: Int) -> Str
```

## fn `pad_left_with`

`s` with the one-character string `fill` added in front until it is `width` characters
wide: `n.to_str().pad_left_with(5, "0")`.

```pg
fn pad_left_with(s: Str, width: Int, fill: Str) -> Str
    requires char_count(fill) == 1
```

## fn `pad_right_with`

`s` with the one-character string `fill` added after it until it is `width` characters
wide: `title.pad_right_with(20, ".")`.

```pg
fn pad_right_with(s: Str, width: Int, fill: Str) -> Str
    requires char_count(fill) == 1
```

## fn `is_digit`

Whether `s` is not empty and every character is an ASCII digit `0`-`9`.

```pg
fn is_digit(s: Str) -> Bool
```

## fn `is_alpha`

Whether `s` is not empty and every character is an ASCII letter.

```pg
fn is_alpha(s: Str) -> Bool
```

## fn `is_alnum`

Whether `s` is not empty and every character is an ASCII letter or digit.

```pg
fn is_alnum(s: Str) -> Bool
```

## fn `is_space`

Whether `s` is not empty and every character is ASCII whitespace (space, tab, newline,
carriage return).

```pg
fn is_space(s: Str) -> Bool
```

## fn `zip`

```pg
fn zip[A, B](xs: [A], ys: [B]) -> [(A, B)]
```

## fn `enumerate`

```pg
fn enumerate[T](xs: [T]) -> [(Int, T)]
```

## fn `flatten`

```pg
fn flatten[T](xss: [[T]]) -> [T]
```

## fn `range`

The integers `lo, lo+1, ..., hi-1`.

```pg
fn range(lo: Int, hi: Int) -> [Int]
```

## fn `sum`

```pg
fn sum(xs: [Int]) -> Int
```

## fn `sum_float`

```pg
fn sum_float(xs: [Float]) -> Float
```

## fn `pow`

`base` raised to the power `exp`, by repeated squaring: `2.pow(10) == 1024`,
`n.pow(0) == 1`. Panics if the result overflows `Int`.

```pg
fn pow(base: Int, exp: Int) -> Int
    requires exp >= 0
```

## fn `checked_add`

`a + b`, or `None` if the sum overflows `Int`: `Int.MAX.checked_add(1) == None`.

```pg
fn checked_add(a: Int, b: Int) -> Option[Int]
```

## fn `checked_sub`

`a - b`, or `None` if the difference overflows `Int`.

```pg
fn checked_sub(a: Int, b: Int) -> Option[Int]
```

## fn `checked_mul`

`a * b`, or `None` if the product overflows `Int`: `(1 << 62).checked_mul(2) == None`.

```pg
fn checked_mul(a: Int, b: Int) -> Option[Int]
```

## fn `checked_pow`

`base` raised to `exp`, or `None` if the result overflows `Int`.

```pg
fn checked_pow(base: Int, exp: Int) -> Option[Int]
    requires exp >= 0
```

## fn `min`

The smaller of `a` and `b` by `cmp` (`a` if they are equal). For floats, `cmp` puts
NaN after every number, so `min(x, NaN) == x` in either order.

```pg
fn min[T: Ord](a: T, b: T) -> T
```

## fn `max`

The larger of `a` and `b` by `cmp` (`a` if they are equal).

```pg
fn max[T: Ord](a: T, b: T) -> T
```

## fn `clamp`

```pg
fn clamp[T: Ord](x: T, lo: T, hi: T) -> T
    requires lo <= hi
```

## fn `minimum`

```pg
fn minimum[T: Ord](xs: [T]) -> Option[T]
```

## fn `maximum`

```pg
fn maximum[T: Ord](xs: [T]) -> Option[T]
```

## struct `Fs`

File system access: `read_file`, `write_file`, `read_bytes`, `write_bytes`,
`append_file`, `read_range`, `exists`, `is_dir`, `stat`, `lstat`, `list_dir`,
`create_dir`, `create_dir_all`, `remove_file`, `remove_dir`, `rename`, `symlink`,
`read_link`, `set_mode`, `sync`, `truncate`. Obtained with `io.fs()`.

```pg
struct Fs {
}
```

## struct `FileInfo`

What `Fs.stat` and `Fs.lstat` tell about a file: its size in bytes, when it was last
modified (milliseconds since 1970 UTC), its permission bits (`0o644` is 420) and kind.

```pg
struct FileInfo {
    size: Int,
    modified_ms: Int,
    mode: Int,
    is_file: Bool,
    is_dir: Bool,
    is_symlink: Bool,
}
```

## impl `Fs`

### `Fs.create_dir`

Create the directory `path`; its parent must exist, and `path` must not.

```pg
fn create_dir(self, path: Str) -> Result[(), Str]
```

### `Fs.create_dir_all`

Create the directory `path` and any missing parents; one that exists is fine.

```pg
fn create_dir_all(self, path: Str) -> Result[(), Str]
```

### `Fs.remove_dir`

Remove the directory `path`, which must be empty.

```pg
fn remove_dir(self, path: Str) -> Result[(), Str]
```

### `Fs.rename`

Rename (move) `from` to `to`, replacing a file at `to`: atomic on one file system,
which makes "write a temporary file, then rename it" a safe way to replace a file.

```pg
fn rename(self, from: Str, to: Str) -> Result[(), Str]
```

### `Fs.stat`

Size, modification time, mode and kind of `path`, following symbolic links.

```pg
fn stat(self, path: Str) -> Result[FileInfo, Str]
```

### `Fs.lstat`

As `stat`, but of a symbolic link itself rather than what it points to.

```pg
fn lstat(self, path: Str) -> Result[FileInfo, Str]
```

### `Fs.symlink`

Create a symbolic link at `path` that points to `target`.

```pg
fn symlink(self, target: Str, path: Str) -> Result[(), Str]
```

### `Fs.set_mode`

Set the permission bits of `path`, e.g. `fs.set_mode(p, 0o600)`.

```pg
fn set_mode(self, path: Str, mode: Int) -> Result[(), Str]
```

### `Fs.sync`

Make what was written to the file (or directory entry) `path` durable: flush it
from the operating system's cache to the disk.

```pg
fn sync(self, path: Str) -> Result[(), Str]
```

### `Fs.truncate`

Cut the file `path` to `len` bytes (or extend it with zero bytes).

```pg
fn truncate(self, path: Str, len: Int) -> Result[(), Str]
```

### `Fs.open`

Open the file `path` for reading.

```pg
fn open(self, path: Str) -> Result[File, Str]
```

### `Fs.create`

Open the file `path` for writing, creating it or emptying the one there.

```pg
fn create(self, path: Str) -> Result[File, Str]
```

### `Fs.append_to`

Open the file `path` for appending, creating it if needed: every `write` goes to the
end of the file, even with other writers.

```pg
fn append_to(self, path: Str) -> Result[File, Str]
```

### `Fs.open_rw`

Open the file `path` for reading and writing at any position (`read_at`,
`write_at`), creating it if needed; an existing file is kept as it is.

```pg
fn open_rw(self, path: Str) -> Result[File, Str]
```

## struct `File`

An open file, from `fs.open`, `create`, `append_to` or `open_rw`. Reads and writes go
to the operating system directly (there is no buffer to flush: collect small writes in
a `[UInt8]` or `StrBuilder` first). `read`/`write` use the file's position;
`read_at`/`write_at` take a byte offset and leave the position alone. Close a file with
`close()` when done: a closed `File` (and every copy of it) returns `Err` from every method,
and the operating system's limit on open files is a few thousand. Holding a `File` is
the authority to use it.

```pg
struct File {
    fd: Int,
}
```

## impl `File`

### `File.read`

Up to `max` bytes from the position; fewer at the end of the file, and none there.

```pg
fn read(self, max: Int) -> Result[[UInt8], Str]
```

### `File.read_at`

Up to `max` bytes from byte `offset`; the position is not used or changed.

```pg
fn read_at(self, offset: Int, max: Int) -> Result[[UInt8], Str]
```

### `File.read_all`

Everything from the position to the end of the file.

```pg
fn read_all(self) -> Result[[UInt8], Str]
```

### `File.write`

Write all of `bs` at the position (at the end for a file from `append_to`).

```pg
fn write(self, bs: [UInt8]) -> Result[(), Str]
```

### `File.write_str`

Write the UTF-8 bytes of `s`, as `write`.

```pg
fn write_str(self, s: Str) -> Result[(), Str]
```

### `File.write_at`

Write all of `bs` at byte `offset` (past the end, the gap reads as zero bytes); the
position is not used or changed.

```pg
fn write_at(self, offset: Int, bs: [UInt8]) -> Result[(), Str]
```

### `File.seek`

Move the position to byte `pos` from the start; returns it.

```pg
fn seek(self, pos: Int) -> Result[Int, Str]
```

### `File.seek_end`

Move the position to `delta` bytes from the end (0: the end); returns the new
position.

```pg
fn seek_end(self, delta: Int) -> Result[Int, Str]
```

### `File.position`

The position: the offset of the next `read` or `write`.

```pg
fn position(self) -> Result[Int, Str]
```

### `File.size`

The file's size in bytes.

```pg
fn size(self) -> Result[Int, Str]
```

### `File.sync`

Make what was written durable (fsync): flush it from the operating system's cache to
the disk.

```pg
fn sync(self) -> Result[(), Str]
```

### `File.truncate`

Cut the file to `len` bytes (or extend it with zero bytes); the position is kept.

```pg
fn truncate(self, len: Int) -> Result[(), Str]
```

### `File.close`

Close the file. Later calls on this variable, and on every copy of it, return
`Err`. If another thread is in a call on a copy, the file is closed when that call
returns (and the result of the operating system's close is not reported).

```pg
fn close(inout self) -> Result[(), Str]
```

## struct `Proc`

Running other programs: `run(cmd, args)` and `run_input(cmd, args, stdin)`, each
`-> Result[ProcOutput, Str]`. No shell is involved. Obtained with `io.proc()`.

```pg
struct Proc {
}
```

## struct `CPtr`

An opaque C pointer, for handles that C libraries hand out (`sqlite3 *`, `FILE *`).
It crosses `extern` as `void *` (`inout p: CPtr` as `void **`, for C functions that
return a handle through a parameter). PG code cannot read through it; `CPtr {}` is
the null pointer. Methods: `is_null()`, `addr() -> Int`.

```pg
struct CPtr {
}
```

## impl `Eq` for `CPtr`

## impl `Hash` for `CPtr`

## impl `Show` for `CPtr`

## struct `ProcOutput`

What a finished program left behind: its exit code (128 + N if killed by signal N)
and everything it wrote.

```pg
struct ProcOutput {
    code: Int,
    stdout: Str,
    stderr: Str,
}
```

## struct `ProcOptions`

How to run a program with `Proc.exec`. Start from `proc_options()` and change what
you need: `ProcOptions { timeout_ms: 5000, ..proc_options() }`.

```pg
struct ProcOptions {
    input: [UInt8],
    cwd: Str,
    env: [(Str, Str)],
    timeout_ms: Int,
    max_output: Int,
}
```

## fn `proc_options`

The options `Proc.exec` uses when nothing is changed: no input, this process's
directory and environment, no time limit and no output limit.

```pg
fn proc_options() -> ProcOptions
```

## struct `ProcResult`

How a program run by `Proc.exec` ended. `code` is its exit status, or 128 plus the
signal that ended it (`signal`, 0 when it exited); a program killed for running past
its timeout has `timed_out` set. The output is kept as bytes, exactly as written.

```pg
struct ProcResult {
    code: Int,
    signal: Int,
    timed_out: Bool,
    truncated: Bool,
    elapsed_ms: Int,
    stdout: [UInt8],
    stderr: [UInt8],
}
```

## impl `ProcResult`

### `ProcResult.success`

Whether it exited with status 0 in time.

```pg
fn success(self) -> Bool
```

## impl `Proc`

### `Proc.exec`

Runs `cmd` (searched in `PATH`, no shell) with `args` and the options in `opts`,
and waits for it: `io.proc().exec("make", ["-j4"], ProcOptions { cwd: "src", timeout_ms: 60000, ..proc_options() })`.
Err when it cannot be started (no such program, no such directory, or an
environment variable name that is empty or holds `=` or NUL). Not available on
Windows and WASI yet (`run` is, on Windows).

```pg
fn exec(self, cmd: Str, args: [Str], opts: ProcOptions) -> Result[ProcResult, Str]
```

### `Proc.spawn`

Starts `cmd` like `exec` and returns at once with a `Child` to wait for or kill:
`let c = io.proc().spawn("make", [], proc_options())?` ... `c.wait_for(100)?`.
`opts.timeout_ms` counts from the start; past it the next wait kills the program.
Every `Child` must be waited for until it ends, or it stays a zombie process (and
its output buffers stay allocated) until this program exits.

```pg
fn spawn(self, cmd: Str, args: [Str], opts: ProcOptions) -> Result[Child, Str]
```

## struct `Child`

A program started by `Proc.spawn`. Holding one is the authority to wait for it and to
kill it. It is fed its input and its output is collected only while some thread waits
for it (`wait` or `wait_for`), so a program that writes more than a pipe holds (64 KiB
on Linux) pauses until then. Once a wait has returned its result, every method of
every copy returns `Err`.

```pg
struct Child {
    id: Int,
}
```

## impl `Child`

### `Child.wait`

Waits until the program ends (or its timeout kills it) and returns how it ended.

```pg
fn wait(self) -> Result[ProcResult, Str]
```

### `Child.wait_for`

Waits at most `ms` milliseconds: `Some(result)` if the program ended, `None` if it
is still running (wait again later; nothing is lost meanwhile).

```pg
fn wait_for(self, ms: Int) -> Result[Option[ProcResult], Str]
```

### `Child.kill`

Kills the program and every process in its group (SIGKILL). A wait then returns
its result, with `signal` 9.

```pg
fn kill(self) -> Result[(), Str]
```

### `Child.pid`

Its process id.

```pg
fn pid(self) -> Result[Int, Str]
```

## struct `Net`

Network access: `tcp_connect(host, port)`, `tcp_listen(port)`, `poll(...)`. Obtained
with `io.net()`.

```pg
struct Net {
}
```

## struct `Ready`

What `Net.poll` found ready: indices into its `reads`, `accepts` and `writes`.

```pg
struct Ready {
    reads: [Int],
    accepts: [Int],
    writes: [Int],
}
```

## impl `Net`

### `Net.poll`

Wait until a connection in `reads` has data (or its peer closed it), a listener in
`accepts` has a connection waiting, a connection in `writes` can take more bytes
(see `write_some`), or `timeout_ms` passes (-1: no limit), and say which are ready;
all three lists are empty after a timeout. One task can serve many connections this
way; inside `concurrently`, the other tasks run while it waits.

```pg
fn poll(self, reads: [TcpConn], accepts: [TcpListener], writes: [TcpConn], timeout_ms: Int) -> Result[Ready, Str]
```

## struct `Clock`

Time: `now_ms()` (monotonic milliseconds), `now_ns()` (monotonic nanoseconds), `unix_ms()`, `sleep_ms(ms)`. Obtained with `io.clock()`.

```pg
struct Clock {
}
```

## struct `Rand`

Randomness: `int(lo, hi)` (inclusive), `float()` in [0, 1). Obtained with `io.rand()`.

```pg
struct Rand {
}
```

## struct `Env`

The process environment: `args()`, `get(name)`. Obtained with `io.env()`.

```pg
struct Env {
}
```

## struct `Console`

Standard input and output: `print`, `println`, `eprintln`, `read_line`.
Obtained with `io.console()`.

```pg
struct Console {
}
```

## struct `TcpConn`

An open TCP connection: `read(max)` (an empty string at end of stream),
`write(data)`, `read_bytes(max)`, `write_bytes(bs)`, `write_some(bs)` (what the socket
takes now, without waiting: the count written, 0 when it is full), `peer()`,
`set_nodelay(on)`, `set_recv_buffer(n)`, `set_send_buffer(n)`, `close()`.
Holding one is the authority to use it.

```pg
struct TcpConn {
    fd: Int,
}
```

## impl `TcpConn`

### `TcpConn.set_nodelay`

Turn Nagle's algorithm off (`true`): each write is sent at once instead of waiting
to be joined with the next, which lowers the latency of small request/response
exchanges.

```pg
fn set_nodelay(self, on: Bool) -> Result[(), Str]
```

### `TcpConn.nodelay`

Whether Nagle's algorithm is off (`set_nodelay(true)`).

```pg
fn nodelay(self) -> Result[Bool, Str]
```

### `TcpConn.set_recv_buffer`

Ask for a kernel receive buffer of `bytes` (more than 0). The kernel may round
the size, or double it as Linux does; `recv_buffer()` says what it chose.

```pg
fn set_recv_buffer(self, bytes: Int) -> Result[(), Str]
```

### `TcpConn.set_send_buffer`

Ask for a kernel send buffer of `bytes` (more than 0), as `set_recv_buffer`.

```pg
fn set_send_buffer(self, bytes: Int) -> Result[(), Str]
```

### `TcpConn.recv_buffer`

The size of the kernel receive buffer, in bytes.

```pg
fn recv_buffer(self) -> Result[Int, Str]
```

### `TcpConn.send_buffer`

The size of the kernel send buffer, in bytes.

```pg
fn send_buffer(self) -> Result[Int, Str]
```

## struct `TcpListener`

A listening TCP socket: `accept()`, `accept_now()`, `port()`, `close()`. Copies of it
are the same socket: several threads may accept on it, and the kernel gives each
connection to one of them.

```pg
struct TcpListener {
    fd: Int,
}
```

## impl `TcpListener`

### `TcpListener.accept_now`

A connection that is waiting now, or `None`, without waiting. After `Net.poll`
said the listener is ready, use this rather than `accept`: another thread (or the
client giving up) may have taken the connection, and `accept` would then wait for
the next one.

```pg
fn accept_now(self) -> Result[Option[TcpConn], Str]
```

## struct `Iter[T]`

A lazy sequence: nothing is computed until it is consumed, so iterators can be
infinite and chains of `map`/`filter` build no intermediate arrays. Make one with
`xs.iter()`, `range_iter`, `count_from`, `iterate`, `unfold` or `once`; consume it
with `for x in it`, `to_array`, `fold`, `count`, `find` and friends. An `Iter` is a
value: consuming it twice computes it twice.

```pg
struct Iter[T] {
    step: fn() -> Option[(T, Iter[T])],
}
```

## impl `Iter[T]`

### `Iter.next`

The first element and the rest, or `None` when the iterator is exhausted.

```pg
fn next(self) -> Option[(T, Iter[T])]
```

### `Iter.map`

```pg
fn map[U](self, f: fn(T) -> U) -> Iter[U]
```

### `Iter.filter`

```pg
fn filter(self, keep: fn(T) -> Bool) -> Iter[T]
```

### `Iter.filter_map`

Map and keep the `Some` results.

```pg
fn filter_map[U](self, f: fn(T) -> Option[U]) -> Iter[U]
```

### `Iter.take`

At most the first `n` elements.

```pg
fn take(self, n: Int) -> Iter[T]
```

### `Iter.skip`

All but the first `n` elements.

```pg
fn skip(self, n: Int) -> Iter[T]
```

### `Iter.take_while`

```pg
fn take_while(self, keep: fn(T) -> Bool) -> Iter[T]
```

### `Iter.skip_while`

```pg
fn skip_while(self, drop: fn(T) -> Bool) -> Iter[T]
```

### `Iter.step_by`

Every `n`-th element, starting with the first.

```pg
fn step_by(self, n: Int) -> Iter[T]
    requires n > 0
```

### `Iter.zip`

Pairs of elements; stops at the shorter iterator.

```pg
fn zip[U](self, other: Iter[U]) -> Iter[(T, U)]
```

### `Iter.enumerate`

`(index, element)` pairs, counting from 0.

```pg
fn enumerate(self) -> Iter[(Int, T)]
```

### `Iter.chain`

This iterator's elements, then `other`'s.

```pg
fn chain(self, other: Iter[T]) -> Iter[T]
```

### `Iter.flat_map`

Map each element to an iterator and flatten the results.

```pg
fn flat_map[U](self, f: fn(T) -> Iter[U]) -> Iter[U]
```

### `Iter.to_array`

Collect the elements into an array.

```pg
fn to_array(self) -> [T]
```

### `Iter.fold`

```pg
fn fold[A](self, init: A, f: fn(A, T) -> A) -> A
```

### `Iter.each`

```pg
fn each(self, f: fn(T) -> ())
```

### `Iter.count`

```pg
fn count(self) -> Int
```

### `Iter.sum_by`

Sum of `f` over the elements.

```pg
fn sum_by(self, f: fn(T) -> Int) -> Int
```

### `Iter.any`

```pg
fn any(self, pred: fn(T) -> Bool) -> Bool
```

### `Iter.all`

```pg
fn all(self, pred: fn(T) -> Bool) -> Bool
```

### `Iter.find`

```pg
fn find(self, pred: fn(T) -> Bool) -> Option[T]
```

### `Iter.first`

```pg
fn first(self) -> Option[T]
```

### `Iter.last`

```pg
fn last(self) -> Option[T]
```

### `Iter.nth`

The element at position `n` (from 0).

```pg
fn nth(self, n: Int) -> Option[T]
```

## fn `iter`

A lazy view of an array's elements.

```pg
fn iter[T](xs: [T]) -> Iter[T]
```

## fn `range_iter`

The integers `lo, lo + 1, ..., hi - 1`.

```pg
fn range_iter(lo: Int, hi: Int) -> Iter[Int]
```

## fn `count_from`

The integers `n, n + 1, n + 2, ...` (infinite).

```pg
fn count_from(n: Int) -> Iter[Int]
```

## fn `iterate`

`x, f(x), f(f(x)), ...` (infinite).

```pg
fn iterate[T](x: T, f: fn(T) -> T) -> Iter[T]
```

## fn `unfold`

A generator: `f(state)` gives the next element and the next state, or `None` to stop.

```pg
fn unfold[S, T](state: S, f: fn(S) -> Option[(T, S)]) -> Iter[T]
```

## fn `once`

An iterator with a single element.

```pg
fn once[T](x: T) -> Iter[T]
```

## fn `empty_iter`

An iterator with no elements.

```pg
fn empty_iter[T]() -> Iter[T]
```

## struct `Map[K, V]`

An ordered map from keys to values: a balanced search tree (an AA tree), so `get`,
`set` and `remove` take O(log n) steps. Iteration is in key order.

```pg
struct Map[K, V] {
    root: MapTree[K, V],
    size: Int,
}
```

## enum `MapTree[K, V]`

A node of `Map`'s tree: `MapBranch(level, left, key, value, right)`. A left child is one
level below its parent; a right child is on the same level or one below, and its own
right child is below the parent.

```pg
enum MapTree[K, V] {
    MapLeaf,
    MapBranch(Int, MapTree[K, V], K, V, MapTree[K, V]),
}
```

## impl `Map[K: Ord, V]`

### `Map.new`

```pg
fn new() -> Map[K, V]
```

### `Map.get`

```pg
fn get(self, k: K) -> Option[V]
```

### `Map.get_or`

```pg
fn get_or(self, k: K, default: V) -> V
```

### `Map.take_or`

The value of `k` (or `default` if `k` is absent), taken out of the map: `default`
takes its place. As for `HashMap.take_or`.

```pg
fn take_or(inout self, k: K, default: V) -> V
```

### `Map.contains`

```pg
fn contains(self, k: K) -> Bool
```

### `Map.update`

Set the value of `k` to `f(old)`, where `old` is its current value or `default` if
`k` is absent. As for `HashMap.update`, the old value is taken out of the map while
`f` runs, so `m.update(k, [], fn(g) { var a = g; a.push(x); a })` changes it in
place instead of copying it.

```pg
fn update(inout self, k: K, default: V, f: fn(V) -> V)
```

### `Map.set`

```pg
fn set(inout self, k: K, v: V)
```

### `Map.remove`

```pg
fn remove(inout self, k: K) -> Option[V]
```

### `Map.len`

```pg
fn len(self) -> Int
```

### `Map.is_empty`

```pg
fn is_empty(self) -> Bool
```

### `Map.keys`

The keys in order (O(n): the tree is walked).

```pg
fn keys(self) -> [K]
```

### `Map.values`

The values in key order (O(n)).

```pg
fn values(self) -> [V]
```

### `Map.entries`

```pg
fn entries(self) -> [(K, V)]
```

### `Map.first`

The entry with the smallest key, or `None` if the map is empty (O(log n)).

```pg
fn first(self) -> Option[(K, V)]
```

### `Map.last`

The entry with the largest key, or `None` if the map is empty (O(log n)).

```pg
fn last(self) -> Option[(K, V)]
```

### `Map.floor`

The entry with the largest key `<= k`, or `None` (O(log n)).

```pg
fn floor(self, k: K) -> Option[(K, V)]
```

### `Map.ceil`

The entry with the smallest key `>= k`, or `None` (O(log n)).

```pg
fn ceil(self, k: K) -> Option[(K, V)]
```

### `Map.range`

The entries with `lo <= key < hi`, in key order (O(log n + m) for m entries).

```pg
fn range(self, lo: K, hi: K) -> [(K, V)]
```

### `Map.iter_from`

The entries with keys `>= lo`, in key order, produced lazily: reaching the first one
costs O(log n) and each next one O(log n) at most, so
`m.iter_from(k).take(10)` does not walk the whole map. Later changes to the map do
not affect the iterator.

```pg
fn iter_from(self, lo: K) -> Iter[(K, V)]
```

### `Map.iter`

The `(key, value)` pairs in key order: `for (k, v) in m { ... }`. The walk is lazy
(stopping early costs nothing more) and sees the map as it was when the iterator was
made: later changes to the map do not affect it.

```pg
fn iter(self) -> Iter[(K, V)]
```

## fn `show_nested`

The text form of `x` as an element of a collection (strings are quoted).

```pg
fn show_nested[T: Show](x: T) -> Str
```

## impl `Show` for `Map[K: Show, V: Show]`

## struct `HashMap[K, V]`

A hash map with insertion-ordered iteration (removal moves the last entry
into the hole). Keys must be `Hash` (derived for every `Eq` type).

```pg
struct HashMap[K, V] {
    slots: [Int],
    keys: [K],
    vals: [V],
    used: Int,
}
```

## impl `HashMap[K: Hash, V]`

### `HashMap.new`

```pg
fn new() -> HashMap[K, V]
```

### `HashMap.get`

```pg
fn get(self, k: K) -> Option[V]
```

### `HashMap.get_or`

```pg
fn get_or(self, k: K, default: V) -> V
```

### `HashMap.take_or`

The value of `k` (or `default` if `k` is absent), taken out of the map: `default`
takes its place, and the key keeps its place in the iteration order. Changing the
value and writing it back with `set` then changes it in place instead of copying it;
the compiler uses this for `var g = m.get_or(k, d)` ... `m.set(k, g)` when nothing
in between uses `m`.

```pg
fn take_or(inout self, k: K, default: V) -> V
```

### `HashMap.contains`

```pg
fn contains(self, k: K) -> Bool
```

### `HashMap.set`

```pg
fn set(inout self, k: K, v: V)
```

### `HashMap.update`

Set the value of `k` to `f(old)`, where `old` is its current value or `default` if
`k` is absent. The key keeps its place in the iteration order. The old value is
taken out of the map while `f` runs, so a closure that changes it, such as
`m.update(k, [], fn(g) { var a = g; a.push(x); a })`, changes it in place instead of
copying it.

```pg
fn update(inout self, k: K, default: V, f: fn(V) -> V)
```

### `HashMap.remove`

```pg
fn remove(inout self, k: K) -> Option[V]
```

### `HashMap.len`

```pg
fn len(self) -> Int
```

### `HashMap.is_empty`

```pg
fn is_empty(self) -> Bool
```

### `HashMap.keys`

```pg
fn keys(self) -> [K]
```

### `HashMap.values`

```pg
fn values(self) -> [V]
```

### `HashMap.entries`

```pg
fn entries(self) -> [(K, V)]
```

### `HashMap.iter`

The `(key, value)` pairs, lazily: `for (k, v) in m { ... }`.

```pg
fn iter(self) -> Iter[(K, V)]
```

## struct `Set[T]`

A set of distinct values (a hash set; iterates in insertion order, and removal
moves the last value into the hole).

```pg
struct Set[T] {
    map: HashMap[T, Bool],
}
```

## impl `Set[T: Hash]`

### `Set.new`

```pg
fn new() -> Set[T]
```

### `Set.from`

A set of the distinct elements of `xs`.

```pg
fn from(xs: [T]) -> Set[T]
```

### `Set.insert`

Adds `x`; returns whether it was new.

```pg
fn insert(inout self, x: T) -> Bool
```

### `Set.remove`

Removes `x`; returns whether it was present.

```pg
fn remove(inout self, x: T) -> Bool
```

### `Set.contains`

```pg
fn contains(self, x: T) -> Bool
```

### `Set.len`

```pg
fn len(self) -> Int
```

### `Set.is_empty`

```pg
fn is_empty(self) -> Bool
```

### `Set.to_array`

```pg
fn to_array(self) -> [T]
```

### `Set.iter`

```pg
fn iter(self) -> Iter[T]
```

### `Set.union`

```pg
fn union(self, other: Set[T]) -> Set[T]
```

### `Set.intersection`

```pg
fn intersection(self, other: Set[T]) -> Set[T]
```

### `Set.difference`

```pg
fn difference(self, other: Set[T]) -> Set[T]
```

### `Set.is_subset`

```pg
fn is_subset(self, other: Set[T]) -> Bool
```

## impl `Eq` for `Set[T: Hash]`

## impl `Show` for `Set[T: Hash + Show]`

## struct `StrBuilder`

Builds a string piece by piece in amortized linear time. (`s = s + x` on a local or a
field is linear too: the string grows in place when nothing else holds it.)

```pg
struct StrBuilder {
    buf: Str,
}
```

## impl `StrBuilder`

### `StrBuilder.new`

```pg
fn new() -> StrBuilder
```

### `StrBuilder.push`

```pg
fn push(inout self, s: Str)
```

### `StrBuilder.push_line`

Appends `s` and a newline.

```pg
fn push_line(inout self, s: Str)
```

### `StrBuilder.len`

Length in bytes so far.

```pg
fn len(self) -> Int
```

### `StrBuilder.to_str`

```pg
fn to_str(self) -> Str
```

## impl `Eq` for `HashMap[K: Hash, V: Eq]`

## impl `Show` for `HashMap[K: Show, V: Show]`

## fn `par_map`

Apply `f` to every element in parallel and collect the results in order.
Tasks run on up to one thread per core and all finish before `par_map`
returns (structured concurrency). Closures capture values, not variables,
so tasks cannot race; a panic in any task is re-raised here.

```pg
fn par_map[T, U](xs: [T], f: fn(T) -> U) -> [U]
```

## fn `par_map_io`

Like `par_map`, for tasks that need the `Io` capability.

```pg
fn par_map_io[T, U](io: Io, xs: [T], f: fn(Io, T) -> U) -> [U]
```

## fn `threads_io`

Like `par_map_io`, but every element gets a thread of its own, however many cores
there are, so all of them run at once: for tasks that run until told to stop, such as
a server's accept loop beside its workers. `par_map_io` would start at most one thread
per core and leave the rest waiting. At most 256 elements; like `par_map_io`, it
returns once every task has finished.

```pg
fn threads_io[T, U](io: Io, xs: [T], f: fn(Io, T) -> U) -> [U]
```

## fn `par`

Run two computations in parallel and return both results.

```pg
fn par[A, B](f: fn() -> A, g: fn() -> B) -> (A, B)
```

## fn `concurrently`

Runs every task concurrently, as coroutines on this thread's event loop (a task that
waits on I/O or a sleep lets the others run), and returns their results in order once
all have finished. If one panics, the others are
cancelled and the panic is re-raised here.

```pg
fn concurrently[T](io: Io, tasks: [fn(Io) -> T]) -> [T]
```

## fn `race`

Runs the tasks concurrently and returns the result of the first to finish; the others
are cancelled (their sleeps end early, and socket reads and accepts return
`Err("cancelled")`) and waited for before `race` returns.

```pg
fn race[T](io: Io, tasks: [fn(Io) -> T]) -> T
```

## fn `with_timeout`

Runs `task` with a deadline: `Some(result)` if it finishes within `ms` milliseconds,
otherwise it is cancelled, waited for, and the result is `None`. The task always starts
(with `ms` 0 too), and one that ends after the deadline gives `None` even if it was not
interrupted; a negative `ms` means no deadline.

```pg
fn with_timeout[T](io: Io, ms: Int, task: fn(Io) -> T) -> Option[T]
```

## fn `par_all`

Run every task in parallel and return their results in order.

```pg
fn par_all[T](tasks: [fn() -> T]) -> [T]
```

## impl `Default` for `Map[K: Ord, V]`

## impl `Default` for `HashMap[K: Hash, V]`

## impl `Default` for `Set[T: Hash]`

