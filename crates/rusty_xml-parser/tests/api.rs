//! rusty_xml-parser's own API (#101): one-shot, push and SAX parsing, the
//! well-formedness errors, DTDs and settings. The cross-entry-point matrix
//! is the facade's `entry_gates.rs`.

use rusty_xml_parser::{
    default_parse_options, xml_create_push_parser_ctxt, xml_parse_chunk, xml_parse_dtd,
    xml_read_memory, xml_read_memory_with, xml_sax_parse_memory, ParseSettings, XmlSaxParser,
    XML_ERR_ATTRIBUTE_REDEFINED, XML_ERR_DOCUMENT_EMPTY, XML_ERR_TAG_NAME_MISMATCH,
    XML_ERR_UNDECLARED_ENTITY, XML_PARSE_NOENT,
};
use rusty_xml_sax::{SaxEvent, SaxRecorder};

fn root_text(b: &[u8], opts: i32) -> String {
    let d = xml_read_memory(b, None, None, opts).unwrap();
    d.xml_node_get_content(d.xml_doc_get_root_element().unwrap())
}

#[test]
fn a_document_parses_to_a_tree() {
    let d = xml_read_memory(b"<r a='1'><e>t</e></r>", None, None, 0).unwrap();
    let r = d.xml_doc_get_root_element().unwrap();
    assert_eq!(d.name(r), "r");
    assert_eq!(d.xml_get_prop(r, "a").as_deref(), Some("1"));
    assert_eq!(d.xml_node_get_content(r), "t");
}

#[test]
fn well_formedness_errors_have_libxml2_codes() {
    let code = |b: &[u8]| xml_read_memory(b, None, None, 0).unwrap_err().code;
    assert_eq!(code(b""), XML_ERR_DOCUMENT_EMPTY);
    assert_eq!(code(b"<a></b>"), XML_ERR_TAG_NAME_MISMATCH);
    assert_eq!(code(b"<a x='1' x='2'/>"), XML_ERR_ATTRIBUTE_REDEFINED);
    assert_eq!(code(b"<a>&nope;</a>"), XML_ERR_UNDECLARED_ENTITY);
}

#[test]
fn internal_entities_expand_under_noent() {
    let b = b"<!DOCTYPE r [<!ENTITY e 'value'>]><r>&e;</r>";
    assert_eq!(
        root_text(b, default_parse_options() | XML_PARSE_NOENT),
        "value"
    );
}

#[test]
fn push_in_chunks_matches_one_shot() {
    let b = b"<r><a x='1'>text &amp; more</a><b/></r>";
    let whole = xml_read_memory(b, None, None, 0).unwrap();
    let mut ctxt = xml_create_push_parser_ctxt(&[], None, None, 0);
    for ch in b.chunks(3) {
        xml_parse_chunk(&mut ctxt, ch, 0).unwrap();
    }
    let pushed = xml_parse_chunk(&mut ctxt, &[], 1).unwrap().unwrap();
    let text =
        |d: &rusty_xml_tree::XmlDoc| d.xml_node_get_content(d.xml_doc_get_root_element().unwrap());
    assert_eq!(text(&pushed), text(&whole));
}

#[test]
fn sax_events_and_a_reused_parser_agree() {
    let b = b"<p:r xmlns:p='u'><e>x</e></p:r>";
    let mut one = SaxRecorder::new();
    xml_sax_parse_memory(b, 0, &mut one).unwrap();
    let starts = one
        .events
        .iter()
        .filter(|e| matches!(e, SaxEvent::StartElementNs { .. }))
        .count();
    assert_eq!(starts, 2);
    let mut p = XmlSaxParser::new();
    for _ in 0..3 {
        let mut again = SaxRecorder::new();
        p.parse_memory(b, 0, &mut again).unwrap();
        assert_eq!(again.events, one.events);
    }
}

#[test]
fn the_depth_cap_is_a_setting() {
    let deep = format!("{}{}", "<e>".repeat(20), "</e>".repeat(20));
    let capped = ParseSettings::new().with_max_depth(10);
    assert!(xml_read_memory_with(deep.as_bytes(), None, None, 0, &capped).is_err());
    assert!(xml_read_memory_with(deep.as_bytes(), None, None, 0, &ParseSettings::new()).is_ok());
}

#[test]
fn an_external_dtd_parses() {
    let dtd = xml_parse_dtd(b"<!ELEMENT r (#PCDATA)>\n<!ENTITY e 'v'>\n", None, None).unwrap();
    assert_eq!(dtd.entities.get("e").map(String::as_str), Some("v"));
}
