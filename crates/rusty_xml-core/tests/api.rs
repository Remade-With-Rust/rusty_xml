//! rusty_xml-core's own API (#101): byte decoding, encoding names and
//! detection, the option bits and the error type. The parsers' gates over
//! these live in the facade; these check the crate on its own.

use rusty_xml_core::{
    decode_text, xml_convert_to_utf8, xml_detect_char_encoding, xml_get_char_encoding_name,
    xml_parse_char_encoding, XmlCharEncoding, XmlError, XML_ERR_INVALID_ENCODING, XML_PARSE_HUGE,
    XML_PARSE_IGNORE_ENC, XML_PARSE_NOENT, XML_PARSE_NO_TREE, XML_PARSE_RECOVER,
};

#[test]
fn latin1_and_utf16_convert_to_utf8() {
    let (out, name) = xml_convert_to_utf8(b"caf\xe9", Some("ISO-8859-1")).unwrap();
    assert_eq!(out, "café".as_bytes());
    assert_eq!(name.as_deref(), Some("ISO-8859-1"));

    let mut utf16 = vec![0xFF, 0xFE];
    for u in "<r>é</r>".encode_utf16() {
        utf16.extend_from_slice(&u.to_le_bytes());
    }
    let (out, _) = xml_convert_to_utf8(&utf16, None).unwrap();
    assert_eq!(out, "<r>é</r>".as_bytes());
}

#[test]
fn utf8_passes_through_and_its_bom_is_dropped() {
    let (out, _) = xml_convert_to_utf8(b"\xef\xbb\xbf<r/>", None).unwrap();
    assert_eq!(out, b"<r/>");
}

/// The caller's encoding decides over the document's declaration (#84).
#[test]
fn an_encoding_argument_decides_over_the_declaration() {
    let doc = "<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?><r>é</r>".as_bytes();
    let (as_declared, _) = xml_convert_to_utf8(doc, None).unwrap();
    assert!(String::from_utf8(as_declared).unwrap().contains("Ã©"));
    let (as_told, _) = xml_convert_to_utf8(doc, Some("UTF-8")).unwrap();
    assert!(String::from_utf8(as_told).unwrap().contains("<r>é</r>"));
}

/// Text that must be valid (an external DTD, XInclude text) is refused when
/// it is not UTF-8 and names no other encoding, as libxml2 refuses it.
#[test]
fn decode_text_refuses_invalid_utf8() {
    let e = decode_text(b"caf\xe9", None, None).unwrap_err();
    assert_eq!(e.code, XML_ERR_INVALID_ENCODING);
    assert_eq!(
        decode_text(b"caf\xe9", Some("ISO-8859-1"), None).unwrap(),
        "café"
    );
}

#[test]
fn encoding_names_and_detection() {
    assert_eq!(xml_parse_char_encoding(" Utf-8 "), XmlCharEncoding::Utf8);
    assert_eq!(
        xml_parse_char_encoding("latin1"),
        XmlCharEncoding::Iso8859_1
    );
    assert_eq!(xml_parse_char_encoding("no-such"), XmlCharEncoding::Error);
    assert_eq!(
        xml_get_char_encoding_name(XmlCharEncoding::Utf8),
        Some("UTF-8")
    );
    assert_eq!(
        xml_detect_char_encoding(&[0xFF, 0xFE, b'<', 0]),
        XmlCharEncoding::Utf16Le
    );
    assert_eq!(xml_detect_char_encoding(b"<r/>"), XmlCharEncoding::None);
}

/// The option bits keep libxml2's numeric values (`xmlParserOption`).
#[test]
fn option_bits_have_libxml2_values() {
    assert_eq!(XML_PARSE_RECOVER, 1);
    assert_eq!(XML_PARSE_NOENT, 1 << 1);
    assert_eq!(XML_PARSE_HUGE, 1 << 19);
    assert_eq!(XML_PARSE_IGNORE_ENC, 1 << 21);
    // rusty_xml's own bit sits above libxml2's.
    assert_eq!(XML_PARSE_NO_TREE, 1 << 30);
}

#[test]
fn errors_carry_code_message_and_position() {
    let e = XmlError::new(XML_ERR_INVALID_ENCODING, "bad bytes", 3, 7);
    assert_eq!((e.code, e.line, e.col), (XML_ERR_INVALID_ENCODING, 3, 7));
    assert!(e.to_string().contains("bad bytes"));
}
