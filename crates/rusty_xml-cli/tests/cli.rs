//! rxmlint, the CLI (#101): exit codes, output and the options CI relies on.

use std::io::Write;
use std::process::{Command, Stdio};

fn rxmlint(args: &[&str], stdin: &[u8]) -> (i32, String, String) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_rxmlint"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("runs rxmlint");
    child.stdin.take().unwrap().write_all(stdin).unwrap();
    let out = child.wait_with_output().unwrap();
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn a_well_formed_document_succeeds_quietly() {
    let (code, out, err) = rxmlint(&["--noout", "-"], b"<r><a/></r>");
    assert_eq!(code, 0, "{err}");
    assert!(out.is_empty(), "{out}");
}

#[test]
fn a_malformed_document_fails_with_xmllints_code() {
    let (code, _, err) = rxmlint(&["--noout", "-"], b"<r><a></r>");
    // 4, as the pinned xmllint exits on a parse error.
    assert_eq!(code, 4, "{err}");
    assert!(!err.is_empty());
}

#[test]
fn the_document_is_echoed_and_xpath_evaluates() {
    let (code, out, _) = rxmlint(&["-"], b"<r><a>1</a></r>");
    assert_eq!(code, 0);
    assert!(out.contains("<r><a>1</a></r>"), "{out}");
    let (code, out, _) = rxmlint(&["--xpath", "count(//a)", "-"], b"<r><a/><a/></r>");
    assert_eq!(code, 0);
    assert_eq!(out.trim(), "2");
}

/// CI's smoke command, on the repository's sample document.
#[test]
fn the_ci_sample_parses() {
    let title = concat!(env!("CARGO_MANIFEST_DIR"), "/../../corpora/title.xml");
    let (code, _, err) = rxmlint(&["--noout", title], b"");
    assert_eq!(code, 0, "{err}");
}
