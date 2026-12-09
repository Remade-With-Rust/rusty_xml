//! rusty_xml-valid's own API (#101): DTD, RelaxNG, XSD and Schematron
//! verdicts, C14N, and the settings forms' typed errors.

use rusty_xml_parser::{default_parse_options, xml_read_memory};
use rusty_xml_tree::{ParseSettings, XmlDoc};
use rusty_xml_valid::{
    xml_c14n_doc_dump_memory, xml_relaxng_validate_doc, xml_relaxng_validate_doc_with,
    xml_schema_validate_doc, xml_schematron_validate_doc, xml_validate_document, ValidError,
};

fn doc(s: &str) -> XmlDoc {
    xml_read_memory(s.as_bytes(), None, None, default_parse_options()).unwrap()
}

#[test]
fn dtd_verdicts() {
    let dtd = "<!DOCTYPE r [<!ELEMENT r (a+)><!ELEMENT a EMPTY>]>";
    assert!(xml_validate_document(&doc(&format!("{dtd}<r><a/><a/></r>"))).is_ok());
    assert!(
        xml_validate_document(&doc(&format!("{dtd}<r/>"))).is_err(),
        "a+ needs one a"
    );
    assert!(xml_validate_document(&doc("<r/>")).is_err(), "no DTD");
}

const RNG: &[u8] = br#"<element name="r" xmlns="http://relaxng.org/ns/structure/1.0">
  <oneOrMore><element name="a"><text/></element></oneOrMore></element>"#;

#[test]
fn relaxng_verdicts_and_typed_errors() {
    assert!(xml_relaxng_validate_doc(RNG, &doc("<r><a>x</a></r>")).is_ok());
    assert!(xml_relaxng_validate_doc(RNG, &doc("<r><b/></r>")).is_err());
    let typed = xml_relaxng_validate_doc_with(RNG, &doc("<r><b/></r>"), &ParseSettings::new());
    assert!(matches!(typed, Err(ValidError::Failed(_))));
    let fired = || true;
    let stop = ParseSettings::new().with_interrupt(&fired);
    let interrupted = xml_relaxng_validate_doc_with(RNG, &doc("<r><a>x</a></r>"), &stop);
    assert_eq!(interrupted, Err(ValidError::Interrupted));
}

#[test]
fn xsd_verdicts() {
    let xsd = br#"<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema">
      <xs:element name="r"><xs:complexType><xs:sequence>
        <xs:element name="a" maxOccurs="2"/>
      </xs:sequence></xs:complexType></xs:element></xs:schema>"#;
    assert!(xml_schema_validate_doc(xsd, &doc("<r><a/><a/></r>")).is_ok());
    assert!(
        xml_schema_validate_doc(xsd, &doc("<r><a/><a/><a/></r>")).is_err(),
        "maxOccurs"
    );
}

#[test]
fn schematron_verdicts() {
    let sch = br#"<schema xmlns="http://purl.oclc.org/dsdl/schematron"><pattern>
      <rule context="r"><assert test="count(a) = 2">two a</assert></rule></pattern></schema>"#;
    assert!(xml_schematron_validate_doc(sch, &doc("<r><a/><a/></r>")).is_ok());
    assert!(xml_schematron_validate_doc(sch, &doc("<r><a/></r>")).is_err());
}

/// Canonical XML: attributes sorted, empty elements expanded, comments only
/// on request.
#[test]
fn c14n_output() {
    let d = doc("<r b='2' a='1'><e/><!--c--></r>");
    let plain = String::from_utf8(xml_c14n_doc_dump_memory(&d, false, false).unwrap()).unwrap();
    assert_eq!(plain, "<r a=\"1\" b=\"2\"><e></e></r>");
    let with = String::from_utf8(xml_c14n_doc_dump_memory(&d, false, true).unwrap()).unwrap();
    assert_eq!(with, "<r a=\"1\" b=\"2\"><e></e><!--c--></r>");
}
