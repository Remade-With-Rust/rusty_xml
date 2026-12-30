//! The caller's `encoding` argument and `XML_PARSE_IGNORE_ENC` (#84).
//!
//! In libxml2 either one stops the document's own declaration from choosing
//! the decoder: the argument names the encoding instead, and the flag leaves
//! the bytes to auto-detection (a byte-order mark, UTF-16 or UCS-4 initial
//! bytes, else UTF-8 for XML and the HTML fallback for HTML). The document
//! then reports the encoding actually used (`xmlGetActualEncoding`).
//!
//! Rows marked "pinned" are the output of the oracle, `xmllint` 2.15.3, with
//! and without `--noenc` (`XML_PARSE_IGNORE_ENC`). xmllint has no flag for
//! an input encoding override, so those rows follow libxml2's source:
//! `xmlSetDeclaredEncoding` skips the declaration when the input already has
//! an encoding, and `xmlGetActualEncoding` reports the decoder's name, or
//! "UTF-8" for a UTF-8 override, which installs no decoder.

use rusty_xml::{
    html_read_memory, xml_read_memory, xml_sax_parse_memory, SaxHandler, XmlDoc,
    HTML_PARSE_IGNORE_ENC, XML_PARSE_IGNORE_ENC,
};

/// UTF-8 bytes for "é" (C3 A9) in a document that declares ISO-8859-1.
const DECL_LATIN1_UTF8: &[u8] =
    b"<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?>\n<r>\xc3\xa9</r>\n";

fn root_text(d: &XmlDoc) -> String {
    d.xml_node_get_content(d.xml_doc_get_root_element().expect("root"))
}

fn xml(b: &[u8], enc: Option<&str>, opts: i32) -> (String, Option<String>) {
    let d = xml_read_memory(b, None, enc, opts).expect("parses");
    (root_text(&d), d.encoding.clone())
}

/// The issue's four rows.
#[test]
fn the_override_and_ignore_enc_skip_the_declaration() {
    // pinned: xmllint reads the bytes as declared.
    assert_eq!(
        xml(DECL_LATIN1_UTF8, None, 0),
        ("\u{c3}\u{a9}".into(), Some("ISO-8859-1".into()))
    );
    // pinned: `--noenc` reads UTF-8 and reports no encoding.
    assert_eq!(
        xml(DECL_LATIN1_UTF8, None, XML_PARSE_IGNORE_ENC),
        ("é".into(), None)
    );
    // The override wins and is the encoding reported.
    assert_eq!(
        xml(DECL_LATIN1_UTF8, Some("UTF-8"), 0),
        ("é".into(), Some("UTF-8".into()))
    );
    assert_eq!(
        xml(DECL_LATIN1_UTF8, Some("UTF-8"), XML_PARSE_IGNORE_ENC),
        ("é".into(), Some("UTF-8".into()))
    );
}

/// An override that converts: Latin-1 bytes in a document declaring UTF-8.
#[test]
fn an_override_that_converts() {
    let b = b"<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<r>\xe9</r>\n";
    assert_eq!(
        xml(b, Some("ISO-8859-1"), 0),
        ("é".into(), Some("ISO-8859-1".into()))
    );
    assert_eq!(
        xml(b, Some("iso-8859-1"), XML_PARSE_IGNORE_ENC),
        ("é".into(), Some("ISO-8859-1".into()))
    );
}

/// Without a declaration a UTF-8 override is still the encoding reported;
/// with neither, nothing is (pinned for the second).
#[test]
fn no_declaration() {
    let b = b"<?xml version=\"1.0\"?>\n<r>\xc3\xa9</r>\n";
    assert_eq!(xml(b, Some("UTF-8"), 0), ("é".into(), Some("UTF-8".into())));
    assert_eq!(xml(b, None, 0), ("é".into(), None));
    assert_eq!(xml(b, None, XML_PARSE_IGNORE_ENC), ("é".into(), None));
}

/// `XML_PARSE_IGNORE_ENC` leaves auto-detection alone: a UTF-16 document
/// with a byte-order mark is still UTF-16.
#[test]
fn ignore_enc_keeps_a_byte_order_mark() {
    let s = "<?xml version=\"1.0\" encoding=\"UTF-16\"?><r>é</r>";
    let mut b = vec![0xFF, 0xFE];
    for u in s.encode_utf16() {
        b.extend_from_slice(&u.to_le_bytes());
    }
    let plain = xml(&b, None, 0);
    assert_eq!(plain.0, "é");
    assert_eq!(xml(&b, None, XML_PARSE_IGNORE_ENC), plain);
}

/// An unknown override is ignored, as libxml2 warns and carries on: the
/// declaration decides.
#[test]
fn an_unknown_override_falls_back() {
    assert_eq!(
        xml(DECL_LATIN1_UTF8, Some("no-such-encoding"), 0),
        xml(DECL_LATIN1_UTF8, None, 0)
    );
}

/// SAX has no `encoding` argument; the flag applies there too.
#[test]
fn sax_honours_ignore_enc() {
    #[derive(Default)]
    struct Text(String);
    impl SaxHandler for Text {
        fn characters(&mut self, t: &str) {
            self.0.push_str(t);
        }
    }
    let mut h = Text::default();
    xml_sax_parse_memory(DECL_LATIN1_UTF8, XML_PARSE_IGNORE_ENC, &mut h).expect("parses");
    assert_eq!(h.0, "é");
    let mut h = Text::default();
    xml_sax_parse_memory(DECL_LATIN1_UTF8, 0, &mut h).expect("parses");
    assert_eq!(h.0, "\u{c3}\u{a9}");
}

fn html_p(b: &[u8], enc: Option<&str>, opts: i32) -> (String, Option<String>) {
    let d = html_read_memory(b, None, enc, opts).expect("parses");
    let mut text = String::new();
    d.walk(
        rusty_xml::NodeId(0),
        |n| {
            if d.name(n) == "p" {
                text = d.xml_node_get_content(n);
            }
            rusty_xml::Walk::Descend
        },
        |_| {},
    );
    (text, d.encoding.clone())
}

/// HTML: `HTML_PARSE_IGNORE_ENC` ignores a `<meta>` charset, and the bytes
/// get libxml2's fallback (windows-1252). Pinned (content; an HTML document
/// reports "HTML" as its encoding, the writer's marker for HTML rules).
#[test]
fn html_ignore_enc_skips_the_meta_charset() {
    let b = b"<html><head><meta charset=\"utf-8\"></head><body><p>\xe9</p></body></html>\n";
    assert_eq!(html_p(b, None, 0).0, "\u{fffd}");
    assert_eq!(html_p(b, None, HTML_PARSE_IGNORE_ENC).0, "é");
    let b =
        b"<html><head><meta charset=\"iso-8859-1\"></head><body><p>\xc3\xa9</p></body></html>\n";
    assert_eq!(html_p(b, None, 0).0, "\u{c3}\u{a9}");
    // With the meta ignored the bytes are undeclared valid UTF-8, which
    // stays UTF-8: rusty_xml's one deliberate difference from libxml2's HTML
    // encoding choice (`html_encoding.rs`). xmllint reads "Ã©" here.
    assert_eq!(html_p(b, None, HTML_PARSE_IGNORE_ENC).0, "é");
}

/// HTML: the `encoding` argument wins over a `<meta>` charset.
#[test]
fn html_override_wins_over_the_meta_charset() {
    let b =
        b"<html><head><meta charset=\"iso-8859-1\"></head><body><p>\xc3\xa9</p></body></html>\n";
    assert_eq!(html_p(b, Some("UTF-8"), 0).0, "é");
}

/// HTML never decodes by an XML declaration's encoding: libxml2 reads this
/// page as UTF-8, with or without `--noenc`. Pinned.
#[test]
fn html_ignores_an_xml_declarations_encoding() {
    let b = b"<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?><html><body><p>\xc3\xa9</p></body></html>\n";
    assert_eq!(html_p(b, None, 0).0, "é");
    assert_eq!(html_p(b, None, HTML_PARSE_IGNORE_ENC).0, "é");
}

/// The flag outlives a name that holds non-ASCII or runs past the scanner's
/// 4 KiB window, both of which restart it (#113). xmllint `--noenc` gives one
/// text for all four; it is "cafÃ©" there, by the deliberate UTF-8 difference
/// above.
#[test]
fn html_ignore_enc_survives_a_restarted_scan() {
    let meta = "<meta charset=\"iso-8859-2\"><p>caf\u{e9}</p>";
    let long = "x".repeat(5000);
    for before in [
        "<q></q>".to_string(),
        "<q\u{e9}></q\u{e9}>".to_string(),
        format!("<{long}></{long}>"),
        format!("<q {long}=1></q>"),
    ] {
        let s = format!("{before}{meta}");
        let (ignored, _) = html_p(s.as_bytes(), None, HTML_PARSE_IGNORE_ENC);
        assert_eq!(ignored, "caf\u{e9}", "{}", &before[..4]);
        let (obeyed, _) = html_p(s.as_bytes(), None, 0);
        assert_eq!(obeyed, "caf\u{102}\u{160}", "without the flag");
    }
}
