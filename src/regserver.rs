//! `pg registry serve DIR`: a package registry over HTTP. Clients name it
//! `sparse+http://host:port` (or `sparse+https://...` behind a TLS proxy). Files are
//! served as they are stored: `index/NAME.toml` and `pkg/NAME/NAME-VERSION.pgpkg`.
//! Changes arrive as `POST /api/v1/update/NAME`, and `registry::apply_update` accepts
//! only those that extend the package's signed history, so the server needs no accounts:
//! an owner's signing key is the credential.

use crate::playground::{read_request, respond};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

const MAX_UPLOAD: usize = 32 * 1024 * 1024;

pub fn run(args: &[String]) -> std::process::ExitCode {
    let mut dir: Option<PathBuf> = None;
    let mut port = 8090u16;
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
            a if dir.is_none() && !a.starts_with('-') => dir = Some(PathBuf::from(a)),
            a => {
                eprintln!(
                    "unknown option `{}` (pg registry serve DIR [--port N] [--host H])",
                    a
                );
                return std::process::ExitCode::from(2);
            }
        }
        i += 1;
    }
    let Some(dir) = dir else {
        eprintln!("usage: pg registry serve DIR [--port N] [--host H]");
        return std::process::ExitCode::from(2);
    };
    if let Err(e) = std::fs::create_dir_all(&dir) {
        eprintln!("error: {}: {}", dir.display(), e);
        return std::process::ExitCode::from(1);
    }
    let listener = match TcpListener::bind((host.as_str(), port)) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("error: cannot listen on {}:{}: {}", host, port, e);
            return std::process::ExitCode::from(1);
        }
    };
    println!(
        "PG registry for {} on http://{}:{}/ (use it as registry = \"sparse+http://{}:{}\")",
        dir.display(),
        host,
        port,
        host,
        port
    );
    let dir = Arc::new(dir);
    let writing = Arc::new(Mutex::new(()));
    for conn in listener.incoming() {
        let Ok(stream) = conn else { continue };
        let (dir, writing) = (dir.clone(), writing.clone());
        std::thread::spawn(move || {
            let _ = handle(stream, &dir, &writing);
        });
    }
    std::process::ExitCode::SUCCESS
}

fn handle(mut stream: TcpStream, dir: &Path, writing: &Mutex<()>) -> std::io::Result<()> {
    let req = match read_request(&mut stream, MAX_UPLOAD) {
        Ok(r) => r,
        Err(_) => {
            return respond(
                &mut stream,
                "413 Payload Too Large",
                "text/plain",
                b"too large",
            );
        }
    };
    let path = req.path.split('?').next().unwrap_or("/").to_string();
    if req.method == "POST" {
        let Some(name) = path.strip_prefix("/api/v1/update/") else {
            return respond(&mut stream, "404 Not Found", "text/plain", b"not found");
        };
        let result = {
            let _guard = writing.lock().unwrap_or_else(|e| e.into_inner());
            crate::registry::apply_update(dir, name, &req.body)
        };
        return match result {
            Ok(msg) => {
                eprintln!("{}", msg);
                respond(&mut stream, "200 OK", "text/plain", msg.as_bytes())
            }
            Err(e) => respond(&mut stream, "400 Bad Request", "text/plain", e.as_bytes()),
        };
    }
    if req.method != "GET" && req.method != "HEAD" {
        return respond(
            &mut stream,
            "405 Method Not Allowed",
            "text/plain",
            b"method not allowed",
        );
    }
    if path == "/" {
        return respond(
            &mut stream,
            "200 OK",
            "text/html; charset=utf-8",
            front_page(dir).as_bytes(),
        );
    }
    let rel = path.trim_start_matches('/');
    let allowed = (rel.starts_with("index/")
        && rel.ends_with(".toml")
        && rel.matches('/').count() == 1)
        || (rel.starts_with("pkg/") && rel.ends_with(".pgpkg") && rel.matches('/').count() == 2);
    if !allowed || rel.split('/').any(|c| c.is_empty() || c.starts_with('.')) {
        return respond(&mut stream, "404 Not Found", "text/plain", b"not found");
    }
    match std::fs::read(dir.join(rel)) {
        Ok(bytes) => {
            let ctype = if rel.ends_with(".toml") {
                "text/plain; charset=utf-8"
            } else {
                "application/octet-stream"
            };
            respond(&mut stream, "200 OK", ctype, &bytes)
        }
        Err(_) => respond(&mut stream, "404 Not Found", "text/plain", b"not found"),
    }
}

fn front_page(dir: &Path) -> String {
    let esc = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;");
    let mut rows = String::new();
    for (name, latest, releases, owners) in crate::registry::listing(dir) {
        rows.push_str(&format!(
            "<tr><td><a href=\"index/{n}.toml\">{n}</a></td><td>{}</td><td>{}</td><td>{}</td></tr>\n",
            esc(&latest),
            releases,
            owners,
            n = esc(&name)
        ));
    }
    let body = format!(
        "<h1>PG package registry</h1>\n<p>Add a package with <code>pg add NAME --version 1.0.0 --registry sparse+URL</code>, where URL is this server's address. Every release is signed by its owners; the server cannot alter or forge one.</p>\n<table>\n<tr><th>Package</th><th>Latest</th><th>Releases</th><th>Owners</th></tr>\n{}</table>\n",
        if rows.is_empty() {
            "<tr><td colspan=4>no packages yet</td></tr>\n".to_string()
        } else {
            rows
        }
    );
    format!(
        "<!DOCTYPE html>\n<html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\"><title>PG package registry</title><style>{}</style></head><body><main>{}</main></body></html>\n",
        crate::site::CSS,
        body
    )
}
