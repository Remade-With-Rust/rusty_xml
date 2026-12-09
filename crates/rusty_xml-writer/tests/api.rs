//! rusty_xml-writer's own API (#101): escaping, the save options, node dumps
//! and the text writer.

use rusty_xml_parser::xml_read_memory;
use rusty_xml_writer::{
    xml_new_text_writer_memory, xml_node_dump, xml_save_doc, XML_SAVE_FORMAT, XML_SAVE_NO_DECL,
    XML_SAVE_NO_EMPTY,
};

fn save(src: &str, opts: i32) -> String {
    let d = xml_read_memory(src.as_bytes(), None, None, 0).unwrap();
    String::from_utf8(xml_save_doc(&d, opts)).unwrap()
}

#[test]
fn text_and_attributes_are_escaped() {
    let out = save("<r a='&lt;&quot;&amp;'>&lt;&amp;&gt;</r>", XML_SAVE_NO_DECL);
    assert_eq!(out, "<r a=\"&lt;&quot;&amp;\">&lt;&amp;&gt;</r>\n");
}

#[test]
fn the_save_options() {
    assert_eq!(save("<r/>", 0), "<?xml version=\"1.0\"?>\n<r/>\n");
    assert_eq!(save("<r/>", XML_SAVE_NO_DECL), "<r/>\n");
    assert_eq!(
        save("<r/>", XML_SAVE_NO_DECL | XML_SAVE_NO_EMPTY),
        "<r></r>\n"
    );
    assert_eq!(
        save("<r><a><b/></a></r>", XML_SAVE_NO_DECL | XML_SAVE_FORMAT),
        "<r>\n  <a>\n    <b/>\n  </a>\n</r>\n"
    );
}

/// Saving and parsing again gives the same document.
#[test]
fn a_saved_document_parses_back_the_same() {
    let src = "<p:r xmlns:p='u' a='1'><!--c--><?pi d?><![CDATA[x<y]]>t</p:r>";
    let once = save(src, 0);
    assert_eq!(save(&once, 0), once);
}

#[test]
fn a_node_dumps_alone() {
    let d = xml_read_memory(b"<r><a x='1'>t</a><b/></r>", None, None, 0).unwrap();
    let r = d.xml_doc_get_root_element().unwrap();
    let a = d.first_child(r).unwrap();
    assert_eq!(
        String::from_utf8(xml_node_dump(&d, a, 0)).unwrap(),
        "<a x=\"1\">t</a>"
    );
}

#[test]
fn the_text_writer_builds_a_document() {
    let mut w = xml_new_text_writer_memory();
    w.start_document(Some("1.0"), None, None).unwrap();
    w.start_element("r").unwrap();
    w.write_attribute("a", "<1>").unwrap();
    w.write_string("x & y").unwrap();
    w.end_element().unwrap();
    w.end_document().unwrap();
    let out = w.as_str().to_string();
    assert!(out.starts_with("<?xml version=\"1.0\"?>"), "{out}");
    assert!(out.contains("<r a=\"&lt;1&gt;\">x &amp; y</r>"), "{out}");
    let back = xml_read_memory(out.as_bytes(), None, None, 0).unwrap();
    assert_eq!(
        back.xml_node_get_content(back.xml_doc_get_root_element().unwrap()),
        "x & y"
    );
}
