//! rusty_xml-reader's own API (#101): the `xmlTextReader` node sequence,
//! depths, attributes and empty elements.

use rusty_xml_reader::{ReaderType, XmlTextReader};

#[test]
fn the_node_sequence() {
    let mut r =
        XmlTextReader::xml_reader_for_memory(b"<r a='1'><e>t</e><f/></r>", None, None, 0).unwrap();
    let mut seen = Vec::new();
    while r.read() == 1 {
        seen.push((r.node_type(), r.name().unwrap_or_default(), r.depth()));
    }
    assert_eq!(
        seen,
        [
            (ReaderType::Element, "r".to_string(), 0),
            (ReaderType::Element, "e".to_string(), 1),
            (ReaderType::Text, "#text".to_string(), 2),
            (ReaderType::EndElement, "e".to_string(), 1),
            (ReaderType::Element, "f".to_string(), 1),
            (ReaderType::EndElement, "r".to_string(), 0),
        ]
    );
}

#[test]
fn attributes_and_empty_elements() {
    let mut r =
        XmlTextReader::xml_reader_for_memory(b"<r a='1' b='2'><f/></r>", None, None, 0).unwrap();
    assert_eq!(r.read(), 1);
    assert_eq!(r.attribute_count(), 2);
    assert_eq!(r.get_attribute("b").as_deref(), Some("2"));
    assert_eq!(r.move_to_first_attribute(), 1);
    assert_eq!(r.node_type(), ReaderType::Attribute);
    assert_eq!(r.value(), Some("1"));
    // On an attribute every accessor describes it, as libxml2's do.
    assert_eq!(r.name().as_deref(), Some("a"));
    assert_eq!(r.depth(), 1);
    assert_eq!(r.move_to_next_attribute(), 1);
    assert_eq!(r.local_name(), Some("b"));
    assert_eq!(r.move_to_element(), 1);
    assert_eq!(r.node_type(), ReaderType::Element);
    assert_eq!(r.name().as_deref(), Some("r"));
    assert_eq!(r.depth(), 0);
    assert_eq!(r.read(), 1);
    assert_eq!(r.name().as_deref(), Some("f"));
    assert!(r.is_empty_element());
}

#[test]
fn a_malformed_document_is_an_error() {
    assert!(XmlTextReader::xml_reader_for_memory(b"<r>", None, None, 0).is_err());
}
