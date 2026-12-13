//! A package registry with signed releases.
//!
//! A registry is a directory, either local or a git repository that `pg` clones:
//!
//! ```text
//! index/<name>.toml           owners and releases of a package
//! pkg/<name>/<name>-<version>.pgpkg
//! ```
//!
//! Each release records the SHA-256 of its archive and an Ed25519 signature over
//! `pg-release-v1\n<name>\n<version>\n<sha256>\n`. Owners form a chain: the first owner
//! signs its own record, and every later owner is granted by an earlier one. A client
//! trusts the key pinned in `pg.lock` (or the manifest's `key`), plus every owner that key
//! granted, directly or not. The registry can therefore neither change a published archive
//! nor publish a release under a key the package's owners never granted.

use crate::ed25519;
use crate::pkg::{self, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

const MAGIC: &str = "PGPKG 1\n";
/// A change sent to an HTTP registry: the new index and any new archives.
const UPDATE_MAGIC: &str = "PGREG 1\n";

// ------------------------------------------------------------------ keys

pub fn pg_home() -> PathBuf {
    if let Ok(h) = std::env::var("PG_HOME") {
        return PathBuf::from(h);
    }
    let home = std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .unwrap_or_else(|_| ".".into());
    PathBuf::from(home).join(".pg")
}

fn key_file() -> PathBuf {
    pg_home().join("signing.key")
}

/// Create a signing key (32 random bytes from the OS) and return the public key.
pub fn keygen(force: bool) -> Result<String, String> {
    let f = key_file();
    if f.exists() && !force {
        return Err(format!(
            "{} already exists (public key {}); pass --force to replace it",
            f.display(),
            public_hex()?
        ));
    }
    let seed = os_random()?;
    std::fs::create_dir_all(f.parent().unwrap()).map_err(|e| e.to_string())?;
    std::fs::write(&f, ed25519::hex(&seed) + "\n").map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o600));
    }
    Ok(ed25519::hex(&ed25519::public_key(&seed)))
}

/// 32 bytes from the operating system's random number generator.
#[cfg(not(windows))]
fn os_random() -> Result<[u8; 32], String> {
    let mut seed = [0u8; 32];
    let mut r = std::fs::File::open("/dev/urandom")
        .map_err(|e| format!("cannot read /dev/urandom: {}", e))?;
    std::io::Read::read_exact(&mut r, &mut seed).map_err(|e| e.to_string())?;
    Ok(seed)
}

#[cfg(windows)]
fn os_random() -> Result<[u8; 32], String> {
    #[link(name = "bcrypt")]
    unsafe extern "system" {
        fn BCryptGenRandom(alg: *mut u8, buf: *mut u8, len: u32, flags: u32) -> i32;
    }
    let mut seed = [0u8; 32];
    // BCRYPT_USE_SYSTEM_PREFERRED_RNG
    let st = unsafe { BCryptGenRandom(std::ptr::null_mut(), seed.as_mut_ptr(), 32, 2) };
    if st != 0 {
        return Err(format!("BCryptGenRandom failed ({:#x})", st));
    }
    Ok(seed)
}

fn load_seed() -> Result<[u8; 32], String> {
    let f = key_file();
    let s = std::fs::read_to_string(&f)
        .map_err(|_| format!("no signing key at {}; run `pg keygen` first", f.display()))?;
    ed25519::unhex(&s)
        .and_then(|v| v.try_into().ok())
        .ok_or_else(|| format!("{} is not a valid key", f.display()))
}

pub fn public_hex() -> Result<String, String> {
    Ok(ed25519::hex(&ed25519::public_key(&load_seed()?)))
}

fn verify_hex(key: &str, msg: &str, sig: &str) -> bool {
    let (Some(k), Some(s)) = (ed25519::unhex(key), ed25519::unhex(sig)) else {
        return false;
    };
    let (Ok(k), Ok(s)) = (<[u8; 32]>::try_from(k), <[u8; 64]>::try_from(s)) else {
        return false;
    };
    ed25519::verify(&k, msg.as_bytes(), &s)
}

fn release_msg(name: &str, version: &str, checksum: &str) -> String {
    format!("pg-release-v1\n{}\n{}\n{}\n", name, version, checksum)
}

/// A yank (or its undo) is signed by an owner, so a registry host cannot hide releases.
fn yank_msg(name: &str, version: &str, yanked: bool) -> String {
    format!(
        "pg-yank-v1\n{}\n{}\n{}\n",
        name,
        version,
        if yanked { "yanked" } else { "restored" }
    )
}

fn owner_msg(name: &str, key: &str) -> String {
    format!("pg-owner-v1\n{}\n{}\n", name, key)
}

// ------------------------------------------------------------------ versions

pub fn parse_version(v: &str) -> Option<(u64, u64, u64)> {
    let mut it = v.trim().split('.');
    let a = it.next()?.parse().ok()?;
    let b = it.next()?.parse().ok()?;
    let c = it.next()?.parse().ok()?;
    if it.next().is_some() {
        return None;
    }
    Some((a, b, c))
}

/// `1.2.3` and `^1.2.3`: compatible (same major, or same minor for 0.x); `=1.2.3`: exact;
/// `1.2` / `1`: any patch / minor; `*`: anything.
pub fn matches(req: &str, v: (u64, u64, u64)) -> bool {
    let req = req.trim();
    if req == "*" || req.is_empty() {
        return true;
    }
    if let Some(r) = req.strip_prefix('=') {
        return parse_version(r) == Some(v);
    }
    let r = req.strip_prefix('^').unwrap_or(req);
    let parts: Vec<u64> = match r.split('.').map(|p| p.parse()).collect() {
        Ok(p) => p,
        Err(_) => return false,
    };
    match parts.as_slice() {
        [a] => v.0 == *a,
        [a, b] => v.0 == *a && v.1 == *b || (*a > 0 && v.0 == *a && v.1 >= *b),
        [a, b, c] => {
            let lo = (*a, *b, *c);
            v >= lo
                && if *a > 0 {
                    v.0 == *a
                } else if *b > 0 {
                    v.0 == 0 && v.1 == *b
                } else {
                    v == lo
                }
        }
        _ => false,
    }
}

// ------------------------------------------------------------------ archives

/// A deterministic archive of a package: its manifest, `src/`, native `link` files and README.
pub fn archive(root: &Path, link: &[String]) -> Result<Vec<u8>, String> {
    let mut files: Vec<String> = vec![pkg::MANIFEST.to_string()];
    collect_files(root, &root.join("src"), &mut files);
    for l in link {
        files.push(l.clone());
    }
    if root.join("README.md").exists() {
        files.push("README.md".into());
    }
    files.sort();
    files.dedup();
    let mut out = MAGIC.as_bytes().to_vec();
    for f in files {
        let data = std::fs::read(root.join(&f)).map_err(|e| format!("{}: {}", f, e))?;
        out.extend_from_slice(format!("{} {}\n", data.len(), f).as_bytes());
        out.extend_from_slice(&data);
        out.push(b'\n');
    }
    Ok(out)
}

fn collect_files(root: &Path, dir: &Path, out: &mut Vec<String>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            collect_files(root, &p, out);
        } else if let Ok(rel) = p.strip_prefix(root) {
            out.push(
                rel.components()
                    .map(|c| c.as_os_str().to_string_lossy().to_string())
                    .collect::<Vec<_>>()
                    .join("/"),
            );
        }
    }
}

/// The files of a container written by `pack` (or `archive`), checked for unsafe paths.
fn entries(data: &[u8], magic: &str) -> Result<Vec<(String, Vec<u8>)>, String> {
    let bad = || "corrupt package archive".to_string();
    let mut rest = data.strip_prefix(magic.as_bytes()).ok_or_else(bad)?;
    let mut out = vec![];
    while !rest.is_empty() {
        let nl = rest.iter().position(|&b| b == b'\n').ok_or_else(bad)?;
        let header = std::str::from_utf8(&rest[..nl]).map_err(|_| bad())?;
        let (len, name) = header.split_once(' ').ok_or_else(bad)?;
        let len: usize = len.parse().map_err(|_| bad())?;
        if name.starts_with('/') || name.split('/').any(|c| c == ".." || c.is_empty()) {
            return Err(format!("package archive has an unsafe path `{}`", name));
        }
        rest = &rest[nl + 1..];
        if rest.len() < len + 1 {
            return Err(bad());
        }
        out.push((name.to_string(), rest[..len].to_vec()));
        rest = &rest[len + 1..];
    }
    Ok(out)
}

fn pack(magic: &str, files: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut out = magic.as_bytes().to_vec();
    for (name, data) in files {
        out.extend_from_slice(format!("{} {}\n", data.len(), name).as_bytes());
        out.extend_from_slice(data);
        out.push(b'\n');
    }
    out
}

fn unpack(data: &[u8], dest: &Path) -> Result<(), String> {
    let files = entries(data, MAGIC)?;
    let _ = std::fs::remove_dir_all(dest);
    for (name, bytes) in files {
        let p = dest.join(name);
        std::fs::create_dir_all(p.parent().unwrap()).map_err(|e| e.to_string())?;
        std::fs::write(&p, bytes).map_err(|e| e.to_string())?;
    }
    Ok(())
}

// ------------------------------------------------------------------ index

#[derive(Clone, Debug, Default)]
struct Owner {
    key: String,
    granted_by: String,
    signature: String,
}

#[derive(Clone, Debug, Default)]
struct Release {
    version: String,
    checksum: String,
    key: String,
    signature: String,
    yanked: bool,
    /// the owner key that signed the last yank or restore, and its signature
    yank_key: String,
    yank_signature: String,
}

impl Release {
    /// Yanked only by a valid signature of a trusted owner; unsigned flags are ignored.
    fn yanked_by(&self, name: &str, keys: &HashSet<String>) -> bool {
        self.yanked
            && keys.contains(&self.yank_key)
            && verify_hex(
                &self.yank_key,
                &yank_msg(name, &self.version, true),
                &self.yank_signature,
            )
    }
}

#[derive(Default)]
struct Index {
    owners: Vec<Owner>,
    releases: Vec<Release>,
}

fn index_path(reg: &Path, name: &str) -> PathBuf {
    reg.join("index").join(format!("{}.toml", name))
}

fn archive_path(reg: &Path, name: &str, version: &str) -> PathBuf {
    reg.join("pkg")
        .join(name)
        .join(format!("{}-{}.pgpkg", name, version))
}

fn read_index(reg: &Path, name: &str) -> Result<Option<Index>, String> {
    let p = index_path(reg, name);
    let Ok(src) = std::fs::read_to_string(&p) else {
        return Ok(None);
    };
    parse_index(&src)
        .map(Some)
        .map_err(|e| format!("{}: {}", p.display(), e))
}

fn parse_index(src: &str) -> Result<Index, String> {
    let t = pkg::parse_toml(src)?;
    let mut idx = Index::default();
    let s = |m: &BTreeMap<String, Value>, k: &str| {
        m.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string()
    };
    if let Some(Value::Array(os)) = t.get("owner") {
        for o in os {
            if let Value::Table(o) = o {
                idx.owners.push(Owner {
                    key: s(o, "key"),
                    granted_by: s(o, "granted_by"),
                    signature: s(o, "signature"),
                });
            }
        }
    }
    if let Some(Value::Array(rs)) = t.get("release") {
        for r in rs {
            if let Value::Table(r) = r {
                idx.releases.push(Release {
                    version: s(r, "version"),
                    checksum: s(r, "checksum"),
                    key: s(r, "key"),
                    signature: s(r, "signature"),
                    yanked: matches!(r.get("yanked"), Some(Value::Bool(true))),
                    yank_key: s(r, "yank_key"),
                    yank_signature: s(r, "yank_signature"),
                });
            }
        }
    }
    Ok(idx)
}

fn write_index(reg: &Path, name: &str, idx: &Index) -> Result<(), String> {
    let q = |s: &str| format!("\"{}\"", s);
    let mut out = format!(
        "# Registry index of `{}`. Written by `pg publish`; every entry is signed.\n",
        name
    );
    for o in &idx.owners {
        out.push_str(&format!(
            "\n[[owner]]\nkey = {}\ngranted_by = {}\nsignature = {}\n",
            q(&o.key),
            q(&o.granted_by),
            q(&o.signature)
        ));
    }
    for r in &idx.releases {
        out.push_str(&format!(
            "\n[[release]]\nversion = {}\nchecksum = {}\nkey = {}\nsignature = {}\n",
            q(&r.version),
            q(&r.checksum),
            q(&r.key),
            q(&r.signature)
        ));
        if !r.yank_signature.is_empty() {
            out.push_str(&format!(
                "yanked = {}\nyank_key = {}\nyank_signature = {}\n",
                r.yanked,
                q(&r.yank_key),
                q(&r.yank_signature)
            ));
        }
    }
    let p = index_path(reg, name);
    std::fs::create_dir_all(p.parent().unwrap()).map_err(|e| e.to_string())?;
    std::fs::write(&p, out).map_err(|e| e.to_string())
}

/// The keys trusted for `name`: the pinned keys (or, with none, the self-signed first
/// owner) and every owner they granted, transitively, with a valid grant signature.
fn trusted(name: &str, idx: &Index, pinned: &[String]) -> HashSet<String> {
    let mut t: HashSet<String> = pinned.iter().filter(|k| !k.is_empty()).cloned().collect();
    if t.is_empty() {
        if let Some(o) = idx.owners.first() {
            if o.granted_by.is_empty() && verify_hex(&o.key, &owner_msg(name, &o.key), &o.signature)
            {
                t.insert(o.key.clone());
            }
        }
    }
    loop {
        let before = t.len();
        for o in &idx.owners {
            if !t.contains(&o.key)
                && t.contains(&o.granted_by)
                && verify_hex(&o.granted_by, &owner_msg(name, &o.key), &o.signature)
            {
                t.insert(o.key.clone());
            }
        }
        if t.len() == before {
            return t;
        }
    }
}

// ------------------------------------------------------------------ publishing

/// Run a change against a registry. A local registry is changed in place. A git
/// registry is cloned (or updated) under `$PG_HOME/registries`, changed, committed and
/// pushed; a push that loses a race is rebased onto the new head and pushed again.
fn with_registry(
    reg: &str,
    name: &str,
    what: &str,
    f: impl Fn(&Path) -> Result<String, String>,
) -> Result<String, String> {
    if let Some(base) = sparse_base(reg) {
        // an HTTP registry: change a scratch copy of the index, then send the new index
        // and archives; the server checks every signature before it accepts them
        let dest = pg_home()
            .join("registries")
            .join(format!("{}-sparse", &pkg::sha256(reg.as_bytes())[..16]));
        let _ = std::fs::remove_dir_all(&dest);
        std::fs::create_dir_all(&dest).map_err(|e| e.to_string())?;
        let ip = index_path(&dest, name);
        http_get(&format!("{}/index/{}.toml", base, name), &ip)?;
        let msg = f(&dest)?;
        let mut entries = vec![(
            format!("index/{}.toml", name),
            std::fs::read(&ip).map_err(|e| e.to_string())?,
        )];
        if let Ok(rd) = std::fs::read_dir(dest.join("pkg").join(name)) {
            for e in rd.flatten() {
                let file = e.file_name().to_string_lossy().to_string();
                entries.push((
                    format!("pkg/{}/{}", name, file),
                    std::fs::read(e.path()).map_err(|e| e.to_string())?,
                ));
            }
        }
        let body = dest.join("update.pgreg");
        std::fs::write(&body, pack(UPDATE_MAGIC, &entries)).map_err(|e| e.to_string())?;
        let reply = http_post(&format!("{}/api/v1/update/{}", base, name), &body)?;
        let _ = std::fs::remove_dir_all(&dest);
        return Ok(format!("{} ({}: {})", msg, base, reply.trim()));
    }
    if !is_remote(reg) {
        let p = PathBuf::from(reg);
        std::fs::create_dir_all(&p).map_err(|e| format!("{}: {}", p.display(), e))?;
        return f(&p);
    }
    let dest = pg_home()
        .join("registries")
        .join(&pkg::sha256(reg.as_bytes())[..16]);
    for attempt in 0..3 {
        if dest.join(".git").exists() {
            git(&["fetch", "--quiet", "origin"], Some(&dest))?;
            // an empty registry has no remote branch yet
            if git(
                &["rev-parse", "--verify", "--quiet", "FETCH_HEAD"],
                Some(&dest),
            )
            .is_ok()
            {
                git(&["reset", "--quiet", "--hard", "FETCH_HEAD"], Some(&dest))?;
            }
            git(&["clean", "--quiet", "-fdx"], Some(&dest))?;
        } else {
            std::fs::create_dir_all(dest.parent().unwrap()).map_err(|e| e.to_string())?;
            git(&["clone", "--quiet", reg, &dest.to_string_lossy()], None)?;
        }
        let msg = f(&dest)?;
        git(&["add", "-A"], Some(&dest))?;
        let mut commit = vec![];
        if git(&["config", "user.name"], Some(&dest)).is_err() {
            commit.extend(["-c", "user.name=pg"]);
        }
        if git(&["config", "user.email"], Some(&dest)).is_err() {
            commit.extend(["-c", "user.email=pg@localhost"]);
        }
        commit.extend(["commit", "--quiet", "-m", what]);
        git(&commit, Some(&dest))?;
        match git(&["push", "--quiet", "origin", "HEAD"], Some(&dest)) {
            Ok(()) => return Ok(format!("{} (pushed to {})", msg, reg)),
            Err(e) if attempt == 2 => return Err(format!("cannot push to {}: {}", reg, e)),
            Err(_) => continue,
        }
    }
    unreachable!()
}

/// `sparse+https://host/path`: a registry served over HTTP by `pg registry serve`.
fn sparse_base(reg: &str) -> Option<&str> {
    reg.strip_prefix("sparse+").map(|b| b.trim_end_matches('/'))
}

/// Downloads `url` to `dest` with curl; false if the server has no such file.
fn http_get(url: &str, dest: &Path) -> Result<bool, String> {
    std::fs::create_dir_all(dest.parent().unwrap()).map_err(|e| e.to_string())?;
    let out = std::process::Command::new("curl")
        .args(["-sS", "-L", "-o"])
        .arg(dest)
        .args(["-w", "%{http_code}", url])
        .output()
        .map_err(|e| format!("cannot run curl (needed for HTTP registries): {}", e))?;
    let code = String::from_utf8_lossy(&out.stdout).trim().to_string();
    match code.as_str() {
        "200" => Ok(true),
        "404" => {
            let _ = std::fs::remove_file(dest);
            Ok(false)
        }
        _ => {
            let _ = std::fs::remove_file(dest);
            Err(format!(
                "GET {}: {}",
                url,
                if out.status.success() {
                    format!("HTTP {}", code)
                } else {
                    String::from_utf8_lossy(&out.stderr).trim().to_string()
                }
            ))
        }
    }
}

fn http_post(url: &str, body: &Path) -> Result<String, String> {
    let out = std::process::Command::new("curl")
        .args([
            "-sS",
            "-X",
            "POST",
            "-H",
            "content-type: application/octet-stream",
            "--data-binary",
        ])
        .arg(format!("@{}", body.display()))
        .args(["-w", "\n%{http_code}", url])
        .output()
        .map_err(|e| format!("cannot run curl (needed for HTTP registries): {}", e))?;
    if !out.status.success() {
        return Err(format!(
            "POST {}: {}",
            url,
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    let (body, code) = text.rsplit_once('\n').unwrap_or(("", &text));
    if code.trim() == "200" {
        Ok(body.to_string())
    } else {
        Err(format!("the registry refused the change: {}", body.trim()))
    }
}

pub fn is_remote(reg: &str) -> bool {
    reg.contains("://") || reg.starts_with("git@")
}

/// `pg publish`: sign the project's current version and add it to the registry.
pub fn publish(root: &Path, reg: &str) -> Result<String, String> {
    let m = pkg::read_manifest(root)?;
    let seed = load_seed()?;
    let me = ed25519::hex(&ed25519::public_key(&seed));
    if parse_version(&m.version).is_none() {
        return Err(format!(
            "version `{}` must look like MAJOR.MINOR.PATCH",
            m.version
        ));
    }
    for d in &m.deps {
        if matches!(d.source, pkg::Source::Path(_)) {
            return Err(format!(
                "dependency `{}` is a local path; a published package can only depend on git or registry packages",
                d.name
            ));
        }
    }
    let data = archive(root, &m.link)?;
    let checksum = pkg::sha256(&data);
    let sig = ed25519::sign(
        &seed,
        release_msg(&m.name, &m.version, &checksum).as_bytes(),
    );
    let what = format!("publish {} {}", m.name, m.version);
    with_registry(reg, &m.name, &what, |regp| {
        let mut idx = read_index(regp, &m.name)?.unwrap_or_default();
        if idx.owners.is_empty() {
            let sig = ed25519::sign(&seed, owner_msg(&m.name, &me).as_bytes());
            idx.owners.push(Owner {
                key: me.clone(),
                granted_by: String::new(),
                signature: ed25519::hex(&sig),
            });
        } else if !trusted(&m.name, &idx, &[]).contains(&me) {
            return Err(format!(
                "your key {} is not an owner of `{}`; an owner can add it with `pg owner add {}`",
                &me[..16],
                m.name,
                me
            ));
        }
        if idx.releases.iter().any(|r| r.version == m.version) {
            return Err(format!(
                "`{}` {} is already published; releases are immutable, bump the version",
                m.name, m.version
            ));
        }
        let ap = archive_path(regp, &m.name, &m.version);
        std::fs::create_dir_all(ap.parent().unwrap()).map_err(|e| e.to_string())?;
        std::fs::write(&ap, &data).map_err(|e| e.to_string())?;
        idx.releases.push(Release {
            version: m.version.clone(),
            checksum: checksum.clone(),
            key: me.clone(),
            signature: ed25519::hex(&sig),
            yanked: false,
            yank_key: String::new(),
            yank_signature: String::new(),
        });
        write_index(regp, &m.name, &idx)?;
        Ok(format!(
            "published {} {} (sha256 {})",
            m.name,
            m.version,
            &checksum[..16]
        ))
    })
}

/// `pg owner add KEY`: an owner grants another key the right to publish.
pub fn owner_add(root: &Path, reg: &str, key: &str) -> Result<String, String> {
    let m = pkg::read_manifest(root)?;
    if ed25519::unhex(key).map(|k| k.len()) != Some(32) {
        return Err(format!("`{}` is not a public key (64 hex digits)", key));
    }
    let seed = load_seed()?;
    let me = ed25519::hex(&ed25519::public_key(&seed));
    let what = format!("owner add {} {}", m.name, &key[..16]);
    with_registry(reg, &m.name, &what, |regp| {
        let mut idx = read_index(regp, &m.name)?
            .ok_or_else(|| format!("`{}` is not in the registry", m.name))?;
        if !trusted(&m.name, &idx, &[]).contains(&me) {
            return Err(format!("your key is not an owner of `{}`", m.name));
        }
        if idx.owners.iter().any(|o| o.key == key) {
            return Err("that key is already an owner".into());
        }
        let sig = ed25519::sign(&seed, owner_msg(&m.name, key).as_bytes());
        idx.owners.push(Owner {
            key: key.into(),
            granted_by: me.clone(),
            signature: ed25519::hex(&sig),
        });
        write_index(regp, &m.name, &idx)?;
        Ok(format!("{} can now publish `{}`", &key[..16], m.name))
    })
}

/// `pg yank VERSION`: new resolutions skip the release; existing lockfiles keep working.
/// The yank is signed, and clients ignore yanks no trusted owner signed.
pub fn yank(root: &Path, reg: &str, version: &str, undo: bool) -> Result<String, String> {
    let m = pkg::read_manifest(root)?;
    let seed = load_seed()?;
    let me = ed25519::hex(&ed25519::public_key(&seed));
    let verb = if undo { "restored" } else { "yanked" };
    let what = format!(
        "{} {} {}",
        if undo { "restore" } else { "yank" },
        m.name,
        version
    );
    with_registry(reg, &m.name, &what, |regp| {
        let mut idx = read_index(regp, &m.name)?
            .ok_or_else(|| format!("`{}` is not in the registry", m.name))?;
        if !trusted(&m.name, &idx, &[]).contains(&me) {
            return Err(format!("your key is not an owner of `{}`", m.name));
        }
        let r = idx
            .releases
            .iter_mut()
            .find(|r| r.version == version)
            .ok_or_else(|| format!("`{}` {} was never published", m.name, version))?;
        let sig = ed25519::sign(&seed, yank_msg(&m.name, version, !undo).as_bytes());
        r.yanked = !undo;
        r.yank_key = me.clone();
        r.yank_signature = ed25519::hex(&sig);
        write_index(regp, &m.name, &idx)?;
        Ok(format!("{} {} {}", verb, m.name, version))
    })
}

// ------------------------------------------------------------------ serving

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
}

/// What an HTTP registry does with a change sent by `pg publish`, `pg owner add` or
/// `pg yank`: accept it only if it extends the package's signed history. Owners and
/// releases can only be added, every owner must be granted by the chain, every release
/// and yank must be signed by a trusted owner, and archives must match their signed
/// checksums. The server holds no keys and cannot forge any of this.
pub fn apply_update(reg: &Path, name: &str, body: &[u8]) -> Result<String, String> {
    if !valid_name(name) {
        return Err(format!("invalid package name `{}`", name));
    }
    let files = entries(body, UPDATE_MAGIC)?;
    let index_name = format!("index/{}.toml", name);
    let mut new_index = None;
    let mut archives: HashMap<String, Vec<u8>> = HashMap::new();
    for (path, data) in files {
        if path == index_name {
            new_index =
                Some(String::from_utf8(data).map_err(|_| "the index is not UTF-8".to_string())?);
        } else if let Some(file) = path.strip_prefix(&format!("pkg/{}/", name)) {
            let version = file
                .strip_prefix(&format!("{}-", name))
                .and_then(|f| f.strip_suffix(".pgpkg"))
                .filter(|v| parse_version(v).is_some())
                .ok_or_else(|| format!("unexpected file `{}`", path))?;
            archives.insert(version.to_string(), data);
        } else {
            return Err(format!("unexpected file `{}`", path));
        }
    }
    let text = new_index.ok_or("the change has no index")?;
    let new = parse_index(&text)?;
    let old = read_index(reg, name)?.unwrap_or_default();
    // history only grows
    if new.owners.len() < old.owners.len()
        || old.owners.iter().zip(&new.owners).any(|(a, b)| {
            a.key != b.key || a.granted_by != b.granted_by || a.signature != b.signature
        })
    {
        return Err("owners cannot be removed or changed".into());
    }
    if new.releases.len() < old.releases.len()
        || old.releases.iter().zip(&new.releases).any(|(a, b)| {
            a.version != b.version
                || a.checksum != b.checksum
                || a.key != b.key
                || a.signature != b.signature
        })
    {
        return Err("releases cannot be removed or changed".into());
    }
    let keys = trusted(name, &new, &[]);
    if new.owners.is_empty() {
        return Err("a package needs an owner".into());
    }
    for o in &new.owners {
        if !keys.contains(&o.key) {
            return Err(format!(
                "owner {}… is not granted by a valid signature",
                &o.key[..o.key.len().min(16)]
            ));
        }
    }
    let mut seen = HashSet::new();
    for (i, r) in new.releases.iter().enumerate() {
        if !seen.insert(r.version.clone()) {
            return Err(format!("{} is listed twice", r.version));
        }
        let is_new = i >= old.releases.len();
        if is_new {
            if parse_version(&r.version).is_none() {
                return Err(format!("invalid version `{}`", r.version));
            }
            if !keys.contains(&r.key)
                || !verify_hex(
                    &r.key,
                    &release_msg(name, &r.version, &r.checksum),
                    &r.signature,
                )
            {
                return Err(format!("{} {} is not signed by an owner", name, r.version));
            }
            let data = archives
                .get(&r.version)
                .ok_or_else(|| format!("the archive of {} {} is missing", name, r.version))?;
            if pkg::sha256(data) != r.checksum {
                return Err(format!(
                    "the archive of {} {} does not match its signed checksum",
                    name, r.version
                ));
            }
            entries(data, MAGIC)?;
        } else if archives.contains_key(&r.version) {
            return Err(format!(
                "{} {} is already published; releases are immutable",
                name, r.version
            ));
        }
        let before = old.releases.get(i);
        let yank_changed = before.is_none_or(|b| {
            b.yanked != r.yanked || b.yank_key != r.yank_key || b.yank_signature != r.yank_signature
        });
        if yank_changed && !r.yank_signature.is_empty() {
            if !keys.contains(&r.yank_key)
                || !verify_hex(
                    &r.yank_key,
                    &yank_msg(name, &r.version, r.yanked),
                    &r.yank_signature,
                )
            {
                return Err(format!(
                    "the yank of {} {} is not signed by an owner",
                    name, r.version
                ));
            }
        } else if yank_changed && r.yanked {
            return Err(format!("the yank of {} {} is not signed", name, r.version));
        }
    }
    if archives.len() > new.releases.len() - old.releases.len().min(new.releases.len()) {
        return Err("the change has archives for releases it does not add".into());
    }
    for (version, data) in &archives {
        let ap = archive_path(reg, name, version);
        std::fs::create_dir_all(ap.parent().unwrap()).map_err(|e| e.to_string())?;
        std::fs::write(&ap, data).map_err(|e| e.to_string())?;
    }
    let ip = index_path(reg, name);
    std::fs::create_dir_all(ip.parent().unwrap()).map_err(|e| e.to_string())?;
    let tmp = ip.with_extension("toml.tmp");
    std::fs::write(&tmp, &text).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &ip).map_err(|e| e.to_string())?;
    let added = new.releases.len() - old.releases.len();
    Ok(match added {
        0 => format!("updated {}", name),
        _ => format!(
            "accepted {} {}",
            name,
            new.releases
                .last()
                .map(|r| r.version.as_str())
                .unwrap_or("")
        ),
    })
}

/// (name, latest unyanked version, number of releases, owners) of every package.
pub fn listing(reg: &Path) -> Vec<(String, String, usize, usize)> {
    let mut out = vec![];
    let Ok(rd) = std::fs::read_dir(reg.join("index")) else {
        return out;
    };
    for e in rd.flatten() {
        let file = e.file_name().to_string_lossy().to_string();
        let Some(name) = file.strip_suffix(".toml") else {
            continue;
        };
        if let Ok(Some(idx)) = read_index(reg, name) {
            let keys = trusted(name, &idx, &[]);
            let latest = idx
                .releases
                .iter()
                .filter(|r| !r.yanked_by(name, &keys))
                .filter_map(|r| Some((parse_version(&r.version)?, r.version.clone())))
                .max()
                .map(|(_, v)| v)
                .unwrap_or_default();
            out.push((
                name.to_string(),
                latest,
                idx.releases.len(),
                idx.owners.len(),
            ));
        }
    }
    out.sort();
    out
}

// ------------------------------------------------------------------ fetching

pub struct Fetched {
    pub dir: PathBuf,
    pub version: String,
    pub checksum: String,
    pub key: String,
}

fn git(args: &[&str], dir: Option<&Path>) -> Result<(), String> {
    let mut c = std::process::Command::new("git");
    if let Some(d) = dir {
        c.current_dir(d);
    }
    let out = c
        .args(args)
        .output()
        .map_err(|e| format!("cannot run git: {}", e))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

/// The registry's directory: itself if local, else a clone under `.pg/registries`.
fn registry_dir(project: &Path, reg: &str, name: &str, refresh: bool) -> Result<PathBuf, String> {
    if let Some(base) = sparse_base(reg) {
        let dest = project
            .join(".pg")
            .join("registries")
            .join(&pkg::sha256(reg.as_bytes())[..16]);
        let ip = index_path(&dest, name);
        if refresh || !ip.exists() {
            eprintln!("    fetching index of `{}` from {}", name, base);
            if !http_get(&format!("{}/index/{}.toml", base, name), &ip)? {
                let _ = std::fs::remove_file(&ip);
            }
        }
        return Ok(dest);
    }
    if !is_remote(reg) {
        let p = project.join(reg);
        return if p.is_dir() {
            Ok(p)
        } else {
            Err(format!("registry `{}` not found", reg))
        };
    }
    let dest = project
        .join(".pg")
        .join("registries")
        .join(&pkg::sha256(reg.as_bytes())[..16]);
    if !dest.join(".git").exists() {
        std::fs::create_dir_all(dest.parent().unwrap()).map_err(|e| e.to_string())?;
        eprintln!("    fetching registry {}", reg);
        git(&["clone", "--quiet", reg, &dest.to_string_lossy()], None)?;
    } else if refresh {
        git(&["pull", "--quiet", "--ff-only"], Some(&dest))?;
    }
    Ok(dest)
}

/// Resolve, download, verify and unpack a registry dependency.
#[allow(clippy::too_many_arguments)]
pub fn fetch(
    project: &Path,
    reg: &str,
    name: &str,
    req: &str,
    manifest_key: Option<&str>,
    locked: Option<(&str, &str)>,
    pinned_key: Option<&str>,
    update: bool,
    frozen: bool,
) -> Result<Fetched, String> {
    let mut regp = registry_dir(project, reg, name, update)?;
    let mut idx = read_index(&regp, name)?;
    let locked_ok = locked.filter(|(v, _)| parse_version(v).is_some_and(|pv| matches(req, pv)));
    let want_locked = |idx: &Option<Index>| match (idx, locked_ok) {
        (Some(i), Some((v, _))) => i.releases.iter().any(|r| r.version == v),
        (Some(_), None) => true,
        _ => false,
    };
    if !want_locked(&idx) && is_remote(reg) && !update {
        regp = registry_dir(project, reg, name, true)?;
        idx = read_index(&regp, name)?;
    }
    let idx = idx.ok_or_else(|| format!("package `{}` is not in registry {}", name, reg))?;
    // which keys may sign: the manifest's pin, else the lockfile's, else the first owner
    let mut pins: Vec<String> = vec![];
    if let Some(k) = manifest_key {
        pins.push(k.to_string());
    } else if let Some(k) = pinned_key.filter(|k| !k.is_empty()) {
        pins.push(k.to_string());
    }
    let keys = trusted(name, &idx, &pins);
    let rel = match locked_ok {
        Some((v, _)) => idx.releases.iter().find(|r| r.version == v),
        None => {
            if frozen {
                return Err(format!(
                    "dependency `{}` is not in {}; run `pg fetch`",
                    name,
                    pkg::LOCKFILE
                ));
            }
            idx.releases
                .iter()
                .filter(|r| !r.yanked_by(name, &keys))
                .filter_map(|r| Some((parse_version(&r.version)?, r)))
                .filter(|(v, _)| matches(req, *v))
                .max_by_key(|(v, _)| *v)
                .map(|(_, r)| r)
        }
    }
    .ok_or_else(|| {
        format!(
            "no release of `{}` matches `{}` in registry {}",
            name, req, reg
        )
    })?;
    if !keys.contains(&rel.key) {
        return Err(format!(
            "`{}` {} is signed by key {}…, which is not trusted for this package\n  = help: no owner you trust granted that key. If the package really changed hands, check with its owners, then remove its entry from pg.lock (or set `key` in pg.toml) to trust the new owners",
            name,
            rel.version,
            &rel.key[..rel.key.len().min(16)]
        ));
    }
    if !verify_hex(
        &rel.key,
        &release_msg(name, &rel.version, &rel.checksum),
        &rel.signature,
    ) {
        return Err(format!(
            "`{}` {}: the release signature is invalid",
            name, rel.version
        ));
    }
    let ap = archive_path(&regp, name, &rel.version);
    if let Some(base) = sparse_base(reg).filter(|_| !ap.exists()) {
        let url = format!("{}/pkg/{}/{}-{}.pgpkg", base, name, name, rel.version);
        if !http_get(&url, &ap)? {
            return Err(format!(
                "`{}` {}: the registry has no archive at {}",
                name, rel.version, url
            ));
        }
    }
    let data = std::fs::read(&ap)
        .map_err(|e| format!("`{}` {}: cannot read archive: {}", name, rel.version, e))?;
    let checksum = pkg::sha256(&data);
    if checksum != rel.checksum {
        return Err(format!(
            "`{}` {}: archive checksum {} does not match the signed {}",
            name,
            rel.version,
            &checksum[..16],
            &rel.checksum[..rel.checksum.len().min(16)]
        ));
    }
    if let Some((v, c)) = locked_ok {
        if v == rel.version && !c.is_empty() && c != checksum {
            return Err(format!(
                "`{}` {} does not match {}: the published archive changed (expected {}, found {})",
                name,
                v,
                pkg::LOCKFILE,
                &c[..c.len().min(16)],
                &checksum[..16]
            ));
        }
    }
    let dir = project
        .join(".pg")
        .join("deps")
        .join(format!("{}-{}", name, rel.version));
    let marker = dir.join(".pg-checksum");
    if std::fs::read_to_string(&marker).ok().as_deref() != Some(checksum.as_str()) {
        unpack(&data, &dir)?;
        std::fs::write(&marker, &checksum).map_err(|e| e.to_string())?;
    }
    // pin the root of the owner chain, so later releases by any granted owner verify
    let root_key = pins.first().cloned().unwrap_or_else(|| {
        idx.owners
            .first()
            .map(|o| o.key.clone())
            .unwrap_or_else(|| rel.key.clone())
    });
    Ok(Fetched {
        dir,
        version: rel.version.clone(),
        checksum,
        key: root_key,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_requirements() {
        let v = |s| parse_version(s).unwrap();
        assert!(matches("1.2.0", v("1.4.9")));
        assert!(!matches("1.2.0", v("2.0.0")));
        assert!(!matches("1.2.0", v("1.1.9")));
        assert!(matches("0.3.1", v("0.3.7")));
        assert!(!matches("0.3.1", v("0.4.0")));
        assert!(matches("=1.0.0", v("1.0.0")));
        assert!(!matches("=1.0.0", v("1.0.1")));
        assert!(matches("1", v("1.9.0")));
        assert!(matches("*", v("7.0.0")));
    }
}
