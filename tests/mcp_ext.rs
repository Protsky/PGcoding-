//! MCP resources: the language card and the documentation are served by `pg mcp`,
//! and the card is part of the server's instructions.

use std::io::Write;
use std::process::{Command, Stdio};

fn session(lines: &[&str]) -> Vec<String> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_pg"))
        .arg("mcp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    {
        let stdin = child.stdin.as_mut().unwrap();
        for l in lines {
            writeln!(stdin, "{}", l).unwrap();
        }
    }
    let out = child.wait_with_output().unwrap();
    String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .map(|s| s.to_string())
        .collect()
}

#[test]
fn card_in_instructions_and_resources() {
    let r = session(&[
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
        r#"{"jsonrpc":"2.0","id":2,"method":"resources/list"}"#,
        r#"{"jsonrpc":"2.0","id":3,"method":"resources/read","params":{"uri":"pg://docs/card"}}"#,
        r#"{"jsonrpc":"2.0","id":4,"method":"resources/read","params":{"uri":"pg://nothing"}}"#,
    ]);
    assert_eq!(r.len(), 4, "{:?}", r);
    assert!(r[0].contains(r#""resources":{}"#), "{}", r[0]);
    assert!(
        r[0].contains("PG in one page"),
        "the card is in the instructions"
    );
    for uri in ["card", "agents", "spec", "prelude", "errors"] {
        assert!(r[1].contains(&format!("pg://docs/{}", uri)), "{}", r[1]);
    }
    assert!(
        r[2].contains("Rules that differ from other languages"),
        "{}",
        r[2]
    );
    assert!(r[3].contains(r#""code":-32002"#), "{}", r[3]);
}
