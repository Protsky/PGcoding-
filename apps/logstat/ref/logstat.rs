// The same analysis in Rust (standard library only), for the speed comparison.
use std::collections::HashMap;

fn digits(s: &str) -> bool { !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()) }

fn normalize(p: &str) -> String {
    let p = p.split('?').next().unwrap();
    p.split('/').map(|s| if digits(s) { ":id" } else { s }).collect::<Vec<_>>().join("/")
}

struct Rec<'a> { ip: &'a str, hour: usize, path: String, status: i64, bytes: i64, lat: f64 }

fn parse(line: &str) -> Option<Rec<'_>> {
    let sp: Vec<&str> = line.split(' ').collect();
    if sp.len() != 11 || !sp[3].starts_with('[') || !sp[5].starts_with('"') || !sp[7].ends_with('"') { return None; }
    let ts = &sp[3][1..];
    if ts.len() != 20 || !digits(&ts[12..14]) { return None; }
    let hour: usize = ts[12..14].parse().ok()?;
    if hour > 23 || sp[8].len() != 3 || !digits(sp[8]) { return None; }
    if sp[9] != "-" && !digits(sp[9]) { return None; }
    let lat: f64 = sp[10].parse().ok()?;
    if !(lat >= 0.0 && lat.is_finite()) { return None; }
    Some(Rec { ip: sp[0], hour, path: normalize(sp[6]), status: sp[8].parse().ok()?,
               bytes: if sp[9] == "-" { 0 } else { sp[9].parse().ok()? }, lat })
}

fn top<K: Ord + Clone>(m: &HashMap<K, i64>, k: usize) -> Vec<(K, i64)> {
    let mut v: Vec<(K, i64)> = m.iter().map(|(a, b)| (a.clone(), *b)).collect();
    v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    v.truncate(k);
    v
}

fn main() {
    let text = std::fs::read_to_string(std::env::args().nth(1).unwrap()).unwrap();
    let mut lines: Vec<&str> = text.split('\n').collect();
    if lines.last() == Some(&"") { lines.pop(); }
    let (mut bad, mut bytes) = (0, 0i64);
    let mut status: HashMap<i64, i64> = HashMap::new();
    let mut paths: HashMap<String, i64> = HashMap::new();
    let mut ips: HashMap<String, i64> = HashMap::new();
    let mut hours = [0i64; 24];
    let mut lats: Vec<f64> = Vec::new();
    for l in &lines {
        match parse(l) {
            None => bad += 1,
            Some(r) => {
                *status.entry(r.status).or_insert(0) += 1;
                *paths.entry(r.path).or_insert(0) += 1;
                *ips.entry(r.ip.to_string()).or_insert(0) += 1;
                hours[r.hour] += 1;
                bytes += r.bytes;
                lats.push(r.lat);
            }
        }
    }
    lats.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let pct = |p: f64| if lats.is_empty() { 0.0 } else { lats[((p * lats.len() as f64).ceil() as i64 - 1).max(0) as usize] };
    let mut out = format!("lines {}\nmalformed {}\nbytes {}\n", lines.len(), bad, bytes);
    let mut st: Vec<_> = status.into_iter().collect();
    st.sort();
    for (k, v) in st { out += &format!("status {} {}\n", k, v); }
    out += "top paths\n";
    for (k, v) in top(&paths, 10) { out += &format!("  {} {}\n", v, k); }
    out += "top ips\n";
    for (k, v) in top(&ips, 5) { out += &format!("  {} {}\n", v, k); }
    out += "hours\n";
    for (h, c) in hours.iter().enumerate() { out += &format!("  {:02} {}\n", h, c); }
    out += &format!("latency p50 {:.4} p95 {:.4} p99 {:.4}\n", pct(0.5), pct(0.95), pct(0.99));
    print!("{}", out);
}
