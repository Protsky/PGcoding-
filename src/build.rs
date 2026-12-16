//! Compiling the generated C: one translation unit, or several compiled in parallel,
//! with a content-addressed cache of objects and of finished programs under
//! `$PG_HOME/cache` (`PG_NO_CACHE=1` turns it off).
//!
//! Keys hash everything that affects the output: the compiler and its version, the
//! flags, the C text and the contents of linked files. An unchanged program is not
//! compiled again; in a program split into units, only the units whose text changed are.

use std::path::{Path, PathBuf};
use std::process::{Child, Command};

pub struct Job<'a> {
    pub compiler: &'a str,
    pub units: &'a [String],
    pub cflags: &'a [String],
    pub ldflags: &'a [String],
    pub out: &'a Path,
    /// scratch directory for C files and uncached objects
    pub dir: &'a Path,
    pub stem: &'a str,
    pub cache: bool,
}

pub enum Error {
    Spawn(std::io::Error),
    /// the C file that failed to compile
    Failed(PathBuf),
}

const MAX_PROGRAMS: usize = 64;
const MAX_OBJECTS: usize = 1024;

fn digest(parts: &[&[u8]]) -> String {
    let mut all = Vec::new();
    for p in parts {
        all.extend_from_slice(&(p.len() as u64).to_le_bytes());
        all.extend_from_slice(p);
    }
    crate::ed25519::hex(&crate::ed25519::sha512(&all)[..20])
}

fn compiler_version(cc: &str) -> String {
    Command::new(cc)
        .arg("--version")
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
        .unwrap_or_default()
}

/// Copy `from` to `to` through a temporary file, so that readers never see half a file.
fn put(from: &Path, to: &Path) -> std::io::Result<()> {
    if let Some(d) = to.parent() {
        std::fs::create_dir_all(d)?;
    }
    let tmp = to.with_extension(format!("tmp{}", std::process::id()));
    std::fs::copy(from, &tmp)?;
    std::fs::rename(&tmp, to)
}

/// Keep at most `max` entries in a cache directory, dropping the least recently used.
fn prune(dir: &Path, max: usize) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    let mut es: Vec<(std::time::SystemTime, PathBuf)> = rd
        .flatten()
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .filter(|(t, p)| {
            // another process's file being written (`put`) is not an entry yet; one left
            // by a process that died goes after an hour
            if !p.to_string_lossy().contains(".tmp") {
                return true;
            }
            if t.elapsed().is_ok_and(|d| d.as_secs() > 3600) {
                let _ = std::fs::remove_file(p);
            }
            false
        })
        .collect();
    if es.len() <= max {
        return;
    }
    es.sort();
    for (_, p) in &es[..es.len() - max] {
        let _ = std::fs::remove_file(p);
    }
}

/// Mark a cache entry as used (for pruning).
fn touch(p: &Path) {
    if let Ok(f) = std::fs::File::options().append(true).open(p) {
        let _ = f.set_modified(std::time::SystemTime::now());
    }
}

pub fn compile(job: &Job) -> Result<(), Error> {
    let cache = crate::registry::pg_home().join("cache");
    let version = compiler_version(job.compiler);
    let flags = job.cflags.join("\u{1}");
    // the finished program
    let mut parts: Vec<Vec<u8>> = vec![
        job.compiler.as_bytes().to_vec(),
        version.as_bytes().to_vec(),
        flags.as_bytes().to_vec(),
        job.ldflags.join("\u{1}").into_bytes(),
    ];
    for f in job.ldflags {
        if let Ok(b) = std::fs::read(f) {
            parts.push(b);
        }
    }
    parts.extend(job.units.iter().map(|u| u.as_bytes().to_vec()));
    let refs: Vec<&[u8]> = parts.iter().map(|p| p.as_slice()).collect();
    let bin = cache.join("bin").join(digest(&refs));
    if job.cache && bin.is_file() && put(&bin, job.out).is_ok() {
        touch(&bin);
        return Ok(());
    }
    if job.units.len() == 1 {
        let c = job.dir.join(format!("{}.c", job.stem));
        std::fs::write(&c, &job.units[0]).map_err(Error::Spawn)?;
        let st = Command::new(job.compiler)
            .arg(&c)
            .arg("-o")
            .arg(job.out)
            .args(job.cflags)
            .args(job.ldflags)
            .status()
            .map_err(Error::Spawn)?;
        if !st.success() {
            return Err(Error::Failed(c));
        }
    } else {
        // one object per unit, from the cache when its text is unchanged
        let mut objs = Vec::new();
        let mut todo: Vec<(PathBuf, PathBuf, PathBuf)> = Vec::new(); // (c, tmp object, object)
        for (i, u) in job.units.iter().enumerate() {
            let key = digest(&[
                job.compiler.as_bytes(),
                version.as_bytes(),
                flags.as_bytes(),
                u.as_bytes(),
            ]);
            let obj = cache.join("obj").join(format!("{}.o", key));
            // the object linked: a copy (or a hard link) in the build directory, never the
            // cache entry itself, which another `pg` may prune at any moment
            let local = job.dir.join(format!("{}_{}.o", job.stem, i));
            let cached = job.cache && {
                touch(&obj);
                std::fs::hard_link(&obj, &local).is_ok() || std::fs::copy(&obj, &local).is_ok()
            };
            if !cached {
                let c = job.dir.join(format!("{}_{}.c", job.stem, i));
                std::fs::write(&c, u).map_err(Error::Spawn)?;
                todo.push((c, local.clone(), obj));
            }
            objs.push(local);
        }
        let jobs = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(4)
            .max(1);
        let mut running: Vec<(Child, usize)> = Vec::new();
        let mut failed = None;
        let mut next = 0;
        while next < todo.len() || !running.is_empty() {
            while next < todo.len() && running.len() < jobs && failed.is_none() {
                let (c, tmp, _) = &todo[next];
                let child = Command::new(job.compiler)
                    .arg("-c")
                    .arg(c)
                    .arg("-o")
                    .arg(tmp)
                    .args(job.cflags)
                    .spawn()
                    .map_err(Error::Spawn)?;
                running.push((child, next));
                next += 1;
            }
            if running.is_empty() {
                break;
            }
            let (mut child, i) = running.remove(0);
            let ok = child.wait().map(|s| s.success()).unwrap_or(false);
            let (c, tmp, obj) = &todo[i];
            if !ok {
                failed.get_or_insert(c.clone());
            } else if job.cache {
                // best effort: a full or read-only cache does not stop the build
                let _ = put(tmp, obj);
            }
        }
        if let Some(c) = failed {
            return Err(Error::Failed(c));
        }
        let st = Command::new(job.compiler)
            .args(&objs)
            .arg("-o")
            .arg(job.out)
            .args(job.cflags)
            .args(job.ldflags)
            .status()
            .map_err(Error::Spawn)?;
        if !st.success() {
            return Err(Error::Failed(job.dir.join(format!("{}_0.c", job.stem))));
        }
        if job.cache {
            prune(&cache.join("obj"), MAX_OBJECTS);
        }
    }
    if job.cache && put(job.out, &bin).is_ok() {
        prune(&cache.join("bin"), MAX_PROGRAMS);
    }
    Ok(())
}
