//! Adjacent character data is one text node, as in libxml2 (#118). Each
//! expected tree is what the pinned `xmllint --debug` prints, with `--noent`
//! where the input declares entities.

use rusty_xml::*;

/// The root's children: text quoted, CDATA as `[..]`, elements by name.
fn kids(d: &XmlDoc) -> String {
    let mut out = Vec::new();
    let mut c = d.first_child(d.xml_doc_get_root_element().unwrap());
    while let Some(n) = c {
        out.push(match d.kind(n) {
            NodeKind::Text => format!("{:?}", d.content(n)),
            NodeKind::CData => format!("[{}]", d.content(n)),
            NodeKind::Comment => "!".to_string(),
            _ => d.name(n).to_string(),
        });
        c = d.next_sibling(n);
    }
    out.join(" ")
}

const DTD: &str = "<!DOCTYPE r [<!ENTITY e \"x<b/>y\"><!ENTITY m \"<b/>\"><!ENTITY p \"q\">\
                   <!ENTITY s \" \"><!ENTITY z \"\"><!ENTITY t \"1&amp;2\">]>";

/// (content of the root, options, its children)
const CASES: &[(&str, i32, &str)] = &[
    ("AT&amp;T", 0, r#""AT&T""#),
    ("a&#38;b&lt;c", 0, r#""a&b<c""#),
    ("&apos;&quot;&gt;", 0, r#""'\">""#),
    ("x&amp;<b/>&amp;y", 0, r#""x&" b "&y""#),
    ("a&amp;<![CDATA[c]]>&amp;d", 0, r#""a&" [c] "&d""#),
    ("a&amp;<!--c-->b", 0, r#""a&" ! "b""#),
    // General entities, with and without markup.
    ("a&p;c", 0, r#""aqc""#),
    ("a&e;c", 0, r#""ax" b "yc""#),
    ("&e;&e;", 0, r#""x" b "yx" b "y""#),
    ("a&m;c", 0, r#""a" b "c""#),
    ("a&t;c&t;", 0, r#""a1&2c1&2""#),
    ("a&z;c", 0, r#""ac""#),
    // XML_PARSE_NOBLANKS drops indentation, not blanks that are text.
    ("&amp; &amp;", XML_PARSE_NOBLANKS, r#""& &""#),
    (" &amp; ", XML_PARSE_NOBLANKS, r#"" & ""#),
    ("&lt; <b/> &gt;", XML_PARSE_NOBLANKS, r#""< " b " >""#),
    ("&p; &p;", XML_PARSE_NOBLANKS, r#""q q""#),
    ("&s;&amp;&s;", XML_PARSE_NOBLANKS, r#"" & ""#),
    ("&#32;<b/>", XML_PARSE_NOBLANKS, r#"" " b"#),
    ("&s;<b/>", XML_PARSE_NOBLANKS, r#"" " b"#),
    ("&m; <c/>", XML_PARSE_NOBLANKS, "b c"),
    ("<c/> &m;", XML_PARSE_NOBLANKS, r#"c " " b"#),
    ("<a/> &z; <c/>", XML_PARSE_NOBLANKS, r#"a "  " c"#),
    (" <a/> <c/> ", XML_PARSE_NOBLANKS, "a c"),
    ("<a>&amp;</a> <b/>", XML_PARSE_NOBLANKS, "a b"),
    // XML_PARSE_NOCDATA makes a section text like any other.
    (
        "a<![CDATA[b]]>c&amp;<![CDATA[ ]]>d",
        XML_PARSE_NOCDATA,
        r#""abc& d""#,
    ),
    (
        "<b/><![CDATA[ ]]> <c/>",
        XML_PARSE_NOCDATA | XML_PARSE_NOBLANKS,
        r#"b "  " c"#,
    ),
];

#[test]
fn adjacent_text_is_one_node_on_every_tree_path() {
    for &(body, options, want) in CASES {
        let src = format!("{DTD}<r>{body}</r>");
        let d = xml_read_memory(src.as_bytes(), None, None, options).unwrap();
        assert_eq!(kids(&d), want, "{body}");
        let d = xml_sax_parse_memory(src.as_bytes(), options, &mut NullSax).unwrap();
        assert_eq!(kids(&d), want, "sax: {body}");
        // Push, cut anywhere: what the last chunk ended with is remembered.
        for size in [1, 2, 3, 5, 7, 11] {
            let mut c = xml_create_push_parser_ctxt(&[], None, None, options);
            for ch in src.as_bytes().chunks(size) {
                xml_parse_chunk(&mut c, ch, 0).unwrap();
            }
            let d = xml_parse_chunk(&mut c, &[], 1).unwrap().unwrap();
            assert_eq!(kids(&d), want, "push by {size}: {body}");
        }
    }
}

#[derive(Default)]
struct Text(Vec<String>);

impl SaxHandler for Text {
    fn characters(&mut self, t: &str) {
        self.0.push(t.to_string());
    }
}

/// A handler still gets a reference's text in a call of its own, the same with
/// a tree and without.
#[test]
fn characters_calls_do_not_join() {
    for (body, options, want) in [
        ("AT&amp;T", 0, vec!["AT", "&", "T"]),
        ("a&p;c&#33;", 0, vec!["a", "q", "c!"]),
        ("&amp; &amp;", XML_PARSE_NOBLANKS, vec!["&", "&"]),
    ] {
        for o in [options, options | XML_PARSE_NO_TREE] {
            let mut h = Text::default();
            xml_sax_parse_memory(format!("{DTD}<r>{body}</r>").as_bytes(), o, &mut h).unwrap();
            assert_eq!(h.0, want, "{body} {o}");
        }
    }
}

/// References cost what plain text costs: no node each, and the limit is on
/// the node, not on the run between two references.
#[test]
fn references_are_held_to_the_text_limit() {
    let refs = |n: usize| format!("<r>{}</r>", "&amp;".repeat(n));
    let d = xml_read_memory(refs(1_000_000).as_bytes(), None, None, 0).unwrap();
    assert_eq!(d.len(), 3);
    // Plain text up to the limit, which only the references pass.
    let over = format!("<r>{}{}</r>", "a".repeat(9_999_999), "&amp;".repeat(2));
    let e = xml_read_memory(over.as_bytes(), None, None, 0).unwrap_err();
    assert!(e.message.contains("Text too long"), "{e}");
    let d = xml_read_memory(over.as_bytes(), None, None, XML_PARSE_HUGE).unwrap();
    assert_eq!(d.len(), 3);
    // Without a tree nothing is held, so nothing is limited.
    xml_sax_parse_memory(over.as_bytes(), XML_PARSE_NO_TREE, &mut NullSax).unwrap();
}

/// A reference joined to blank text still makes it character data, which an
/// element-only content model does not allow.
#[test]
fn joined_reference_text_is_still_character_data() {
    let dtd =
        "<!DOCTYPE r [<!ELEMENT r (b)><!ELEMENT b EMPTY><!ENTITY s ' '><!ENTITY c '&#38;#32;'>]>";
    let valid = |body: &str| {
        let d = xml_read_memory(format!("{dtd}<r>{body}</r>").as_bytes(), None, None, 0).unwrap();
        xml_validate_document(&d).is_ok()
    };
    assert!(valid(" <b/> "));
    assert!(valid(" &s; <b/>"));
    assert!(!valid("&#32;<b/>"));
    assert!(!valid("&s;&#32;<b/>"));
    assert!(!valid(" &c; <b/>"));
}

/// The five predefined names are built in, whatever the DTD says of them: the
/// declarations the specification recommends used to make `&lt;` an error in
/// an attribute value.
#[test]
fn a_redeclared_predefined_entity_reads_the_same() {
    for lt in ["&#38;#60;", "zz"] {
        let src = format!(
            "<!DOCTYPE r [<!ENTITY lt '{lt}'><!ENTITY amp '&#38;#38;'>]>\
             <r a='&lt;'>a&lt;b&amp;c</r>"
        );
        let d = xml_read_memory(src.as_bytes(), None, None, 0).unwrap();
        assert_eq!(kids(&d), r#""a<b&c""#, "{lt}");
        let a = d.first_attr(d.xml_doc_get_root_element().unwrap()).unwrap();
        assert_eq!(d.content(a), "<", "{lt}");
        // A handler beside the tree never saw this text.
        for o in [0, XML_PARSE_NO_TREE] {
            let mut h = Text::default();
            xml_sax_parse_memory(src.as_bytes(), o, &mut h).unwrap();
            assert_eq!(h.0, ["a", "<", "b", "&", "c"], "{lt} {o}");
        }
    }
}
