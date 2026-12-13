//! `pg playground`: serves the website (with the in-browser compiler) and runs submitted
//! programs. Programs are compiled to wasm32-wasi and run with no preopened directories
//! and an empty environment, so they can print but cannot touch the host's files; each
//! run has a time limit and a cap on its output. `--native` runs them as native
//! executables instead, for use on your own machine only.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

const MAX_SOURCE: usize = 64 * 1024;
const MAX_OUTPUT: usize = 64 * 1024;
const MAX_RUNNING: usize = 4;

struct Config {
    site: PathBuf,
    native: bool,
    timeout: Duration,
    running: AtomicUsize,
    runs: AtomicUsize,
}

pub fn run(args: &[String]) -> std::process::ExitCode {
    let mut port = 8080u16;
    let mut site: Option<PathBuf> = None;
    let mut native = false;
    let mut timeout = 10u64;
    let mut host = "127.0.0.1".to_string();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--port" => {
                i += 1;
                port = args.get(i).and_then(|p| p.parse().ok()).unwrap_or(port);
            }
            "--host" => {
                i += 1;
                host = args.get(i).cloned().unwrap_or(host);
            }
            "--site" => {
                i += 1;
                site = args.get(i).map(PathBuf::from);
            }
            "--timeout" => {
                i += 1;
                timeout = args.get(i).and_then(|p| p.parse().ok()).unwrap_or(timeout);
            }
            "--native" => native = true,
            a => {
                eprintln!(
                    "unknown option `{}` (pg playground [--port N] [--host H] [--site DIR] [--timeout SECONDS] [--native])",
                    a
                );
                return std::process::ExitCode::from(2);
            }
        }
        i += 1;
    }
    let site = match site {
        Some(s) => s,
        None => {
            let dir = std::env::temp_dir().join(format!("pg-site-{}", std::process::id()));
            let wasm = find_compiler_wasm();
            if let Err(e) = crate::site::language_site(&dir, &crate::std_docs(), wasm.as_deref()) {
                eprintln!("error: cannot write the site: {}", e);
                return std::process::ExitCode::from(1);
            }
            if wasm.is_none() {
                eprintln!(
                    "note: pg.wasm not found, so the page cannot check code in the browser (Run still works);\n      build it with `cargo build --release --target wasm32-wasip1` or set PG_COMPILER_WASM"
                );
            }
            dir
        }
    };
    let listener = match TcpListener::bind((host.as_str(), port)) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("error: cannot listen on {}:{}: {}", host, port, e);
            return std::process::ExitCode::from(1);
        }
    };
    let cfg = Arc::new(Config {
        site,
        native,
        timeout: Duration::from_secs(timeout),
        running: AtomicUsize::new(0),
        runs: AtomicUsize::new(0),
    });
    println!(
        "PG playground on http://{}:{}/playground/ (programs run {}; Ctrl+C stops)",
        host,
        port,
        if native {
            "natively, NOT sandboxed"
        } else {
            "as sandboxed WebAssembly"
        }
    );
    for conn in listener.incoming() {
        let Ok(stream) = conn else { continue };
        let cfg = cfg.clone();
        std::thread::spawn(move || {
            let _ = handle(stream, &cfg);
        });
    }
    std::process::ExitCode::SUCCESS
}

/// The compiler built for wasm32-wasip1: $PG_COMPILER_WASM, next to this executable, or in a
/// cargo target directory under the current one.
fn find_compiler_wasm() -> Option<PathBuf> {
    let mut c: Vec<PathBuf> = vec![];
    if let Ok(p) = std::env::var("PG_COMPILER_WASM") {
        c.push(p.into());
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(d) = exe.parent() {
            c.push(d.join("pg.wasm"));
            c.push(d.join("../wasm32-wasip1/release/pg.wasm"));
        }
    }
    c.push("target/wasm32-wasip1/release/pg.wasm".into());
    c.into_iter().find(|p| p.is_file())
}

pub struct Request {
    pub method: String,
    pub path: String,
    pub body: Vec<u8>,
}

pub fn read_request(stream: &mut TcpStream, max_body: usize) -> std::io::Result<Request> {
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    let mut r = BufReader::new(stream);
    let mut line = String::new();
    r.read_line(&mut line)?;
    let mut parts = line.split_whitespace();
    let method = parts.next().unwrap_or("").to_string();
    let path = parts.next().unwrap_or("/").to_string();
    let mut len = 0usize;
    loop {
        let mut h = String::new();
        if r.read_line(&mut h)? == 0 || h.trim().is_empty() {
            break;
        }
        if let Some((k, v)) = h.split_once(':') {
            if k.trim().eq_ignore_ascii_case("content-length") {
                len = v.trim().parse().unwrap_or(0);
            }
        }
    }
    if len > max_body {
        return Err(std::io::Error::other("too large"));
    }
    let mut body = vec![0; len];
    r.read_exact(&mut body)?;
    Ok(Request { method, path, body })
}

pub fn respond(
    stream: &mut TcpStream,
    status: &str,
    ctype: &str,
    body: &[u8],
) -> std::io::Result<()> {
    write!(
        stream,
        "HTTP/1.1 {}\r\ncontent-type: {}\r\ncontent-length: {}\r\ncache-control: no-cache\r\nx-content-type-options: nosniff\r\nconnection: close\r\n\r\n",
        status,
        ctype,
        body.len()
    )?;
    stream.write_all(body)
}

fn handle(mut stream: TcpStream, cfg: &Config) -> std::io::Result<()> {
    let req = match read_request(&mut stream, MAX_SOURCE) {
        Ok(r) => r,
        Err(_) => {
            return respond(
                &mut stream,
                "413 Payload Too Large",
                "text/plain",
                b"source too large",
            );
        }
    };
    let path = req.path.split('?').next().unwrap_or("/").to_string();
    match (req.method.as_str(), path.as_str()) {
        ("POST", "/api/run") | ("POST", "/api/test") => {
            let src = String::from_utf8_lossy(&req.body).to_string();
            if cfg.running.fetch_add(1, Ordering::SeqCst) >= MAX_RUNNING {
                cfg.running.fetch_sub(1, Ordering::SeqCst);
                return respond(
                    &mut stream,
                    "503 Service Unavailable",
                    "text/plain",
                    b"the playground is busy; try again",
                );
            }
            let result = execute(&src, path == "/api/test", cfg);
            cfg.running.fetch_sub(1, Ordering::SeqCst);
            respond(&mut stream, "200 OK", "application/json", result.as_bytes())
        }
        ("GET", _) | ("HEAD", _) => {
            let rel = path.trim_start_matches('/');
            if rel
                .split('/')
                .any(|c| c == ".." || c.starts_with('.') && !c.is_empty())
            {
                return respond(&mut stream, "404 Not Found", "text/plain", b"not found");
            }
            let mut file = cfg.site.join(rel);
            if file.is_dir() {
                file = file.join("index.html");
            }
            match std::fs::read(&file) {
                Ok(bytes) => respond(&mut stream, "200 OK", content_type(&file), &bytes),
                Err(_) => respond(&mut stream, "404 Not Found", "text/plain", b"not found"),
            }
        }
        _ => respond(
            &mut stream,
            "405 Method Not Allowed",
            "text/plain",
            b"method not allowed",
        ),
    }
}

fn content_type(p: &Path) -> &'static str {
    match p.extension().and_then(|e| e.to_str()) {
        Some("html") => "text/html; charset=utf-8",
        Some("css") => "text/css",
        Some("js") => "text/javascript",
        Some("wasm") => "application/wasm",
        Some("json") => "application/json",
        _ => "application/octet-stream",
    }
}

/// Compiles and runs (or tests) `src`; the result as JSON.
fn execute(src: &str, test: bool, cfg: &Config) -> String {
    let n = cfg.runs.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("pg-play-{}-{}", std::process::id(), n));
    let result = (|| -> std::io::Result<(i32, String, String, bool)> {
        std::fs::create_dir_all(&dir)?;
        std::fs::write(dir.join("main.pg"), src)?;
        let mut cmd = Command::new(std::env::current_exe()?);
        cmd.arg(if test { "test" } else { "run" });
        if !cfg.native {
            cmd.args(["--target", "wasm32-wasi"])
                .env("PG_WASI_SANDBOX", "1");
        }
        cmd.arg("main.pg").current_dir(&dir);
        run_limited(cmd, cfg.timeout)
    })();
    let _ = std::fs::remove_dir_all(&dir);
    let (code, stdout, stderr, timed_out) = match result {
        Ok(r) => r,
        Err(e) => (
            1,
            String::new(),
            format!("playground error: {}\n", e),
            false,
        ),
    };
    let stderr = stderr.replace(&format!("{}/", dir.display()), "");
    format!(
        "{{\"code\":{},\"stdout\":{},\"stderr\":{},\"timed_out\":{}}}",
        code,
        crate::json::s(stdout),
        crate::json::s(stderr),
        timed_out
    )
}

/// Runs `cmd` with a time limit, keeping at most MAX_OUTPUT bytes of each stream.
pub fn run_limited(cmd: Command, limit: Duration) -> std::io::Result<(i32, String, String, bool)> {
    run_limited_with(cmd, limit, MAX_OUTPUT, None)
}

/// Runs `cmd` with a time limit and `input` on its stdin. Of each output stream it keeps
/// the first and the last `max_output / 2` bytes and says how many it left out between.
pub fn run_limited_with(
    mut cmd: Command,
    limit: Duration,
    max_output: usize,
    input: Option<String>,
) -> std::io::Result<(i32, String, String, bool)> {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // its own process group, so that a timeout also stops the compiler's children
        cmd.process_group(0);
    }
    let mut child = cmd
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    if let (Some(text), Some(mut w)) = (input, child.stdin.take()) {
        std::thread::spawn(move || {
            use std::io::Write;
            let _ = w.write_all(text.as_bytes()); // a program may stop reading early
        });
    }
    let half = (max_output / 2).max(1);
    let capture = move |mut r: Box<dyn Read + Send>| {
        std::thread::spawn(move || {
            let mut head = Vec::new();
            let mut tail = std::collections::VecDeque::new();
            let mut dropped = 0usize;
            let mut buf = [0u8; 8192];
            while let Ok(n) = r.read(&mut buf) {
                if n == 0 {
                    break;
                }
                let room = half.saturating_sub(head.len());
                head.extend_from_slice(&buf[..n.min(room)]);
                for &b in &buf[n.min(room)..n] {
                    if tail.len() == half {
                        tail.pop_front();
                        dropped += 1;
                    }
                    tail.push_back(b);
                }
            }
            if dropped > 0 {
                // start the kept end at a line boundary when one is near
                let t = tail.make_contiguous();
                if let Some(i) = t.iter().take(256).position(|&b| b == b'\n') {
                    tail.drain(..=i);
                    dropped += i + 1;
                }
            }
            let mut s = String::from_utf8_lossy(&head).to_string();
            if dropped > 0 {
                s.push_str(&format!(
                    "\n[... {} bytes of output left out ...]\n",
                    dropped
                ));
            }
            s.push_str(&String::from_utf8_lossy(tail.make_contiguous()));
            s
        })
    };
    let out = capture(Box::new(child.stdout.take().unwrap()));
    let err = capture(Box::new(child.stderr.take().unwrap()));
    let start = Instant::now();
    let mut timed_out = false;
    let status = loop {
        if let Some(s) = child.try_wait()? {
            break s;
        }
        if start.elapsed() > limit {
            timed_out = true;
            #[cfg(unix)]
            unsafe {
                kill(-(child.id() as i32), 9);
            }
            let _ = child.kill();
            break child.wait()?;
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let stdout = out.join().unwrap_or_default();
    let stderr = err.join().unwrap_or_default();
    Ok((status.code().unwrap_or(137), stdout, stderr, timed_out))
}

#[cfg(unix)]
unsafe extern "C" {
    fn kill(pid: i32, sig: i32) -> i32;
}
