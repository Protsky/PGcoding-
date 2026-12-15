//! `pg test --coverage` (and `pg run --coverage`): line coverage of the program's own
//! source files.
//!
//! The program is built by GCC with `--coverage`; debug builds carry `#line` markers, so
//! gcov counts each PG line. A line counts as covered when any of the C code generated
//! for it ran. The report lists each file's covered lines and the ranges never run, and
//! `pg-coverage.lcov` ($PG_COVERAGE_OUT) holds the counts in LCOV format for editors and
//! coverage services.

use crate::json::{self, Json};
use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;

/// Runs gcov on the `.gcda` files in `build_dir` and prints the report.
pub fn report(build_dir: &Path, file_names: &[String]) -> Result<(), String> {
    let gcda: Vec<_> = std::fs::read_dir(build_dir)
        .map_err(|e| e.to_string())?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "gcda"))
        .collect();
    if gcda.is_empty() {
        return Err("the program wrote no coverage data (is the C compiler GCC?)".into());
    }
    let gcov = std::env::var("PG_GCOV").unwrap_or_else(|_| "gcov".into());
    let out = Command::new(&gcov)
        .args(["--json-format", "--stdout"])
        .arg("-o")
        .arg(build_dir)
        .args(&gcda)
        .current_dir(build_dir)
        .output()
        .map_err(|e| format!("cannot run `{}`: {}", gcov, e))?;
    if !out.status.success() {
        return Err(format!(
            "`{}` failed: {}",
            gcov,
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    // the program's own files: not the prelude, the std modules or generated code
    let own =
        |f: &str| !f.starts_with('<') && f.ends_with(".pg") && file_names.iter().any(|n| n == f);
    let mut lines: BTreeMap<String, BTreeMap<u64, u64>> = BTreeMap::new();
    for doc in String::from_utf8_lossy(&out.stdout).lines() {
        let Ok(j) = json::parse(doc) else { continue };
        let Json::Arr(files) = j.get("files") else {
            continue;
        };
        for f in files {
            let Some(name) = f.get("file").str() else {
                continue;
            };
            if !own(name) {
                continue;
            }
            let Json::Arr(ls) = f.get("lines") else {
                continue;
            };
            let entry = lines.entry(name.to_string()).or_default();
            for l in ls {
                let (Some(n), Some(c)) = (l.get("line_number").num(), l.get("count").num()) else {
                    continue;
                };
                let e = entry.entry(n as u64).or_insert(0);
                *e = (*e).max(c as u64);
            }
        }
    }
    if lines.is_empty() {
        return Err("no line of the program's own files was compiled".into());
    }
    let mut text = String::from("\ncoverage (lines of code run at least once):\n");
    let mut lcov = String::new();
    let (mut all_hit, mut all_total) = (0usize, 0usize);
    let cwd = std::env::current_dir().ok();
    for (file, ls) in &lines {
        let shown = cwd
            .as_ref()
            .and_then(|d| Path::new(file).strip_prefix(d).ok())
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|| file.clone());
        let total = ls.len();
        let hit = ls.values().filter(|c| **c > 0).count();
        all_hit += hit;
        all_total += total;
        let missed: Vec<u64> = ls
            .iter()
            .filter(|(_, c)| **c == 0)
            .map(|(l, _)| *l)
            .collect();
        text.push_str(&format!(
            "  {}  {}/{} lines  {:.1}%{}\n",
            shown,
            hit,
            total,
            100.0 * hit as f64 / total.max(1) as f64,
            if missed.is_empty() {
                String::new()
            } else {
                format!("  not run: {}", ranges(&missed))
            }
        ));
        lcov.push_str(&format!("SF:{}\n", file));
        for (l, c) in ls {
            lcov.push_str(&format!("DA:{},{}\n", l, c));
        }
        lcov.push_str(&format!("LH:{}\nLF:{}\nend_of_record\n", hit, total));
    }
    if lines.len() > 1 {
        text.push_str(&format!(
            "  total  {}/{} lines  {:.1}%\n",
            all_hit,
            all_total,
            100.0 * all_hit as f64 / all_total.max(1) as f64
        ));
    }
    let path = std::env::var("PG_COVERAGE_OUT").unwrap_or_else(|_| "pg-coverage.lcov".into());
    match std::fs::write(&path, lcov) {
        Ok(()) => text.push_str(&format!("  (LCOV data in {})\n", path)),
        Err(e) => text.push_str(&format!("  (cannot write {}: {})\n", path, e)),
    }
    print!("{}", text);
    Ok(())
}

/// `3, 7-9, 12`
fn ranges(ls: &[u64]) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < ls.len() {
        let start = ls[i];
        let mut end = start;
        while i + 1 < ls.len() && ls[i + 1] == end + 1 {
            i += 1;
            end = ls[i];
        }
        out.push(if start == end {
            start.to_string()
        } else {
            format!("{}-{}", start, end)
        });
        i += 1;
    }
    out.join(", ")
}
