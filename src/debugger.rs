//! `pg debug`: runs a debug build under gdb or lldb.
//!
//! Debug builds already carry what a debugger needs: `#line` markers map the C back to
//! the .pg source, and locals keep their PG names (`count_3`). This sets the debugger
//! up for PG: strings print as text, arrays show their length, the runtime's own
//! functions (`pg_add_i`, `pg_str_release`, ...) are stepped over, and the program
//! stops at the start of `main`.
//!
//! `$PG_DEBUGGER` picks `gdb` or `lldb` (default: lldb on macOS, otherwise gdb when
//! installed). `$PG_DEBUG_BATCH=FILE` runs the debugger commands in FILE and exits,
//! for scripts and tests.

use std::path::Path;
use std::process::{Command, ExitCode};

/// Functions of the runtime: `pg_` names without a module separator (`__`), and the
/// constructors of enum values.
const RUNTIME_FNS: &str = "^(pg_[^_]+(_[^_]+)*|mk_.*)$";

const GDB_PRINTERS: &str = r#"
import gdb

class PgStrPrinter:
    def __init__(self, v):
        self.v = v
    def to_string(self):
        if int(self.v) == 0:
            return "<null>"
        s = self.v.dereference()
        n = int(s["len"])
        data = s["data"].address.cast(gdb.lookup_type("char").pointer())
        return data.string(length=min(n, 4096))
    def display_hint(self):
        return "string"

class PgArrPrinter:
    def __init__(self, v):
        self.v = v
    def to_string(self):
        if int(self.v) == 0:
            return "<null>"
        return "[%d element(s)]" % int(self.v.dereference()["len"])

def pg_lookup(v):
    t = v.type
    if t.code == gdb.TYPE_CODE_TYPEDEF:
        t = t.strip_typedefs()
    if t.code != gdb.TYPE_CODE_PTR:
        return None
    name = str(v.type.target())
    if name == "PgStr":
        return PgStrPrinter(v)
    if name == "PgArr":
        return PgArrPrinter(v)
    return None

gdb.pretty_printers.append(pg_lookup)
"#;

pub fn launch(exe: &Path, dir: &Path, main_c: &str, args: &[std::ffi::OsString]) -> ExitCode {
    let which = std::env::var("PG_DEBUGGER").ok().unwrap_or_else(|| {
        let has = |d: &str| Command::new(d).arg("--version").output().is_ok();
        if cfg!(target_os = "macos") && has("lldb") || !has("gdb") {
            "lldb".into()
        } else {
            "gdb".into()
        }
    });
    let batch = std::env::var("PG_DEBUG_BATCH").ok();
    let mut cmd = if which.contains("lldb") {
        let script = dir.join("pg.lldb");
        let mut s = format!(
            "settings set target.process.thread.step-avoid-regexp {RUNTIME_FNS}\n\
             type summary add --summary-string \"${{var.data%s}}\" PgStr\n\
             type summary add --summary-string \"[${{var.len}} element(s)]\" PgArr\n\
             breakpoint set --name {main_c}\n\
             run\n"
        );
        if let Some(b) = &batch {
            s.push_str(&std::fs::read_to_string(b).unwrap_or_default());
            s.push_str("\nquit\n");
        }
        if std::fs::write(&script, s).is_err() {
            eprintln!("error: cannot write {}", script.display());
            return ExitCode::from(1);
        }
        let mut c = Command::new(&which);
        if batch.is_some() {
            c.arg("--batch");
        }
        c.arg("--source").arg(&script).arg("--").arg(exe).args(args);
        c
    } else {
        let script = dir.join("pg.gdb");
        let s = format!(
            "set breakpoint pending on\nset confirm off\nskip -rfunction {RUNTIME_FNS}\n\
             python\n{GDB_PRINTERS}\nend\nbreak {main_c}\nrun\n"
        );
        if std::fs::write(&script, s).is_err() {
            eprintln!("error: cannot write {}", script.display());
            return ExitCode::from(1);
        }
        let mut c = Command::new(&which);
        c.arg("-q");
        if batch.is_some() {
            c.arg("-batch");
        }
        c.arg("-x").arg(&script);
        if let Some(b) = &batch {
            c.arg("-x").arg(b);
        }
        c.arg("--args").arg(exe).args(args);
        c
    };
    match cmd.status() {
        Ok(s) => ExitCode::from(s.code().unwrap_or(1) as u8),
        Err(e) => {
            eprintln!("error: cannot run `{}`: {}", which, e);
            eprintln!("  = help: install gdb or lldb, or set PG_DEBUGGER");
            ExitCode::from(1)
        }
    }
}
