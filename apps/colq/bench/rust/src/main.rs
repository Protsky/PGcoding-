//! colq_rs: the group-by and sort pipelines of colq written again in Rust (std only),
//! with the same algorithms, over the same .colq files, for the benchmark.
//!
//!   colq_rs groupby FILE.colq      SELECT user_id, count(*), sum(qty), avg(price)
//!                                  FROM t GROUP BY user_id
//!   colq_rs sort FILE.colq BUDGET TMPDIR
//!                                  SELECT id, score, category FROM t
//!                                  ORDER BY category, score DESC
//!   colq_rs filter FILE.colq       SELECT id, price FROM t WHERE price > 450 AND qty < 10
//!
//! Same algorithms as colq: block-at-a-time decoding of only the needed column chunks
//! (CRC-32 checked), hash aggregation into dense group ids with struct-of-arrays
//! accumulators (Neumaier sums, exact i64 sums with overflow detection), and an
//! external merge sort that buffers rows up to the memory budget (same size estimate),
//! sorts them with a stable merge sort of indices, spills row-major pages to temporary
//! files and merges the runs with a binary heap. Output is CSV, as colq writes it.
use std::cmp::Ordering;
use std::collections::HashMap;
use std::fs::File;
use std::io::{BufWriter, Read, Seek, SeekFrom, Write};

#[derive(Clone, Copy, PartialEq, Debug)]
enum Ty { Int, Float, Str, Bool, Null }

fn ty_from(c: u8) -> Ty {
    match c { 1 => Ty::Int, 2 => Ty::Float, 3 => Ty::Str, 4 => Ty::Bool, _ => Ty::Null }
}

/// One batch of one column (as colq's `Col`).
#[derive(Clone, Debug)]
struct Col {
    ty: Ty,
    ints: Vec<i64>,
    flts: Vec<f64>,
    strs: Vec<String>,
    nulls: Vec<bool>,
    n: usize,
}

impl Col {
    fn new(ty: Ty) -> Col { Col { ty, ints: vec![], flts: vec![], strs: vec![], nulls: vec![], n: 0 } }
    fn is_null(&self, i: usize) -> bool { !self.nulls.is_empty() && self.nulls[i] }
    fn mem_bytes(&self) -> usize {
        let mut b = self.n * 9 + 64;
        if self.ty == Ty::Str { for s in &self.strs { b += s.len() + 24; } }
        b
    }
    fn push_from(&mut self, src: &Col, i: usize) {
        let null = src.is_null(i);
        match self.ty {
            Ty::Float => self.flts.push(src.flts[i]),
            Ty::Str => self.strs.push(src.strs[i].clone()),
            _ => self.ints.push(src.ints[i]),
        }
        if null && self.nulls.is_empty() { self.nulls = vec![false; self.n]; self.nulls.push(true); }
        else if !self.nulls.is_empty() { self.nulls.push(null); }
        self.n += 1;
    }
}

// ------------------------------------------------------------------ format

fn crc32(data: &[u8]) -> u32 {
    static mut TABLE: [u32; 256] = [0; 256];
    static INIT: std::sync::Once = std::sync::Once::new();
    INIT.call_once(|| unsafe {
        for i in 0..256u32 {
            let mut c = i;
            for _ in 0..8 { c = if c & 1 != 0 { 0xedb88320 ^ (c >> 1) } else { c >> 1 }; }
            TABLE[i as usize] = c;
        }
    });
    let mut c = 0xffffffffu32;
    for &b in data { c = unsafe { TABLE[((c ^ b as u32) & 255) as usize] } ^ (c >> 8); }
    c ^ 0xffffffff
}

struct Rd<'a> { b: &'a [u8], pos: usize }

impl<'a> Rd<'a> {
    fn u8(&mut self) -> u8 { let x = self.b[self.pos]; self.pos += 1; x }
    fn u32(&mut self) -> u32 { let x = u32::from_le_bytes(self.b[self.pos..self.pos + 4].try_into().unwrap()); self.pos += 4; x }
    fn i64(&mut self) -> i64 { let x = i64::from_le_bytes(self.b[self.pos..self.pos + 8].try_into().unwrap()); self.pos += 8; x }
    fn varint(&mut self) -> u64 {
        let mut v = 0u64; let mut shift = 0;
        loop { let b = self.u8(); v |= ((b & 127) as u64) << shift; if b < 128 { break; } shift += 7; }
        v
    }
    fn svarint(&mut self) -> i64 { let z = self.varint(); ((z >> 1) as i64) ^ -((z & 1) as i64) }
    fn f64(&mut self) -> f64 { f64::from_bits(self.i64() as u64) }
    fn str(&mut self) -> String {
        let n = self.varint() as usize;
        let s = std::str::from_utf8(&self.b[self.pos..self.pos + n]).expect("utf8").to_string();
        self.pos += n;
        s
    }
}

struct Chunk { off: u64, len: u64, crc: u32 }
struct Table { f: File, names: Vec<String>, tys: Vec<Ty>, blocks: Vec<(usize, Vec<Chunk>)> }

fn skip_stats(r: &mut Rd, ty: Ty) {
    if r.u8() == 0 { return; }
    match ty {
        Ty::Int => { r.svarint(); r.svarint(); }
        Ty::Float => { r.f64(); r.f64(); }
        Ty::Str => { r.str(); r.str(); }
        Ty::Bool => { r.u8(); r.u8(); }
        Ty::Null => {}
    }
}

fn open(path: &str) -> Table {
    let mut f = File::open(path).expect("open");
    let size = f.metadata().unwrap().len();
    let mut head = vec![0u8; 12];
    f.read_exact(&mut head).unwrap();
    assert_eq!(&head[0..4], b"COLQ");
    let hlen = u32::from_le_bytes(head[8..12].try_into().unwrap()) as usize;
    let mut hb = vec![0u8; hlen + 4];
    f.read_exact(&mut hb).unwrap();
    assert_eq!(crc32(&hb[..hlen]), u32::from_le_bytes(hb[hlen..].try_into().unwrap()));
    let mut r = Rd { b: &hb[..hlen], pos: 0 };
    let _block_rows = r.varint();
    let ncols = r.varint() as usize;
    let mut names = vec![]; let mut tys = vec![];
    for _ in 0..ncols { names.push(r.str()); tys.push(ty_from(r.u8())); }
    f.seek(SeekFrom::Start(size - 16)).unwrap();
    let mut tail = vec![0u8; 16];
    f.read_exact(&mut tail).unwrap();
    let foot_off = i64::from_le_bytes(tail[0..8].try_into().unwrap()) as u64;
    let foot_crc = u32::from_le_bytes(tail[8..12].try_into().unwrap());
    f.seek(SeekFrom::Start(foot_off)).unwrap();
    let mut fb = vec![0u8; (size - 16 - foot_off) as usize];
    f.read_exact(&mut fb).unwrap();
    assert_eq!(crc32(&fb), foot_crc);
    let mut r = Rd { b: &fb, pos: 0 };
    r.varint();
    let nblocks = r.varint() as usize;
    r.varint();
    let mut blocks = vec![];
    for _ in 0..nblocks {
        let rows = r.varint() as usize;
        let mut chunks = vec![];
        for k in 0..ncols {
            let off = r.varint(); let len = r.varint(); r.u8(); r.varint();
            skip_stats(&mut r, tys[k]);
            let crc = r.u32();
            chunks.push(Chunk { off, len, crc });
        }
        blocks.push((rows, chunks));
    }
    Table { f, names, tys, blocks }
}

fn read_bits(r: &mut Rd, n: usize) -> Vec<bool> {
    let nb = (n + 7) / 8;
    let raw = &r.b[r.pos..r.pos + nb];
    r.pos += nb;
    (0..n).map(|i| (raw[i / 8] >> (i % 8)) & 1 == 1).collect()
}

fn spread<T: Clone>(vals: Vec<T>, valid: &[bool], fill: T) -> Vec<T> {
    if valid.is_empty() { return vals; }
    let mut out = Vec::with_capacity(valid.len());
    let mut j = 0;
    for &v in valid { if v { out.push(vals[j].clone()); j += 1; } else { out.push(fill.clone()); } }
    out
}

impl Table {
    fn col(&self, name: &str) -> usize { self.names.iter().position(|n| n == name).expect("column") }

    fn read_chunk(&mut self, b: usize, c: usize) -> Col {
        let (rows, ref chunks) = self.blocks[b];
        let ch = &chunks[c];
        let mut data = vec![0u8; ch.len as usize];
        self.f.seek(SeekFrom::Start(ch.off)).unwrap();
        self.f.read_exact(&mut data).unwrap();
        assert_eq!(crc32(&data), ch.crc, "checksum");
        let ty = self.tys[c];
        let mut r = Rd { b: &data, pos: 0 };
        let enc = r.u8();
        let n = r.varint() as usize;
        assert_eq!(n, rows);
        let nulls = r.varint() as usize;
        let mut col = Col::new(ty);
        col.n = n;
        if enc == 7 {
            col.nulls = vec![true; n];
            match ty { Ty::Float => col.flts = vec![0.0; n], Ty::Str => col.strs = vec![String::new(); n], _ => col.ints = vec![0; n] }
            return col;
        }
        let valid = if nulls > 0 { read_bits(&mut r, n) } else { vec![] };
        let nn = n - nulls;
        match enc {
            1 | 2 => {
                let mut vals = Vec::with_capacity(nn);
                let mut prev = 0i64;
                for j in 0..nn {
                    let z = r.svarint();
                    let x = if enc == 2 && j > 0 { prev.wrapping_add(z) } else { z };
                    vals.push(x); prev = x;
                }
                col.ints = spread(vals, &valid, 0);
            }
            3 => { let vals: Vec<f64> = (0..nn).map(|_| r.f64()).collect(); col.flts = spread(vals, &valid, 0.0); }
            4 => { let vals: Vec<String> = (0..nn).map(|_| r.str()).collect(); col.strs = spread(vals, &valid, String::new()); }
            5 => {
                let size = r.varint() as usize;
                let dict: Vec<String> = (0..size).map(|_| r.str()).collect();
                let vals: Vec<String> = (0..nn).map(|_| dict[r.varint() as usize].clone()).collect();
                col.strs = spread(vals, &valid, String::new());
            }
            _ => { let bits = read_bits(&mut r, nn); col.ints = spread(bits.iter().map(|&b| b as i64).collect(), &valid, 0); }
        }
        if nulls > 0 { col.nulls = valid.iter().map(|v| !v).collect(); }
        col
    }
}

// ------------------------------------------------------------------ output

fn fmt_float(x: f64) -> String {
    // the shortest round-trip digits, written as PG's Float.to_str writes them
    if x.is_nan() { return "NaN".into(); }
    if x.is_infinite() { return if x > 0.0 { "inf".into() } else { "-inf".into() }; }
    let e = format!("{:e}", x);
    let (mant, exp) = e.split_once('e').unwrap();
    let exp: i32 = exp.parse().unwrap();
    if exp < -4 || exp >= 16 {
        let m = if mant.contains('.') { mant.to_string() } else { mant.to_string() };
        return format!("{}e{}{:02}", m, if exp < 0 { '-' } else { '+' }, exp.abs());
    }
    let s = format!("{}", x);
    if s.contains('.') { s } else { format!("{}.0", s) }
}

fn quote(s: &str) -> String {
    if s.is_empty() || s.contains(|c| c == ',' || c == '"' || c == '\n' || c == '\r') {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else { s.to_string() }
}

fn cell(c: &Col, i: usize) -> String {
    if c.ty == Ty::Null || c.is_null(i) { return String::new(); }
    match c.ty {
        Ty::Int => c.ints[i].to_string(),
        Ty::Float => fmt_float(c.flts[i]),
        Ty::Bool => (if c.ints[i] != 0 { "true" } else { "false" }).into(),
        _ => quote(&c.strs[i]),
    }
}

// ------------------------------------------------------------------ group by

fn neumaier(s: f64, c: f64, x: f64) -> (f64, f64) {
    let t = s + x;
    let c2 = if s.abs() >= x.abs() { c + ((s - t) + x) } else { c + ((x - t) + s) };
    (t, c2)
}

fn groupby(path: &str) {
    let mut t = open(path);
    let (ku, kq, kp) = (t.col("user_id"), t.col("qty"), t.col("price"));
    let mut map: HashMap<i64, usize> = HashMap::new();
    let mut null_gid: Option<usize> = None;
    let mut keys = Col::new(Ty::Int);
    // count(*), sum(qty) (exact, i64 with overflow detection), avg(price) (Neumaier)
    let mut cnt: Vec<i64> = vec![];
    let mut qcnt: Vec<i64> = vec![];
    let mut qsum: Vec<i64> = vec![];
    let mut pcnt: Vec<i64> = vec![];
    let mut psum: Vec<f64> = vec![];
    let mut pcomp: Vec<f64> = vec![];
    for b in 0..t.blocks.len() {
        let u = t.read_chunk(b, ku);
        let q = t.read_chunk(b, kq);
        let p = t.read_chunk(b, kp);
        let n = u.n;
        let mut gids = Vec::with_capacity(n);
        for i in 0..n {
            let g = if u.is_null(i) {
                *null_gid.get_or_insert_with(|| { keys.push_from(&u, i); keys.n - 1 })
            } else {
                match map.get(&u.ints[i]) {
                    Some(&g) => g,
                    None => { keys.push_from(&u, i); let g = keys.n - 1; map.insert(u.ints[i], g); g }
                }
            };
            gids.push(g);
        }
        while cnt.len() < keys.n { cnt.push(0); qcnt.push(0); qsum.push(0); pcnt.push(0); psum.push(0.0); pcomp.push(0.0); }
        for &g in &gids { cnt[g] += 1; }
        for i in 0..n {
            if q.is_null(i) { continue; }
            let g = gids[i];
            qcnt[g] += 1;
            qsum[g] = qsum[g].checked_add(q.ints[i]).expect("integer overflow in sum()");
        }
        for i in 0..n {
            if p.is_null(i) { continue; }
            let g = gids[i];
            pcnt[g] += 1;
            let (s, c) = neumaier(psum[g], pcomp[g], p.flts[i]);
            psum[g] = s; pcomp[g] = c;
        }
    }
    let out = std::io::stdout();
    let mut w = BufWriter::with_capacity(1 << 16, out.lock());
    writeln!(w, "user_id,count(*),sum(qty),avg(price)").unwrap();
    for g in 0..keys.n {
        let s = if qcnt[g] == 0 { String::new() } else { qsum[g].to_string() };
        let a = if pcnt[g] == 0 { String::new() } else { fmt_float((psum[g] + pcomp[g]) / pcnt[g] as f64) };
        writeln!(w, "{},{},{},{}", cell(&keys, g), cnt[g], s, a).unwrap();
    }
}

// ------------------------------------------------------------------ filter

fn filter(path: &str) {
    let mut t = open(path);
    let (ki, kp, kq) = (t.col("id"), t.col("price"), t.col("qty"));
    let out = std::io::stdout();
    let mut w = BufWriter::with_capacity(1 << 16, out.lock());
    writeln!(w, "id,price").unwrap();
    for b in 0..t.blocks.len() {
        let p = t.read_chunk(b, kp);
        let q = t.read_chunk(b, kq);
        let id = t.read_chunk(b, ki);
        for i in 0..p.n {
            if !p.is_null(i) && p.flts[i] > 450.0 && !q.is_null(i) && q.ints[i] < 10 {
                writeln!(w, "{},{}", cell(&id, i), cell(&p, i)).unwrap();
            }
        }
    }
}

// ------------------------------------------------------------------ sort

#[derive(Clone, Copy)]
struct Key { col: usize, desc: bool, nulls_first: bool }

fn key_cmp(a: &Col, i: usize, b: &Col, j: usize, k: Key) -> Ordering {
    let (an, bn) = (a.is_null(i), b.is_null(j));
    if an || bn {
        if an && bn { return Ordering::Equal; }
        return if an == k.nulls_first { Ordering::Less } else { Ordering::Greater };
    }
    let c = match a.ty {
        Ty::Float => a.flts[i].total_cmp(&b.flts[j]),
        Ty::Str => a.strs[i].as_bytes().cmp(b.strs[j].as_bytes()),
        _ => a.ints[i].cmp(&b.ints[j]),
    };
    if k.desc { c.reverse() } else { c }
}

fn rows_cmp(a: &[Col], i: usize, b: &[Col], j: usize, keys: &[Key]) -> Ordering {
    for &k in keys {
        let c = key_cmp(&a[k.col], i, &b[k.col], j, k);
        if c != Ordering::Equal { return c; }
    }
    Ordering::Equal
}

fn gather(c: &Col, idx: &[usize]) -> Col {
    let mut o = Col::new(c.ty);
    match c.ty {
        Ty::Float => o.flts = idx.iter().map(|&i| c.flts[i]).collect(),
        Ty::Str => o.strs = idx.iter().map(|&i| c.strs[i].clone()).collect(),
        _ => o.ints = idx.iter().map(|&i| c.ints[i]).collect(),
    }
    if !c.nulls.is_empty() { o.nulls = idx.iter().map(|&i| c.nulls[i]).collect(); }
    o.n = idx.len();
    o
}

const PAGE_BYTES: usize = 65536;

fn put_varint(o: &mut Vec<u8>, mut v: u64) { while v >= 128 { o.push((v as u8 & 127) | 128); v >>= 7; } o.push(v as u8); }

fn encode_row(o: &mut Vec<u8>, cols: &[Col], i: usize) {
    for c in cols {
        if c.is_null(i) { o.push(0); continue; }
        o.push(1);
        match c.ty {
            Ty::Int => { let x = c.ints[i]; put_varint(o, ((x << 1) ^ (x >> 63)) as u64); }
            Ty::Float => o.extend_from_slice(&c.flts[i].to_bits().to_le_bytes()),
            Ty::Str => { put_varint(o, c.strs[i].len() as u64); o.extend_from_slice(c.strs[i].as_bytes()); }
            _ => o.push(c.ints[i] as u8),
        }
    }
}

struct Run { f: File, pages: Vec<(u64, usize)>, next: usize, cur: Vec<Col>, n: usize, pos: usize }

fn tmpfile(dir: &str, k: usize) -> (File, String) {
    let p = format!("{}/colq-rs-run-{}-{}", dir, std::process::id(), k);
    let f = std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(true).open(&p).unwrap();
    std::fs::remove_file(&p).unwrap();
    (f, p)
}

fn spill(buf: &mut Vec<Col>, tys: &[Ty], keys: &[Key], dir: &str, k: usize) -> Run {
    let n = buf[0].n;
    let mut idx: Vec<usize> = (0..n).collect();
    idx.sort_by(|&x, &y| rows_cmp(buf, x, buf, y, keys)); // stable merge sort, as PG's sort_by
    let sorted: Vec<Col> = buf.iter().map(|c| gather(c, &idx)).collect();
    *buf = tys.iter().map(|&t| Col::new(t)).collect();
    let (mut f, _) = tmpfile(dir, k);
    let mut pages = vec![];
    let mut o = Vec::with_capacity(PAGE_BYTES * 2);
    let mut off = 0u64;
    for i in 0..n {
        encode_row(&mut o, &sorted, i);
        if o.len() >= PAGE_BYTES || i + 1 == n {
            f.write_all(&o).unwrap();
            pages.push((off, o.len()));
            off += o.len() as u64;
            o.clear();
        }
    }
    Run { f, pages, next: 0, cur: vec![], n: 0, pos: 0 }
}

impl Run {
    fn advance(&mut self, tys: &[Ty]) -> bool {
        if self.next >= self.pages.len() { return false; }
        let (off, len) = self.pages[self.next];
        self.next += 1;
        let mut data = vec![0u8; len];
        self.f.seek(SeekFrom::Start(off)).unwrap();
        self.f.read_exact(&mut data).unwrap();
        let mut cols: Vec<Col> = tys.iter().map(|&t| Col::new(t)).collect();
        let mut r = Rd { b: &data, pos: 0 };
        let mut n = 0;
        while r.pos < data.len() {
            for (k, &t) in tys.iter().enumerate() {
                let c = &mut cols[k];
                if r.u8() == 0 {
                    match t { Ty::Float => c.flts.push(0.0), Ty::Str => c.strs.push(String::new()), _ => c.ints.push(0) }
                    if c.nulls.is_empty() { c.nulls = vec![false; c.n]; }
                    c.nulls.push(true);
                    c.n += 1;
                    continue;
                }
                match t {
                    Ty::Int => c.ints.push(r.svarint()),
                    Ty::Float => c.flts.push(r.f64()),
                    Ty::Str => c.strs.push(r.str()),
                    _ => c.ints.push(r.u8() as i64),
                }
                if !c.nulls.is_empty() { c.nulls.push(false); }
                c.n += 1;
            }
            n += 1;
        }
        self.cur = cols; self.n = n; self.pos = 0;
        n > 0
    }
}

/// Whether the current row of run a goes before that of run b (ties: lower run first).
fn less(runs: &[Run], a: usize, b: usize, keys: &[Key]) -> bool {
    let c = rows_cmp(&runs[a].cur, runs[a].pos, &runs[b].cur, runs[b].pos, keys);
    c == Ordering::Less || (c == Ordering::Equal && a < b)
}

/// The binary min-heap of run indices that colq's merger uses.
fn heap_push(heap: &mut Vec<usize>, runs: &[Run], r: usize, keys: &[Key]) {
    heap.push(r);
    let mut i = heap.len() - 1;
    while i > 0 {
        let p = (i - 1) / 2;
        if !less(runs, heap[i], heap[p], keys) { break; }
        heap.swap(i, p);
        i = p;
    }
}

fn sift_down(heap: &mut Vec<usize>, runs: &[Run], keys: &[Key]) {
    let n = heap.len();
    let mut i = 0;
    loop {
        let l = 2 * i + 1;
        if l >= n { break; }
        let r = l + 1;
        let c = if r < n && less(runs, heap[r], heap[l], keys) { r } else { l };
        if !less(runs, heap[c], heap[i], keys) { break; }
        heap.swap(i, c);
        i = c;
    }
}

fn sort(path: &str, budget: usize, dir: &str) {
    let mut t = open(path);
    let cols = [t.col("id"), t.col("score"), t.col("category")];
    let tys: Vec<Ty> = cols.iter().map(|&c| t.tys[c]).collect();
    let keys = [Key { col: 2, desc: false, nulls_first: true }, Key { col: 1, desc: true, nulls_first: false }];
    let mut buf: Vec<Col> = tys.iter().map(|&ty| Col::new(ty)).collect();
    let mut bytes = 0;
    let mut runs: Vec<Run> = vec![];
    let out = std::io::stdout();
    let mut w = BufWriter::with_capacity(1 << 16, out.lock());
    writeln!(w, "id,score,category").unwrap();
    for b in 0..t.blocks.len() {
        for (k, &c) in cols.iter().enumerate() {
            let col = t.read_chunk(b, c);
            bytes += col.mem_bytes();
            let dst = &mut buf[k];
            if !col.nulls.is_empty() && dst.nulls.is_empty() { dst.nulls = vec![false; dst.n]; }
            if !dst.nulls.is_empty() { if col.nulls.is_empty() { dst.nulls.extend(std::iter::repeat(false).take(col.n)); } else { dst.nulls.extend_from_slice(&col.nulls); } }
            dst.ints.extend_from_slice(&col.ints); dst.flts.extend_from_slice(&col.flts); dst.strs.extend(col.strs.into_iter());
            dst.n += col.n;
        }
        if bytes > budget { let k = runs.len(); runs.push(spill(&mut buf, &tys, &keys, dir, k)); bytes = 0; }
    }
    if runs.is_empty() {
        let n = buf[0].n;
        let mut idx: Vec<usize> = (0..n).collect();
        idx.sort_by(|&x, &y| rows_cmp(&buf, x, &buf, y, &keys));
        for &i in &idx { writeln!(w, "{},{},{}", cell(&buf[0], i), cell(&buf[1], i), cell(&buf[2], i)).unwrap(); }
        return;
    }
    if buf[0].n > 0 { let k = runs.len(); runs.push(spill(&mut buf, &tys, &keys, dir, k)); }
    eprintln!("sort: external, {} runs", runs.len());
    let mut heap: Vec<usize> = vec![];
    for i in 0..runs.len() {
        if runs[i].advance(&tys) { heap_push(&mut heap, &runs, i, &keys); }
    }
    while !heap.is_empty() {
        let r = heap[0];
        {
            let run = &runs[r];
            writeln!(w, "{},{},{}", cell(&run.cur[0], run.pos), cell(&run.cur[1], run.pos), cell(&run.cur[2], run.pos)).unwrap();
        }
        runs[r].pos += 1;
        if runs[r].pos >= runs[r].n && !runs[r].advance(&tys) {
            let last = heap.pop().unwrap();
            if !heap.is_empty() { heap[0] = last; }
        }
        if !heap.is_empty() { sift_down(&mut heap, &runs, &keys); }
    }
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    match a.get(1).map(|s| s.as_str()) {
        Some("groupby") => groupby(&a[2]),
        Some("filter") => filter(&a[2]),
        Some("sort") => sort(&a[2], a[3].parse().unwrap(), &a[4]),
        _ => { eprintln!("usage: colq_rs groupby|filter FILE | sort FILE BUDGET_BYTES TMPDIR"); std::process::exit(2); }
    }
}
