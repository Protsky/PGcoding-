// The PG playground. The compiler itself (pg.wasm, built for wasm32-wasip1) runs in the
// browser under the small WASI shim below, for Check, Verify, Format and Show C. Running a
// program needs a C compiler, so Run and Test go to the server of `pg playground`, which
// compiles the program to WebAssembly and runs it in a sandbox; a static copy of the site
// without that server can still check, verify and format.
'use strict';

const $ = (id) => document.getElementById(id);
const editor = $('editor'), output = $('output'), status = $('status');
let module = null;

// ---------------------------------------------------------------------------- WASI shim

const ENOENT = 44, EBADF = 8, ENOSYS = 52, ENOTDIR = 54, EINVAL = 28;

class Exit {
  constructor(code) { this.code = code; }
}

/** Runs pg.wasm once with `args`; `files` is the in-memory working directory. */
function runCompiler(args, files) {
  const enc = new TextEncoder(), dec = new TextDecoder();
  let mem = null;
  const view = () => new DataView(mem.buffer);
  const bytes = () => new Uint8Array(mem.buffer);
  const out = { 1: [], 2: [] };
  // fd 3 is the preopened working directory "."
  const fds = new Map([[3, { dir: true }]]);
  let nextFd = 4;
  const str = (p, n) => dec.decode(bytes().subarray(p, p + n));
  const argv = ['pg', ...args].map((a) => enc.encode(a + '\0'));
  const norm = (p) => p.replace(/^\.\//, '');
  const filestat = (ptr, isDir, size) => {
    const v = view();
    for (let i = 0; i < 64; i += 8) v.setBigUint64(ptr + i, 0n, true);
    v.setUint8(ptr + 16, isDir ? 3 : 4);
    v.setBigUint64(ptr + 24, 1n, true);
    v.setBigUint64(ptr + 32, BigInt(size), true);
  };
  const wasi = {
    args_sizes_get(c, s) {
      view().setUint32(c, argv.length, true);
      view().setUint32(s, argv.reduce((n, a) => n + a.length, 0), true);
      return 0;
    },
    args_get(ptrs, buf) {
      for (const a of argv) {
        view().setUint32(ptrs, buf, true);
        bytes().set(a, buf);
        ptrs += 4; buf += a.length;
      }
      return 0;
    },
    environ_sizes_get(c, s) { view().setUint32(c, 0, true); view().setUint32(s, 0, true); return 0; },
    environ_get() { return 0; },
    clock_time_get(id, prec, ptr) {
      view().setBigUint64(ptr, BigInt(Math.round((id === 0 ? Date.now() : performance.now()) * 1e6)), true);
      return 0;
    },
    random_get(ptr, n) { crypto.getRandomValues(bytes().subarray(ptr, ptr + n)); return 0; },
    proc_exit(code) { throw new Exit(code); },
    sched_yield() { return 0; },
    fd_prestat_get(fd, ptr) {
      if (fd !== 3) return EBADF;
      view().setUint8(ptr, 0);
      view().setUint32(ptr + 4, 1, true);
      return 0;
    },
    fd_prestat_dir_name(fd, ptr, n) {
      if (fd !== 3) return EBADF;
      bytes().set(enc.encode('.').subarray(0, n), ptr);
      return 0;
    },
    fd_fdstat_get(fd, ptr) {
      const v = view();
      const f = fds.get(fd);
      if (fd > 2 && !f) return EBADF;
      v.setUint8(ptr, fd <= 2 ? 2 : f.dir ? 3 : 4);
      v.setUint16(ptr + 2, 0, true);
      v.setBigUint64(ptr + 8, 0xffffffffffffffffn, true);
      v.setBigUint64(ptr + 16, 0xffffffffffffffffn, true);
      return 0;
    },
    fd_fdstat_set_flags() { return 0; },
    fd_filestat_get(fd, ptr) {
      const f = fds.get(fd);
      if (fd <= 2) { filestat(ptr, false, 0); return 0; }
      if (!f) return EBADF;
      filestat(ptr, f.dir, f.dir ? 0 : f.data.length);
      return 0;
    },
    path_filestat_get(fd, flags, p, n, ptr) {
      const name = norm(str(p, n));
      if (name === '.' || name === '') { filestat(ptr, true, 0); return 0; }
      if (!(name in files)) return ENOENT;
      filestat(ptr, false, enc.encode(files[name]).length);
      return 0;
    },
    path_open(dirfd, dirflags, p, n, oflags, rb, ri, fdflags, fdOut) {
      if (dirfd !== 3) return EBADF;
      const name = norm(str(p, n));
      if (name === '.' || name === '') {
        fds.set(nextFd, { dir: true });
      } else {
        if (oflags & 2) return ENOTDIR;
        if (!(name in files) && !(oflags & 1)) return ENOENT;
        if (!(name in files) || oflags & 8) files[name] = '';
        fds.set(nextFd, { name, data: enc.encode(files[name]), pos: 0, dirty: false, append: !!(fdflags & 1) });
      }
      view().setUint32(fdOut, nextFd++, true);
      return 0;
    },
    fd_read(fd, iovs, len, nread) {
      const f = fds.get(fd);
      let total = 0;
      if (f && !f.dir) {
        for (let i = 0; i < len; i++) {
          const buf = view().getUint32(iovs + i * 8, true), n = view().getUint32(iovs + i * 8 + 4, true);
          const chunk = f.data.subarray(f.pos, f.pos + n);
          bytes().set(chunk, buf);
          f.pos += chunk.length; total += chunk.length;
          if (chunk.length < n) break;
        }
      } else if (fd !== 0) return EBADF;
      view().setUint32(nread, total, true);
      return 0;
    },
    fd_write(fd, iovs, len, nwritten) {
      let total = 0;
      const f = fds.get(fd);
      for (let i = 0; i < len; i++) {
        const buf = view().getUint32(iovs + i * 8, true), n = view().getUint32(iovs + i * 8 + 4, true);
        const chunk = bytes().slice(buf, buf + n);
        if (fd === 1 || fd === 2) out[fd].push(chunk);
        else if (f && !f.dir) {
          if (f.append) f.pos = f.data.length;
          const grown = new Uint8Array(Math.max(f.data.length, f.pos + n));
          grown.set(f.data); grown.set(chunk, f.pos);
          f.data = grown; f.pos += n; f.dirty = true;
        } else return EBADF;
        total += n;
      }
      view().setUint32(nwritten, total, true);
      return 0;
    },
    fd_seek(fd, offset, whence, ptr) {
      const f = fds.get(fd);
      if (!f || f.dir) return EBADF;
      const base = whence === 0 ? 0 : whence === 1 ? f.pos : f.data.length;
      f.pos = base + Number(offset);
      view().setBigUint64(ptr, BigInt(f.pos), true);
      return 0;
    },
    fd_close(fd) {
      const f = fds.get(fd);
      if (f && f.dirty) files[f.name] = dec.decode(f.data);
      fds.delete(fd);
      return 0;
    },
    fd_sync() { return 0; },
    fd_datasync() { return 0; },
    fd_readdir() { return ENOSYS; },
    path_create_directory() { return ENOSYS; },
    path_readlink() { return EINVAL; },
    path_unlink_file() { return ENOSYS; },
    poll_oneoff() { return ENOSYS; },
  };
  const imports = {};
  for (const imp of WebAssembly.Module.imports(module)) {
    imports[imp.module] ??= {};
    if (imp.kind === 'function') {
      imports[imp.module][imp.name] = (imp.module === 'wasi_snapshot_preview1' && wasi[imp.name]) || (() => ENOSYS);
    }
  }
  const instance = new WebAssembly.Instance(module, imports);
  mem = instance.exports.memory;
  let code = 0;
  try {
    instance.exports._start();
  } catch (e) {
    if (e instanceof Exit) code = e.code;
    else { out[2].push(enc.encode(`internal compiler error: ${e}\n`)); code = 101; }
  }
  for (const [fd, f] of fds) if (f.dirty) files[f.name] = dec.decode(f.data);
  const join = (chunks) => dec.decode(new Uint8Array(chunks.flatMap((c) => [...c])));
  return { code, stdout: join(out[1]), stderr: join(out[2]) };
}

// ---------------------------------------------------------------------------- UI

function show(text, cls) {
  output.textContent = '';
  const escaped = text.replace(/[&<>]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;' })[c]);
  // error codes become links to their explanation
  output.innerHTML = escaped.replace(/\b(E0\d{3})\b/g, '<a data-code="$1" title="explain $1">$1</a>');
  if (cls) output.className = cls;
}

function compile(args) {
  if (!module) { show('The compiler has not loaded (pg.wasm is missing from this site).', 'err'); return null; }
  const files = { 'main.pg': editor.value };
  const r = runCompiler([...args.slice(0, 1), 'main.pg', ...args.slice(1)], files);
  return { ...r, files };
}

function check() {
  const r = compile(['check']);
  if (r) show(r.code === 0 ? 'No errors.' : r.stderr, r.code === 0 ? 'ok' : 'err');
}

function verify() {
  const r = compile(['verify']);
  if (r) show(r.stdout + r.stderr, r.code === 0 ? '' : 'err');
}

function format() {
  const r = compile(['fmt']);
  if (!r) return;
  if (r.code === 0) {
    const pos = editor.selectionStart;
    editor.value = r.files['main.pg'];
    editor.selectionStart = editor.selectionEnd = Math.min(pos, editor.value.length);
    show('Formatted.', 'ok');
  } else show(r.stderr, 'err');
  save();
}

function showC() {
  const r = compile(['emit-c']);
  if (r) show(r.code === 0 ? r.stdout : r.stderr, r.code === 0 ? '' : 'err');
}

function explain(code) {
  const r = module && runCompiler(['explain', code], {});
  show(r ? r.stdout + r.stderr : `See the error index for ${code}.`, '');
}

async function remote(kind) {
  if (module) {
    // report compile errors at once, without a round trip
    const r = compile(['check']);
    if (r && r.code !== 0) { show(r.stderr, 'err'); return; }
  }
  show(kind === 'test' ? 'Testing…' : 'Running…', '');
  try {
    const res = await fetch('/api/' + kind, { method: 'POST', body: editor.value, headers: { 'content-type': 'text/plain' } });
    // a static host answers 404, 405 (GitHub Pages) or 501 to a POST
    if (!res.ok) throw new Error([404, 405, 501].includes(res.status) ? 'no server' : await res.text());
    const r = await res.json();
    const tail = r.timed_out ? '\n[stopped: the time limit was reached]' : r.code !== 0 ? `\n[exit code ${r.code}]` : '';
    show(r.stdout + r.stderr + tail, r.code === 0 ? '' : 'err');
  } catch (e) {
    const noServer = e.message === 'no server' || e instanceof TypeError;
    const recorded = noServer && kind === 'run' && await recordedOutput(editor.value);
    if (recorded !== false && recorded !== undefined) {
      show(recorded + '\n[recorded when this site was built: this copy of the site has no server to run\n' +
        'programs. Edit the example and run it with `pg playground` or `pg run`.]', '');
      return;
    }
    show(
      noServer
        ? 'Running programs needs the playground server: start it with `pg playground` and open\n' +
          'http://localhost:8080/playground/. This page can still Check, Verify, Format and Show C,\n' +
          'and Run shows the recorded output of the examples as they are.'
        : String(e.message),
      'err');
  }
}

let outputs = null;
/** The recorded output of the example whose text is `src` (outputs.json), or false. */
async function recordedOutput(src) {
  if (outputs === null) {
    try { outputs = await (await fetch('outputs.json')).json(); } catch { outputs = {}; }
  }
  for (const e of document.querySelectorAll('script[type="text/x-pg"]')) {
    if (e.textContent.trim() === src.trim() && e.dataset.name in outputs) return outputs[e.dataset.name];
  }
  return false;
}

function save() {
  try { localStorage.setItem('pg-playground', editor.value); } catch {}
}

function encode(s) {
  return btoa(String.fromCharCode(...new TextEncoder().encode(s))).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');
}

function decode(s) {
  const b = atob(s.replace(/-/g, '+').replace(/_/g, '/'));
  return new TextDecoder().decode(Uint8Array.from(b, (c) => c.charCodeAt(0)));
}

function setup() {
  const examples = [...document.querySelectorAll('script[type="text/x-pg"]')];
  const select = $('examples');
  select.add(new Option('Examples…', ''));
  examples.forEach((e, i) => select.add(new Option(e.dataset.name, String(i))));
  select.onchange = () => {
    if (select.value === '') return;
    editor.value = examples[+select.value].textContent.trim() + '\n';
    select.value = '';
    save();
    check();
  };
  let initial = examples[0].textContent.trim() + '\n';
  try { initial = localStorage.getItem('pg-playground') || initial; } catch {}
  if (location.hash.startsWith('#code=')) {
    try { initial = decode(location.hash.slice(6)); } catch {}
  }
  editor.value = initial;
  editor.addEventListener('input', save);
  editor.addEventListener('keydown', (e) => {
    if (e.key === 'Tab') {
      e.preventDefault();
      const s = editor.selectionStart;
      editor.setRangeText('    ', s, editor.selectionEnd, 'end');
      save();
    } else if (e.key === 'Enter' && (e.ctrlKey || e.metaKey)) {
      e.preventDefault();
      remote('run');
    } else if (e.key === 'Enter') {
      // keep the current line's indentation
      e.preventDefault();
      const s = editor.selectionStart;
      const line = editor.value.slice(editor.value.lastIndexOf('\n', s - 1) + 1, s);
      let ind = line.match(/^ */)[0];
      if (/[{(\[]\s*$/.test(line)) ind += '    ';
      editor.setRangeText('\n' + ind, s, editor.selectionEnd, 'end');
      save();
    }
  });
  $('run').onclick = () => remote('run');
  $('test').onclick = () => remote('test');
  $('check').onclick = check;
  $('verify').onclick = verify;
  $('fmt').onclick = format;
  $('c').onclick = showC;
  $('share').onclick = async () => {
    const url = location.href.split('#')[0] + '#code=' + encode(editor.value);
    history.replaceState(null, '', url);
    try { await navigator.clipboard.writeText(url); show('Link copied to the clipboard.', 'ok'); }
    catch { show(url, ''); }
  };
  output.addEventListener('click', (e) => {
    const code = e.target.dataset && e.target.dataset.code;
    if (code) explain(code);
  });
}

setup();
WebAssembly.compileStreaming(fetch('pg.wasm'))
  .catch(() => fetch('pg.wasm').then((r) => r.arrayBuffer()).then((b) => WebAssembly.compile(b)))
  .then((m) => {
    module = m;
    const v = runCompiler(['version'], {}).stdout.trim();
    status.textContent = `${v}, running in your browser`;
    check();
  })
  .catch(() => { status.textContent = 'compiler not available'; });
