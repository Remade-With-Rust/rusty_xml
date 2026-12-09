//! Helpers the gate files share: the oracle, temporary files, SAX event
//! capture and XPath result files (#102).

#![allow(dead_code)]

use rusty_xml::{default_parse_options, xml_sax_parse_memory, SaxRecorder, XmlDoc};
use std::path::PathBuf;
use std::process::Command;

pub fn workspace_root() -> PathBuf {
    let mut p = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    p.pop();
    p.pop();
    p
}

pub fn oracle_bin() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("RUSTY_XML_ORACLE") {
        let pb = PathBuf::from(p);
        if pb.exists() {
            return Some(pb);
        }
    }
    let mut p = workspace_root();
    p.push("oracle");
    p.push("bin");
    if cfg!(windows) {
        p.push("xmllint.exe");
    } else {
        p.push("xmllint");
    }
    if p.exists() {
        Some(p)
    } else {
        None
    }
}

pub fn our_sax(xml: &[u8]) -> (SaxRecorder, Result<XmlDoc, rusty_xml::XmlError>) {
    let mut rec = SaxRecorder::new();
    let doc = xml_sax_parse_memory(xml, default_parse_options(), &mut rec);
    (rec, doc)
}

pub fn c_sax(xml: &[u8]) -> Option<String> {
    let oracle = oracle_bin()?;
    let dir = tempfile_dir();
    let f = dir.join(format!(
        "in-{:?}-{}.xml",
        std::thread::current().id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::write(&f, xml).ok()?;
    let out = Command::new(&oracle)
        .args(["--sax", f.to_str()?])
        .output()
        .ok()?;
    let _ = std::fs::remove_file(&f);
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

pub fn tempfile_dir() -> PathBuf {
    let p = std::env::temp_dir().join("rusty_xml-gates");
    let _ = std::fs::create_dir_all(&p);
    p
}

pub fn assert_sax_matches_oracle(xml: &[u8]) {
    let (rec, result) = our_sax(xml);
    assert!(
        result.is_ok(),
        "parse failed for {:?}: {:?}",
        std::str::from_utf8(xml),
        result.err()
    );
    let ours = rec.to_xmllint_debug(xml);
    if let Some(c) = c_sax(xml) {
        assert_eq!(
            ours,
            c,
            "SAX dump mismatch for {:?}",
            std::str::from_utf8(xml)
        );
    }
}

pub fn sax_events_of(xml: &[u8]) -> SaxRecorder {
    let (rec, r) = our_sax(xml);
    r.expect("well-formed");
    rec
}

pub fn core_events(rec: &SaxRecorder) -> Vec<rusty_xml::SaxEvent> {
    rec.events
        .iter()
        .filter(|e| {
            !matches!(
                e,
                rusty_xml::SaxEvent::SetDocumentLocator
                    | rusty_xml::SaxEvent::StartDocument
                    | rusty_xml::SaxEvent::EndDocument
            )
        })
        .cloned()
        .collect()
}

pub fn xpath_result_blocks(text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for chunk in text.split("========================") {
        let chunk = chunk.trim();
        if chunk.is_empty() {
            continue;
        }
        let Some(rest) = chunk.strip_prefix("Expression:") else {
            continue;
        };
        let rest = rest.trim_start();
        let Some((expr, dump)) = rest.split_once('\n') else {
            continue;
        };
        out.push((expr.trim().to_string(), dump.trim_start().to_string()));
    }
    out
}
