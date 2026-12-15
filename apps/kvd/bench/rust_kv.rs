// Baseline for the benchmark: the same GET/PUT/DELETE /kv/{key} API as kvd, in memory
// only (no log), with the Rust standard library: one thread per connection, a
// Mutex<HashMap>, HTTP/1.1 keep-alive and Content-Length bodies only.
//
//     rustc -O -o rust_kv bench/rust_kv.rs && ./rust_kv PORT_FILE
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::thread;

type Store = Arc<Mutex<(HashMap<String, (Arc<Vec<u8>>, u64)>, u64)>>;

fn reply(out: &mut TcpStream, status: u16, body: &[u8], etag: Option<u64>, head: bool) -> std::io::Result<()> {
    let reason = match status {
        200 => "OK",
        201 => "Created",
        204 => "No Content",
        400 => "Bad Request",
        _ => "Not Found",
    };
    let mut h = format!("HTTP/1.1 {} {}\r\nContent-Length: {}\r\n", status, reason, body.len());
    if let Some(v) = etag {
        h.push_str(&format!("ETag: \"{}\"\r\n", v));
    }
    h.push_str("\r\n");
    let mut buf = h.into_bytes();
    if !head {
        buf.extend_from_slice(body);
    }
    out.write_all(&buf)
}

fn serve(stream: TcpStream, store: Store) -> std::io::Result<()> {
    let mut out = stream.try_clone()?;
    let mut rd = BufReader::new(stream);
    loop {
        let mut line = String::new();
        if rd.read_line(&mut line)? == 0 {
            return Ok(());
        }
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() != 3 {
            return reply(&mut out, 400, b"bad request line", None, false);
        }
        let (method, target) = (parts[0].to_string(), parts[1].to_string());
        let mut len = 0usize;
        let mut close = false;
        loop {
            let mut h = String::new();
            if rd.read_line(&mut h)? == 0 {
                return Ok(());
            }
            let h = h.trim_end();
            if h.is_empty() {
                break;
            }
            if let Some((k, v)) = h.split_once(':') {
                let k = k.trim().to_ascii_lowercase();
                if k == "content-length" {
                    len = v.trim().parse().unwrap_or(0);
                } else if k == "connection" && v.trim().eq_ignore_ascii_case("close") {
                    close = true;
                }
            }
        }
        let mut body = vec![0u8; len];
        rd.read_exact(&mut body)?;
        let key = match target.strip_prefix("/kv/") {
            Some(k) if !k.is_empty() => k.to_string(),
            _ => {
                reply(&mut out, 404, b"not found", None, false)?;
                continue;
            }
        };
        match method.as_str() {
            "GET" | "HEAD" => {
                let e = store.lock().unwrap().0.get(&key).cloned();
                match e {
                    Some((v, ver)) => reply(&mut out, 200, &v, Some(ver), method == "HEAD")?,
                    None => reply(&mut out, 404, b"not found", None, false)?,
                }
            }
            "PUT" => {
                let (new, ver) = {
                    let mut s = store.lock().unwrap();
                    s.1 += 1;
                    let ver = s.1;
                    (s.0.insert(key, (Arc::new(body), ver)).is_none(), ver)
                };
                reply(&mut out, if new { 201 } else { 200 }, b"", Some(ver), false)?;
            }
            "DELETE" => {
                let found = store.lock().unwrap().0.remove(&key).is_some();
                reply(&mut out, if found { 204 } else { 404 }, b"", None, false)?;
            }
            _ => reply(&mut out, 400, b"bad method", None, false)?,
        }
        if close {
            return Ok(());
        }
    }
}

fn main() {
    let port_file = std::env::args().nth(1).expect("usage: rust_kv PORT_FILE");
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    std::fs::write(&port_file, format!("{}\n", l.local_addr().unwrap().port())).unwrap();
    let store: Store = Arc::new(Mutex::new((HashMap::new(), 0)));
    for s in l.incoming() {
        if let Ok(s) = s {
            let st = store.clone();
            thread::spawn(move || {
                let _ = serve(s, st);
            });
        }
    }
}
