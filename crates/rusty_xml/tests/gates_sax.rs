//! SAX events against the oracle, and the paths that must give the same events (no-tree, round trip).
//!
//! Split from `gates.rs` by area (#102); the tests are unchanged.

mod common;

use common::{assert_sax_matches_oracle, core_events, sax_events_of, workspace_root};

use rusty_xml::{
    default_parse_options, xml_is_char, xml_read_memory, xml_save_doc, xml_sax_parse_memory,
    SaxRecorder, XML_ERR_DOCUMENT_EMPTY, XML_ERR_TAG_NOT_FINISHED, XML_ERR_UNDECLARED_ENTITY,
};

#[test]
fn chvalid_bmp_via_facade() {
    let dump = std::fs::read(workspace_root().join("corpora/xmlIsChar-bmp.bin")).unwrap();
    assert_eq!(dump.len(), 65536);
    for i in 0u32..=0xffff {
        assert_eq!(xml_is_char(i), dump[i as usize] != 0, "{i:#x}");
    }
}

#[test]
fn sax_empty_element() {
    assert_sax_matches_oracle(b"<a/>");
}

#[test]
fn sax_with_xml_decl() {
    assert_sax_matches_oracle(br#"<?xml version="1.0"?><a/>"#);
}

#[test]
fn sax_comment() {
    assert_sax_matches_oracle(b"<a><!--c--></a>");
}

#[test]
fn sax_pi() {
    assert_sax_matches_oracle(b"<a><?pi data?></a>");
}

#[test]
fn sax_cdata() {
    assert_sax_matches_oracle(b"<a><![CDATA[x]]></a>");
}

#[test]
fn sax_predefined_entities_not_coalesced() {
    assert_sax_matches_oracle(b"<a>&lt;&amp;</a>");
}

#[test]
fn sax_prefixed_ns() {
    assert_sax_matches_oracle(br#"<n:e xmlns:n="u"/>"#);
}

#[test]
fn sax_default_ns_relative_uri_warning() {
    assert_sax_matches_oracle(br#"<e xmlns="u"/>"#);
}

#[test]
fn sax_whitespace_text() {
    assert_sax_matches_oracle(b"<a>\n  <b/>\n</a>");
}

#[test]
fn sax_attr() {
    assert_sax_matches_oracle(br#"<a b="c"/>"#);
}

#[test]
fn not_wf_unclosed() {
    let err = xml_read_memory(b"<a>", None, None, default_parse_options()).unwrap_err();
    assert!(
        err.code == XML_ERR_TAG_NOT_FINISHED || err.code == XML_ERR_DOCUMENT_EMPTY,
        "code {}",
        err.code
    );
}

#[test]
fn undeclared_entity() {
    let err = xml_read_memory(b"<a>&foo;</a>", None, None, default_parse_options()).unwrap_err();
    assert_eq!(err.code, XML_ERR_UNDECLARED_ENTITY);
}

#[test]
fn roundtrip_parse_write_parse_event_exact() {
    let fixtures: &[&[u8]] = &[
        b"<a/>",
        b"<a>x</a>",
        b"<a><!--c--></a>",
        b"<a><?pi data?></a>",
        b"<a><![CDATA[x]]></a>",
        b"<a>&lt;&amp;</a>",
        br#"<n:e xmlns:n="http://example.com/n"/>"#,
        b"<a><b/></a>",
        b"<a b=\"c\">z</a>",
    ];
    for xml in fixtures {
        let first = sax_events_of(xml);
        let doc = xml_read_memory(xml, None, None, default_parse_options()).unwrap();
        let written = xml_save_doc(&doc, 0);
        let second = sax_events_of(&written);
        assert_eq!(
            core_events(&first),
            core_events(&second),
            "round-trip events for {:?}",
            std::str::from_utf8(xml)
        );
    }
}

/// Every entry point in this library materialised the whole document, including
/// the ones whose job is streaming: `xml_sax_parse_memory` built a full tree and
/// discarded it. XML_PARSE_NO_TREE lets a consumer that only wants events skip
/// it. The event stream must be IDENTICAL either way -- that is the whole
/// contract.
#[test]
fn no_tree_mode_delivers_identical_events() {
    let root = workspace_root();
    for name in [
        "slashdot.xml",
        "big-300k.xml",
        "big-attr.xml",
        "svg-lite.xml",
    ] {
        let p = root.join("corpora").join(name);
        if !p.exists() {
            continue;
        }
        let xml = std::fs::read(&p).unwrap();
        let opts = default_parse_options();

        let mut with_tree = SaxRecorder::new();
        let d1 = xml_sax_parse_memory(&xml, opts, &mut with_tree).unwrap();
        let mut no_tree = SaxRecorder::new();
        let d2 =
            xml_sax_parse_memory(&xml, opts | rusty_xml::XML_PARSE_NO_TREE, &mut no_tree).unwrap();

        assert_eq!(
            with_tree.to_xmllint_debug(&xml),
            no_tree.to_xmllint_debug(&xml),
            "{name}: NO_TREE changed the event stream"
        );
        assert!(
            d2.len() < d1.len(),
            "{name}: NO_TREE should build fewer nodes ({} vs {})",
            d2.len(),
            d1.len()
        );
    }
}
