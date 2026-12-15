//! Packages: the `pg.toml` manifest, dependency resolution (path and git),
//! the `pg.lock` lockfile with content hashes, and capability grants.
//!
//! A dependency gets no capabilities unless the manifest grants them:
//! `allow = ["fs", "net", "clock", "rand", "env", "console", "proc"]` each let it use one
//! capability type, `"io"` grants all of them (and `Io` itself), and `"unsafe"`
//! lets it declare `unsafe extern` functions. Everything else is pure code.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::process::Command;

pub const MANIFEST: &str = "pg.toml";
pub const LOCKFILE: &str = "pg.lock";

// ------------------------------------------------------------------ a small TOML subset

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Str(String),
    Int(i64),
    Bool(bool),
    Array(Vec<Value>),
    Table(BTreeMap<String, Value>),
}

impl Value {
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::Str(s) => Some(s),
            _ => None,
        }
    }
}

/// Parse the TOML subset used by `pg.toml` and `pg.lock`: `[section]` and
/// `[[array]]` headers, `key = value` with strings, integers, booleans,
/// arrays and inline tables, and `#` comments.
pub fn parse_toml(src: &str) -> Result<BTreeMap<String, Value>, String> {
    let mut root: BTreeMap<String, Value> = BTreeMap::new();
    let mut path: Vec<String> = vec![];
    let mut array_header = false;
    for (ln, raw) in src.lines().enumerate() {
        let line = strip_comment(raw).trim().to_string();
        if line.is_empty() {
            continue;
        }
        let at = |m: &str| format!("line {}: {}", ln + 1, m);
        if let Some(h) = line.strip_prefix("[[").and_then(|l| l.strip_suffix("]]")) {
            path = h.split('.').map(|s| s.trim().to_string()).collect();
            array_header = true;
            let (last, parent) = path.split_last().unwrap();
            let t = table_at(&mut root, parent).map_err(|e| at(&e))?;
            let arr = t
                .entry(last.clone())
                .or_insert_with(|| Value::Array(vec![]));
            match arr {
                Value::Array(a) => a.push(Value::Table(BTreeMap::new())),
                _ => return Err(at("not an array of tables")),
            }
            continue;
        }
        if let Some(h) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            path = h.split('.').map(|s| s.trim().to_string()).collect();
            array_header = false;
            table_at(&mut root, &path).map_err(|e| at(&e))?;
            continue;
        }
        let (k, v) = line
            .split_once('=')
            .ok_or_else(|| at("expected `key = value`"))?;
        let key = unquote_key(k.trim());
        let mut p = Parser {
            s: v.trim().as_bytes(),
            i: 0,
        };
        let val = p.value().map_err(|e| at(&e))?;
        p.ws();
        if p.i != p.s.len() {
            return Err(at("unexpected text after value"));
        }
        let t = if array_header {
            let (last, parent) = path.split_last().unwrap();
            match table_at(&mut root, parent)
                .map_err(|e| at(&e))?
                .get_mut(last)
            {
                Some(Value::Array(a)) => match a.last_mut() {
                    Some(Value::Table(t)) => t,
                    _ => return Err(at("bad array of tables")),
                },
                _ => return Err(at("bad array of tables")),
            }
        } else {
            table_at(&mut root, &path).map_err(|e| at(&e))?
        };
        if t.insert(key.clone(), val).is_some() {
            return Err(at(&format!("duplicate key `{}`", key)));
        }
    }
    Ok(root)
}

fn strip_comment(l: &str) -> &str {
    let mut in_str = false;
    for (i, c) in l.char_indices() {
        match c {
            '"' => in_str = !in_str,
            '#' if !in_str => return &l[..i],
            _ => {}
        }
    }
    l
}

fn unquote_key(k: &str) -> String {
    k.trim_matches('"').to_string()
}

fn table_at<'a>(
    root: &'a mut BTreeMap<String, Value>,
    path: &[String],
) -> Result<&'a mut BTreeMap<String, Value>, String> {
    let mut t = root;
    for seg in path {
        let e = t
            .entry(seg.clone())
            .or_insert_with(|| Value::Table(BTreeMap::new()));
        t = match e {
            Value::Table(x) => x,
            Value::Array(a) => match a.last_mut() {
                Some(Value::Table(x)) => x,
                _ => return Err(format!("`{}` is not a table", seg)),
            },
            _ => return Err(format!("`{}` is not a table", seg)),
        };
    }
    Ok(t)
}

struct Parser<'a> {
    s: &'a [u8],
    i: usize,
}

impl Parser<'_> {
    fn ws(&mut self) {
        while self.i < self.s.len() && (self.s[self.i] as char).is_whitespace() {
            self.i += 1;
        }
    }
    fn value(&mut self) -> Result<Value, String> {
        self.ws();
        match self.s.get(self.i) {
            Some(b'"') => {
                self.i += 1;
                let mut out = String::new();
                while let Some(&c) = self.s.get(self.i) {
                    self.i += 1;
                    match c {
                        b'"' => return Ok(Value::Str(out)),
                        b'\\' => {
                            let e = self.s.get(self.i).copied().ok_or("unterminated string")?;
                            self.i += 1;
                            out.push(match e {
                                b'n' => '\n',
                                b't' => '\t',
                                b'"' => '"',
                                b'\\' => '\\',
                                _ => return Err("unknown escape".into()),
                            });
                        }
                        _ => {
                            // keep UTF-8 sequences intact
                            let start = self.i - 1;
                            let mut end = self.i;
                            while end < self.s.len() && (self.s[end] & 0xC0) == 0x80 {
                                end += 1;
                            }
                            out.push_str(
                                std::str::from_utf8(&self.s[start..end])
                                    .map_err(|_| "bad UTF-8")?,
                            );
                            self.i = end;
                        }
                    }
                }
                Err("unterminated string".into())
            }
            Some(b'[') => {
                self.i += 1;
                let mut items = vec![];
                loop {
                    self.ws();
                    if self.s.get(self.i) == Some(&b']') {
                        self.i += 1;
                        return Ok(Value::Array(items));
                    }
                    items.push(self.value()?);
                    self.ws();
                    match self.s.get(self.i) {
                        Some(b',') => self.i += 1,
                        Some(b']') => {}
                        _ => return Err("expected `,` or `]`".into()),
                    }
                }
            }
            Some(b'{') => {
                self.i += 1;
                let mut t = BTreeMap::new();
                loop {
                    self.ws();
                    if self.s.get(self.i) == Some(&b'}') {
                        self.i += 1;
                        return Ok(Value::Table(t));
                    }
                    let start = self.i;
                    while self.i < self.s.len() && self.s[self.i] != b'=' {
                        self.i += 1;
                    }
                    let k =
                        unquote_key(std::str::from_utf8(&self.s[start..self.i]).unwrap().trim());
                    if self.i >= self.s.len() {
                        return Err("expected `=` in inline table".into());
                    }
                    self.i += 1;
                    let v = self.value()?;
                    t.insert(k, v);
                    self.ws();
                    match self.s.get(self.i) {
                        Some(b',') => self.i += 1,
                        Some(b'}') => {}
                        _ => return Err("expected `,` or `}`".into()),
                    }
                }
            }
            Some(_) => {
                let start = self.i;
                while self.i < self.s.len()
                    && !matches!(self.s[self.i], b',' | b']' | b'}')
                    && !(self.s[self.i] as char).is_whitespace()
                {
                    self.i += 1;
                }
                let w = std::str::from_utf8(&self.s[start..self.i]).unwrap();
                match w {
                    "true" => Ok(Value::Bool(true)),
                    "false" => Ok(Value::Bool(false)),
                    _ => w
                        .replace('_', "")
                        .parse::<i64>()
                        .map(Value::Int)
                        .map_err(|_| format!("invalid value `{}`", w)),
                }
            }
            None => Err("missing value".into()),
        }
    }
}

fn toml_str(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

// ------------------------------------------------------------------ SHA-256

pub fn sha256(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let mut msg = data.to_vec();
    let bitlen = (data.len() as u64).wrapping_mul(8);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bitlen.to_be_bytes());
    for chunk in msg.chunks(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[4 * i],
                chunk[4 * i + 1],
                chunk[4 * i + 2],
                chunk[4 * i + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ (!e & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (x, y) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *x = x.wrapping_add(y);
        }
    }
    h.iter().map(|x| format!("{:08x}", x)).collect()
}

/// Hash of every `.pg` file under `dir` (paths and contents, in sorted order).
pub fn tree_hash(dir: &Path) -> String {
    let mut files = vec![];
    collect_pg(dir, dir, &mut files);
    files.sort();
    let mut buf = Vec::new();
    for rel in files {
        let data = std::fs::read(dir.join(&rel)).unwrap_or_default();
        buf.extend_from_slice(rel.as_bytes());
        buf.push(0);
        buf.extend_from_slice(sha256(&data).as_bytes());
        buf.push(b'\n');
    }
    sha256(&buf)
}

fn collect_pg(root: &Path, dir: &Path, out: &mut Vec<String>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let p = e.path();
        let name = e.file_name().to_string_lossy().to_string();
        if name.starts_with('.') {
            continue;
        }
        if p.is_dir() {
            collect_pg(root, &p, out);
        } else if name.ends_with(".pg") || name == MANIFEST {
            out.push(
                p.strip_prefix(root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/"),
            );
        }
    }
}

// ------------------------------------------------------------------ manifests

#[derive(Clone, Debug)]
pub enum Source {
    Path(PathBuf),
    Git {
        url: String,
        rev: Option<String>,
        /// the package's directory inside the repository (`dir = "packages/sqlite"`)
        dir: Option<String>,
    },
    /// a signed release from a registry (a local directory or a git URL)
    Registry {
        url: String,
        req: String,
        key: Option<String>,
    },
}

#[derive(Clone, Debug)]
pub struct DepSpec {
    pub name: String,
    pub source: Source,
    pub allow: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct Manifest {
    pub name: String,
    pub version: String,
    /// entry file of an application (`src/main.pg`)
    pub entry: String,
    pub deps: Vec<DepSpec>,
    /// native C sources/objects linked into programs that use the package
    pub link: Vec<String>,
    /// system libraries linked into programs that use the package (`"sqlite3"` -> `-lsqlite3`)
    pub libs: Vec<String>,
}

pub const CAPABILITIES: [&str; 9] = [
    "io", "fs", "net", "clock", "rand", "env", "console", "proc", "unsafe",
];
/// The capabilities that `io` stands for.
pub const FINE_CAPS: [&str; 7] = ["fs", "net", "clock", "rand", "env", "console", "proc"];

/// Whether a grant list includes capability `c` (`io` includes every fine capability).
pub fn holds(allow: &[String], c: &str) -> bool {
    allow.iter().any(|a| a == c) || (FINE_CAPS.contains(&c) && allow.iter().any(|a| a == "io"))
}

/// What a package holding `parent` can pass on of the grants `req`: grants only shrink,
/// and a request for `io` from a parent without it becomes the parent's fine capabilities.
pub fn attenuate(req: &[String], parent: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut add = |c: &str| {
        if !out.iter().any(|o| o == c) {
            out.push(c.to_string());
        }
    };
    for c in req {
        if holds(parent, c) {
            add(c);
        } else if c == "io" {
            for f in FINE_CAPS {
                if holds(parent, f) {
                    add(f);
                }
            }
        }
    }
    out
}

pub fn read_manifest(dir: &Path) -> Result<Manifest, String> {
    let path = dir.join(MANIFEST);
    let src = std::fs::read_to_string(&path)
        .map_err(|e| format!("cannot read {}: {}", path.display(), e))?;
    let t = parse_toml(&src).map_err(|e| format!("{}: {}", path.display(), e))?;
    let pkg = match t.get("package") {
        Some(Value::Table(p)) => p,
        _ => return Err(format!("{}: missing [package] section", path.display())),
    };
    let name = pkg
        .get("name")
        .and_then(|v| v.as_str())
        .ok_or_else(|| format!("{}: [package] needs `name`", path.display()))?;
    if !valid_name(name) {
        return Err(format!(
            "{}: package name `{}` must be lowercase letters, digits and `_`",
            path.display(),
            name
        ));
    }
    let version = pkg
        .get("version")
        .and_then(|v| v.as_str())
        .unwrap_or("0.1.0")
        .to_string();
    let entry = pkg
        .get("entry")
        .and_then(|v| v.as_str())
        .unwrap_or("src/main.pg")
        .to_string();
    let mut link = vec![];
    if let Some(Value::Array(a)) = pkg.get("link") {
        for v in a {
            match v.as_str() {
                Some(f) if !f.starts_with('-') && !f.contains("..") => link.push(f.to_string()),
                _ => {
                    return Err(format!(
                        "{}: `link` entries must be paths inside the package (e.g. \"native/lib.c\")",
                        path.display()
                    ));
                }
            }
        }
    }
    let mut libs = vec![];
    if let Some(Value::Array(a)) = pkg.get("libs") {
        for v in a {
            match v.as_str() {
                Some(l) if valid_lib(l) => libs.push(l.to_string()),
                _ => {
                    return Err(format!(
                        "{}: `libs` entries are system library names, as in `-l` (e.g. \"sqlite3\", \"z\")",
                        path.display()
                    ));
                }
            }
        }
    }
    let default_registry = match t.get("registry") {
        Some(Value::Table(r)) => r
            .get("default")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string()),
        _ => None,
    };
    let mut deps = vec![];
    if let Some(Value::Table(ds)) = t.get("dependencies") {
        for (dname, v) in ds {
            if !valid_name(dname) {
                return Err(format!(
                    "{}: dependency name `{}` must be lowercase letters, digits and `_`",
                    path.display(),
                    dname
                ));
            }
            let Value::Table(spec) = v else {
                return Err(format!(
                    "{}: dependency `{}` must be a table like {{ path = \"...\" }}",
                    path.display(),
                    dname
                ));
            };
            let source = if let Some(req) = spec.get("version").and_then(|v| v.as_str()) {
                let reg = spec
                    .get("registry")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string())
                    .or_else(|| default_registry.clone())
                    .ok_or_else(|| {
                        format!(
                            "{}: dependency `{}` has a version but no registry (add `registry = \"...\"` or a [registry] default)",
                            path.display(),
                            dname
                        )
                    })?;
                let url = if crate::registry::is_remote(&reg) {
                    reg
                } else {
                    dir.join(&reg).to_string_lossy().to_string()
                };
                Source::Registry {
                    url,
                    req: req.to_string(),
                    key: spec
                        .get("key")
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string()),
                }
            } else if let Some(p) = spec.get("path").and_then(|v| v.as_str()) {
                Source::Path(dir.join(p))
            } else if let Some(u) = spec.get("git").and_then(|v| v.as_str()) {
                let sub = spec
                    .get("dir")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string());
                if let Some(d) = &sub
                    && !valid_subdir(d)
                {
                    return Err(format!(
                        "{}: dependency `{}`: `dir` must be a relative path inside the repository (no `..`)",
                        path.display(),
                        dname
                    ));
                }
                Source::Git {
                    url: u.to_string(),
                    rev: spec
                        .get("rev")
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string()),
                    dir: sub,
                }
            } else {
                return Err(format!(
                    "{}: dependency `{}` needs `path`, `git` or `version`",
                    path.display(),
                    dname
                ));
            };
            let mut allow = vec![];
            if let Some(Value::Array(a)) = spec.get("allow") {
                for c in a {
                    let c = c.as_str().unwrap_or("");
                    if !CAPABILITIES.contains(&c) {
                        return Err(format!(
                            "{}: unknown capability `{}` (known: io, fs, net, clock, rand, env, console, unsafe)",
                            path.display(),
                            c
                        ));
                    }
                    allow.push(c.to_string());
                }
            }
            deps.push(DepSpec {
                name: dname.clone(),
                source,
                allow,
            });
        }
    }
    Ok(Manifest {
        name: name.to_string(),
        version,
        entry,
        deps,
        link,
        libs,
    })
}

/// A package of the first-party index (`packages/index.toml`, built into the compiler).
pub struct IndexEntry {
    pub name: String,
    pub description: String,
    pub repo: String,
    pub dir: String,
    pub allow: Vec<String>,
    /// the system library it needs installed, if any
    pub system: String,
}

const INDEX: &str = include_str!("../packages/index.toml");

/// The first-party packages, by name. `PG_INDEX` names another index file to read instead.
pub fn index() -> Vec<IndexEntry> {
    let src = std::env::var("PG_INDEX")
        .ok()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .unwrap_or_else(|| INDEX.to_string());
    let Ok(t) = parse_toml(&src) else {
        return vec![];
    };
    let repo = t
        .get("repo")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let mut out = vec![];
    for (name, v) in &t {
        let Value::Table(e) = v else { continue };
        let s = |k: &str| e.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
        let allow = match e.get("allow") {
            Some(Value::Array(a)) => a
                .iter()
                .filter_map(|x| x.as_str())
                .map(|x| x.to_string())
                .collect(),
            _ => vec![],
        };
        out.push(IndexEntry {
            name: name.clone(),
            description: s("description"),
            repo: if s("repo").is_empty() {
                repo.clone()
            } else {
                s("repo")
            },
            dir: if s("dir").is_empty() {
                format!("packages/{}", name)
            } else {
                s("dir")
            },
            allow,
            system: s("system"),
        });
    }
    out
}

/// A package directory inside a git repository: relative, without `..` or `\\`.
fn valid_subdir(d: &str) -> bool {
    !d.is_empty()
        && !d.starts_with('/')
        && !d.contains('\\')
        && !d.contains(':')
        && d.split('/').all(|c| !c.is_empty() && c != "..")
}

/// A library name as `cc -l` takes it: no flags, paths or shell characters.
fn valid_lib(l: &str) -> bool {
    !l.is_empty()
        && !l.starts_with('-')
        && l.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '+' | '-'))
}

fn valid_name(n: &str) -> bool {
    !n.is_empty()
        && n.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
        && !n.starts_with(|c: char| c.is_ascii_digit())
        && n != "main"
        && n != "std"
}

/// Find the directory holding `pg.toml`, starting at `start` and walking up.
pub fn find_root(start: &Path) -> Option<PathBuf> {
    let mut d = std::fs::canonicalize(start).ok()?;
    loop {
        if d.join(MANIFEST).is_file() {
            return Some(d);
        }
        if !d.pop() {
            return None;
        }
    }
}

// ------------------------------------------------------------------ resolution

#[derive(Clone, Debug)]
pub struct Package {
    pub name: String,
    pub version: String,
    /// directory that `import` paths are relative to (`<package>/src`)
    pub src: PathBuf,
    /// capabilities granted by the depending package; the root package has all
    pub allow: Vec<String>,
    /// dependency name -> index into `Resolved::packages`
    pub deps: HashMap<String, usize>,
    pub is_root: bool,
    /// native files from the manifest's `link`, as absolute paths
    pub link: Vec<PathBuf>,
    /// system libraries from the manifest's `libs`
    pub libs: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct Resolved {
    #[allow(dead_code)]
    pub root: PathBuf,
    pub entry: PathBuf,
    pub packages: Vec<Package>,
}

#[derive(Clone, Debug, Default)]
struct LockEntry {
    source: String,
    commit: String,
    checksum: String,
    /// registry packages: the release and the pinned owner key
    version: String,
    key: String,
}

fn read_lock(root: &Path) -> BTreeMap<String, LockEntry> {
    let mut out = BTreeMap::new();
    let Ok(src) = std::fs::read_to_string(root.join(LOCKFILE)) else {
        return out;
    };
    let Ok(t) = parse_toml(&src) else { return out };
    if let Some(Value::Array(ps)) = t.get("package") {
        for p in ps {
            if let Value::Table(p) = p {
                let g = |k: &str| p.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
                out.insert(
                    g("name"),
                    LockEntry {
                        source: g("source"),
                        commit: g("commit"),
                        checksum: g("checksum"),
                        version: g("version"),
                        key: g("key"),
                    },
                );
            }
        }
    }
    out
}

fn write_lock(root: &Path, entries: &BTreeMap<String, LockEntry>) -> Result<(), String> {
    let mut s =
        String::from("# Generated by `pg fetch`. Commit this file: it pins every dependency.\n");
    for (name, e) in entries {
        s.push_str(&format!(
            "\n[[package]]\nname = {}\nsource = {}\n",
            toml_str(name),
            toml_str(&e.source)
        ));
        if !e.version.is_empty() {
            s.push_str(&format!("version = {}\n", toml_str(&e.version)));
        }
        if !e.commit.is_empty() {
            s.push_str(&format!("commit = {}\n", toml_str(&e.commit)));
        }
        if !e.key.is_empty() {
            s.push_str(&format!("key = {}\n", toml_str(&e.key)));
        }
        s.push_str(&format!("checksum = {}\n", toml_str(&e.checksum)));
    }
    std::fs::write(root.join(LOCKFILE), s).map_err(|e| format!("cannot write {}: {}", LOCKFILE, e))
}

/// `to` relative to `from` (both absolute), with `/` separators.
fn relative(from: &Path, to: &Path) -> String {
    let from = std::fs::canonicalize(from).unwrap_or(from.to_path_buf());
    let a: Vec<_> = from.components().collect();
    let b: Vec<_> = to.components().collect();
    let common = a.iter().zip(b.iter()).take_while(|(x, y)| x == y).count();
    let mut parts: Vec<String> = vec!["..".into(); a.len() - common];
    parts.extend(
        b[common..]
            .iter()
            .map(|c| c.as_os_str().to_string_lossy().to_string()),
    );
    if parts.is_empty() {
        ".".into()
    } else {
        parts.join("/")
    }
}

fn git(args: &[&str], dir: Option<&Path>) -> Result<String, String> {
    let mut c = Command::new("git");
    if let Some(d) = dir {
        c.arg("-C").arg(d);
    }
    let out = c
        .args(args)
        .output()
        .map_err(|e| format!("cannot run git: {}", e))?;
    if !out.status.success() {
        return Err(format!(
            "git {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// Resolve the dependency graph of the project at `root`.
/// `update`: ignore the lockfile's pinned commits and take the newest matching revision.
/// `write`: write `pg.lock` (otherwise a missing or stale lock entry is an error only with `frozen`).
pub fn resolve(root: &Path, update: bool, frozen: bool) -> Result<Resolved, String> {
    let m = read_manifest(root)?;
    let lock = if update {
        BTreeMap::new()
    } else {
        read_lock(root)
    };
    // owner keys stay pinned across `pg update`: only versions are re-resolved
    let pinned = read_lock(root);
    let mut new_lock: BTreeMap<String, LockEntry> = BTreeMap::new();
    let mut packages = vec![Package {
        name: m.name.clone(),
        version: m.version.clone(),
        src: root.join("src"),
        allow: CAPABILITIES.iter().map(|s| s.to_string()).collect(),
        deps: HashMap::new(),
        is_root: true,
        link: m.link.iter().map(|f| root.join(f)).collect(),
        libs: m.libs.clone(),
    }];
    let mut by_name: HashMap<String, (usize, String)> = HashMap::new();
    // breadth-first over manifests
    let mut queue: Vec<(usize, PathBuf, Manifest)> = vec![(0, root.to_path_buf(), m.clone())];
    while let Some((pi, dir, man)) = queue.pop() {
        for d in &man.deps {
            let mut reg_info: Option<(String, String, String)> = None;
            let (pkg_dir, source_id, commit) = match &d.source {
                Source::Registry { url, req, key } => {
                    let src = if crate::registry::is_remote(url) {
                        format!("registry+{}", url)
                    } else {
                        let abs = std::fs::canonicalize(url).unwrap_or_else(|_| PathBuf::from(url));
                        format!("registry+{}", relative(root, &abs))
                    };
                    let locked = lock.get(&d.name).filter(|e| e.source == src);
                    let f = crate::registry::fetch(
                        root,
                        url,
                        &d.name,
                        req,
                        key.as_deref(),
                        locked.map(|e| (e.version.as_str(), e.checksum.as_str())),
                        pinned
                            .get(&d.name)
                            .filter(|e| e.source == src)
                            .map(|e| e.key.as_str()),
                        update,
                        frozen,
                    )
                    .map_err(|e| format!("dependency `{}`: {}", d.name, e))?;
                    reg_info = Some((f.version.clone(), f.checksum.clone(), f.key.clone()));
                    (f.dir, format!("{}#{}", src, f.version), String::new())
                }
                Source::Path(p) => {
                    let p = std::fs::canonicalize(p)
                        .map_err(|e| format!("dependency `{}`: {}: {}", d.name, p.display(), e))?;
                    (
                        p.clone(),
                        format!("path+{}", relative(root, &p)),
                        String::new(),
                    )
                }
                Source::Git { url, rev, dir: sub } => {
                    let dest = root.join(".pg").join("deps").join(&d.name);
                    let src_id = match sub {
                        Some(sd) => format!("git+{}?dir={}", url, sd),
                        None => format!("git+{}", url),
                    };
                    let pinned = lock
                        .get(&d.name)
                        .filter(|e| e.source == src_id)
                        .map(|e| e.commit.clone());
                    if frozen && pinned.is_none() {
                        return Err(format!(
                            "dependency `{}` is not in {}; run `pg fetch`",
                            d.name, LOCKFILE
                        ));
                    }
                    if !dest.join(".git").exists() {
                        std::fs::create_dir_all(dest.parent().unwrap())
                            .map_err(|e| e.to_string())?;
                        eprintln!("    fetching {} from {}", d.name, url);
                        // a package in a subdirectory: fetch only that directory's files
                        // (a partial, sparse clone), or the whole repository if git
                        // cannot do that
                        let sparse = sub.as_ref().is_some_and(|sd| {
                            git(
                                &[
                                    "clone",
                                    "--quiet",
                                    "--filter=blob:none",
                                    "--no-checkout",
                                    url,
                                    &dest.to_string_lossy(),
                                ],
                                None,
                            )
                            .is_ok()
                                && git(
                                    &["sparse-checkout", "set", "--no-cone", &format!("/{}/", sd)],
                                    Some(&dest),
                                )
                                .is_ok()
                        });
                        if !sparse {
                            let _ = std::fs::remove_dir_all(&dest);
                            git(&["clone", "--quiet", url, &dest.to_string_lossy()], None)?;
                        }
                    }
                    let target = match (&pinned, rev) {
                        (Some(c), _) => c.clone(),
                        (None, Some(r)) => {
                            let _ = git(&["fetch", "--quiet", "--tags", "origin"], Some(&dest));
                            r.clone()
                        }
                        (None, None) => {
                            let _ = git(&["fetch", "--quiet", "origin"], Some(&dest));
                            "origin/HEAD".to_string()
                        }
                    };
                    if git(&["checkout", "--quiet", "--detach", &target], Some(&dest)).is_err() {
                        let _ = git(&["fetch", "--quiet", "--tags", "origin"], Some(&dest));
                        git(&["checkout", "--quiet", "--detach", &target], Some(&dest)).map_err(
                            |e| {
                                format!(
                                    "dependency `{}`: cannot check out `{}`: {}",
                                    d.name, target, e
                                )
                            },
                        )?;
                    }
                    let commit = git(&["rev-parse", "HEAD"], Some(&dest))?;
                    let pkg = match sub {
                        Some(sd) => dest.join(sd),
                        None => dest,
                    };
                    (pkg, src_id, commit)
                }
            };
            if let Some((idx, src)) = by_name.get(&d.name) {
                if *src != source_id {
                    return Err(format!(
                        "two different packages are both named `{}` ({} and {})",
                        d.name, src, source_id
                    ));
                }
                let idx = *idx;
                packages[pi].deps.insert(d.name.clone(), idx);
                // a package can only pass on capabilities it holds itself
                let granted = attenuate(&d.allow, &packages[pi].allow);
                for c in granted {
                    if !packages[idx].allow.contains(&c) {
                        packages[idx].allow.push(c);
                    }
                }
                continue;
            }
            let dm =
                read_manifest(&pkg_dir).map_err(|e| format!("dependency `{}`: {}", d.name, e))?;
            if dm.name != d.name {
                return Err(format!(
                    "dependency `{}` points at a package named `{}`",
                    d.name, dm.name
                ));
            }
            if let Some((version, checksum, key)) = reg_info {
                new_lock.insert(
                    d.name.clone(),
                    LockEntry {
                        source: source_id
                            .rsplit_once('#')
                            .map(|x| x.0.to_string())
                            .unwrap_or_default(),
                        commit: String::new(),
                        checksum,
                        version,
                        key,
                    },
                );
            }
            let checksum = tree_hash(&pkg_dir);
            if let Some(e) = lock
                .get(&d.name)
                .filter(|_| !source_id.starts_with("registry+"))
            {
                // path dependencies are edited in place; git dependencies must match their pin
                if e.source == source_id
                    && !commit.is_empty()
                    && e.commit == commit
                    && !e.checksum.is_empty()
                    && e.checksum != checksum
                {
                    return Err(format!(
                        "dependency `{}` does not match {}: its contents changed (expected checksum {}, found {})\n  = help: if the change is intended, run `pg update`",
                        d.name,
                        LOCKFILE,
                        &e.checksum[..12.min(e.checksum.len())],
                        &checksum[..12]
                    ));
                }
            }
            if !source_id.starts_with("registry+") {
                new_lock.insert(
                    d.name.clone(),
                    LockEntry {
                        source: source_id.clone(),
                        commit,
                        checksum,
                        ..Default::default()
                    },
                );
            }
            let idx = packages.len();
            packages.push(Package {
                name: d.name.clone(),
                version: dm.version.clone(),
                src: pkg_dir.join("src"),
                allow: attenuate(&d.allow, &packages[pi].allow),
                deps: HashMap::new(),
                is_root: false,
                link: dm.link.iter().map(|f| pkg_dir.join(f)).collect(),
                libs: dm.libs.clone(),
            });
            by_name.insert(d.name.clone(), (idx, source_id));
            packages[pi].deps.insert(d.name.clone(), idx);
            queue.push((idx, pkg_dir, dm));
            let _ = &dir;
        }
    }
    let stale = new_lock.iter().any(|(k, v)| {
        lock.get(k).is_none_or(|e| {
            e.checksum != v.checksum || e.commit != v.commit || e.source != v.source
        })
    }) || lock.len() != new_lock.len();
    if stale {
        if frozen {
            return Err(format!("{} is out of date; run `pg fetch`", LOCKFILE));
        }
        write_lock(root, &new_lock)?;
    }
    Ok(Resolved {
        root: root.to_path_buf(),
        entry: root.join(&m.entry),
        packages,
    })
}

// ------------------------------------------------------------------ commands

pub fn new_project(name: &str, lib: bool) -> Result<(), String> {
    let dir = Path::new(name);
    let pname = dir
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default()
        .replace('-', "_");
    if !valid_name(&pname) {
        return Err(format!(
            "`{}` is not a valid package name (lowercase letters, digits, `_`)",
            pname
        ));
    }
    if dir.exists() {
        return Err(format!("`{}` already exists", name));
    }
    std::fs::create_dir_all(dir.join("src")).map_err(|e| e.to_string())?;
    let entry = if lib { "src/lib.pg" } else { "src/main.pg" };
    std::fs::write(
        dir.join(MANIFEST),
        format!(
            "[package]\nname = {}\nversion = \"0.1.0\"\nentry = {}\n\n[dependencies]\n# geometry = {{ path = \"../geometry\" }}\n# json = {{ git = \"https://example.com/json.git\", rev = \"v1.0.0\" }}\n# logger = {{ path = \"../logger\", allow = [\"io\"] }}\n",
            toml_str(&pname),
            toml_str(entry)
        ),
    )
    .map_err(|e| e.to_string())?;
    let src = if lib {
        "/// Add two numbers.\npub fn add(a: Int, b: Int) -> Int {\n    a + b\n}\n\ntest \"add\" {\n    assert(add(2, 2) == 4)\n}\n".to_string()
    } else {
        "fn main(io: Io) {\n    io.println(\"Hello from PG!\")\n}\n".to_string()
    };
    std::fs::write(dir.join(entry), src).map_err(|e| e.to_string())?;
    std::fs::write(dir.join(".gitignore"), "/.pg\n").map_err(|e| e.to_string())?;
    Ok(())
}

/// `pg add NAME (--path P | --git URL [--rev R] [--dir D]) [--allow io,unsafe]`
pub fn add_dependency(
    root: &Path,
    name: &str,
    spec: &[(String, String)],
    allow: &[String],
) -> Result<(), String> {
    if !valid_name(name) {
        return Err(format!("`{}` is not a valid package name", name));
    }
    for c in allow {
        if !CAPABILITIES.contains(&c.as_str()) {
            return Err(format!(
                "unknown capability `{}` (known: io, fs, net, clock, rand, env, console, unsafe)",
                c
            ));
        }
    }
    let path = root.join(MANIFEST);
    let src = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
    let m = read_manifest(root)?;
    if m.deps.iter().any(|d| d.name == name) {
        return Err(format!("`{}` is already a dependency", name));
    }
    let mut fields: Vec<String> = spec
        .iter()
        .map(|(k, v)| format!("{} = {}", k, toml_str(v)))
        .collect();
    if !allow.is_empty() {
        fields.push(format!(
            "allow = [{}]",
            allow
                .iter()
                .map(|a| toml_str(a))
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    let line = format!("{} = {{ {} }}\n", name, fields.join(", "));
    let new_src = if let Some(pos) = src.find("[dependencies]") {
        let after = pos + "[dependencies]".len();
        let insert_at = src[after..]
            .find("\n[")
            .map(|i| after + i + 1)
            .unwrap_or(src.len());
        let mut s = src.clone();
        if !s[..insert_at].ends_with('\n') {
            s.insert(insert_at, '\n');
            s.insert_str(insert_at + 1, &line);
        } else {
            s.insert_str(insert_at, &line);
        }
        s
    } else {
        format!("{}\n[dependencies]\n{}", src.trim_end(), line)
    };
    std::fs::write(&path, new_src).map_err(|e| e.to_string())?;
    // the new manifest must still parse; if not, the old one is put back
    read_manifest(root).map(|_| ()).inspect_err(|_| {
        let _ = std::fs::write(&path, &src);
    })
}
