//! rusty_xml-html's own API (#101): implied elements, entities, the nesting
//! cap and the encoding options. The libxml2 tree-shape fixtures run in the
//! facade (`html_fixtures.rs`, `html_libxml2.rs`).

use rusty_xml_html::{
    decode_html_text, html_entity, html_read_memory, html_read_memory_with, ParseSettings,
    HTML_MAX_DEPTH_DEFAULT, HTML_PARSE_IGNORE_ENC, HTML_PARSE_NOIMPLIED,
};
use rusty_xml_tree::{Walk, XmlDoc};

fn elements(d: &XmlDoc) -> Vec<String> {
    let mut out = Vec::new();
    d.walk(
        rusty_xml_tree::NodeId(0),
        |n| {
            if d.node(n).kind == rusty_xml_tree::NodeKind::Element {
                out.push(d.name(n).to_string());
            }
            Walk::Descend
        },
        |_| {},
    );
    out
}

#[test]
fn html_and_body_are_implied() {
    let d = html_read_memory(b"<p>hi", None, None, 0).unwrap();
    assert_eq!(elements(&d), ["html", "body", "p"]);
    let d = html_read_memory(b"<p>hi", None, None, HTML_PARSE_NOIMPLIED).unwrap();
    assert_eq!(elements(&d), ["p"]);
}

#[test]
fn a_block_element_closes_an_open_paragraph() {
    let d = html_read_memory(b"<p>one<div>two</div>", None, None, 0).unwrap();
    assert_eq!(elements(&d), ["html", "body", "p", "div"]);
}

#[test]
fn entities_decode() {
    assert_eq!(html_entity("eacute"), Some("é"));
    assert_eq!(html_entity("nosuch"), None);
    assert_eq!(decode_html_text("caf&eacute; &amp; &#233;"), "café & é");
    let d = html_read_memory(b"<p>a&nbsp;b</p>", None, None, 0).unwrap();
    let p = d.xml_doc_get_root_element().unwrap();
    assert_eq!(d.xml_node_get_content(p), "a\u{a0}b");
}

#[test]
fn the_nesting_cap_defaults_to_libxml2s_and_is_a_setting() {
    assert_eq!(HTML_MAX_DEPTH_DEFAULT, 256);
    let deep = format!("{}x", "<div>".repeat(300));
    let d = html_read_memory(deep.as_bytes(), None, None, 0).unwrap();
    assert!(d.warnings.iter().any(|w| w.contains("Excessive depth")));
    let all = ParseSettings::new().with_max_depth(-1);
    let d = html_read_memory_with(deep.as_bytes(), None, None, 0, &all).unwrap();
    assert!(d.warnings.is_empty());
}

/// The `encoding` argument and HTML_PARSE_IGNORE_ENC stop a `<meta>` charset
/// from deciding (#84).
#[test]
fn the_encoding_options() {
    let text = |b: &[u8], enc: Option<&str>, opts: i32| {
        let d = html_read_memory(b, None, enc, opts).unwrap();
        d.xml_node_get_content(d.xml_doc_get_root_element().unwrap())
    };
    let meta: &[u8] = b"<meta charset=\"utf-8\"><p>\xe9</p>";
    assert_eq!(text(meta, None, HTML_PARSE_IGNORE_ENC), "é");
    let meta: &[u8] = b"<meta charset=\"iso-8859-1\"><p>\xc3\xa9</p>";
    assert_eq!(text(meta, Some("UTF-8"), 0), "é");
}
