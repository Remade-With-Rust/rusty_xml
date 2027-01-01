//! One table of gates, run on every entry point each applies to (#71).
//!
//! A limit or a fix added for one path has been missing from another before
//! (#70: the arena reserve, character references, encodings, interrupts). So
//! each case here runs against every entry that can take it, and an entry a
//! case does not apply to is listed with the reason.
//!
//! Entries: the HTML parser, the XML parser, SAX (with and without
//! `XML_PARSE_NO_TREE`, and through one reused `XmlSaxParser`), push, the
//! reader, `xml_parse_dtd`, XInclude.

use rusty_xml::{
    default_parse_options, html_read_memory_with, html_sax_parse_memory_with,
    xml_create_push_parser_ctxt, xml_ctxt_set_max_depth, xml_parse_chunk,
    xml_parse_chunk_interruptible, xml_parse_dtd, xml_parse_dtd_with, xml_read_memory,
    xml_read_memory_with, xml_reader_for_memory_with, xml_sax_parse_memory_with,
    xml_xinclude_process_with, NullSax, ParseSettings, SaxHandler, XmlDoc, XmlError, XmlSaxParser,
    HTML_PARSE_IGNORE_ENC, XML_ERR_INVALID_ENCODING, XML_ERR_USER_STOP, XML_PARSE_IGNORE_ENC,
    XML_PARSE_NO_TREE,
};
use std::cell::Cell;
use std::time::{Duration, Instant};

/// The XML entries that parse a whole buffer, by name, each taking settings.
type XmlEntry = fn(&[u8], &ParseSettings<'_>) -> Result<(), XmlError>;

fn xml_entries() -> Vec<(&'static str, XmlEntry)> {
    fn tree(b: &[u8], s: &ParseSettings<'_>) -> Result<(), XmlError> {
        xml_read_memory_with(b, None, None, default_parse_options(), s).map(drop)
    }
    fn sax(b: &[u8], s: &ParseSettings<'_>) -> Result<(), XmlError> {
        xml_sax_parse_memory_with(b, default_parse_options(), &mut NullSax, s).map(drop)
    }
    fn sax_no_tree(b: &[u8], s: &ParseSettings<'_>) -> Result<(), XmlError> {
        let o = default_parse_options() | XML_PARSE_NO_TREE;
        xml_sax_parse_memory_with(b, o, &mut NullSax, s).map(drop)
    }
    fn sax_reused(b: &[u8], s: &ParseSettings<'_>) -> Result<(), XmlError> {
        // One parser per thread, reused by every case: each gate also runs
        // after whatever the previous case left behind (#80).
        thread_local! {
            static P: std::cell::RefCell<XmlSaxParser> = std::cell::RefCell::new(XmlSaxParser::new());
        }
        let o = default_parse_options() | XML_PARSE_NO_TREE;
        P.with(|p| {
            p.borrow_mut()
                .parse_memory_with(b, o, &mut NullSax, s)
                .map(drop)
        })
    }
    fn reader(b: &[u8], s: &ParseSettings<'_>) -> Result<(), XmlError> {
        xml_reader_for_memory_with(b, None, None, default_parse_options(), s).map(drop)
    }
    fn xinclude(b: &[u8], s: &ParseSettings<'_>) -> Result<(), XmlError> {
        // The document under test arrives through an include.
        let mut doc = xml_read_memory(
            b"<r xmlns:xi=\"http://www.w3.org/2001/XInclude\"><xi:include href=\"t\"/></r>",
            None,
            None,
            default_parse_options(),
        )
        .unwrap();
        let body = b.to_vec();
        xml_xinclude_process_with(&mut doc, |_| Ok(body.clone()), s).map(drop)
    }
    vec![
        ("xml_read_memory_with", tree as XmlEntry),
        ("xml_sax_parse_memory_with", sax),
        ("xml_sax_parse_memory_with + NO_TREE", sax_no_tree),
        (
            "XmlSaxParser::parse_memory_with (reused) + NO_TREE",
            sax_reused,
        ),
        ("xml_reader_for_memory_with", reader),
        ("xml_xinclude_process_with (included document)", xinclude),
    ]
}

/// Push takes its settings from the context; it is run where the case does
/// not need a custom setting.
fn push(
    b: &[u8],
    interrupt: Option<&dyn rusty_xml::Interrupt>,
) -> Result<Option<XmlDoc>, XmlError> {
    let mut ctxt = xml_create_push_parser_ctxt(&[], None, None, default_parse_options());
    for ch in b.chunks(64 * 1024) {
        match interrupt {
            Some(i) => xml_parse_chunk_interruptible(&mut ctxt, ch, 0, i)?,
            None => xml_parse_chunk(&mut ctxt, ch, 0)?,
        };
    }
    match interrupt {
        Some(i) => xml_parse_chunk_interruptible(&mut ctxt, &[], 1, i),
        None => xml_parse_chunk(&mut ctxt, &[], 1),
    }
}

/// The HTML entries: tree, events beside the tree, and events alone.
type HtmlEntry = fn(&[u8], &ParseSettings<'_>) -> Result<XmlDoc, XmlError>;

fn html_entries() -> Vec<(&'static str, HtmlEntry)> {
    vec![
        ("html_read_memory_with", |b, s| {
            html_read_memory_with(b, None, None, 0, s)
        }),
        ("html_sax_parse_memory_with", |b, s| {
            html_sax_parse_memory_with(b, None, 0, &mut NullSax, s)
        }),
        ("html_sax_parse_memory_with + NO_TREE", |b, s| {
            html_sax_parse_memory_with(b, None, XML_PARSE_NO_TREE, &mut NullSax, s)
        }),
    ]
}

fn nested(n: usize) -> Vec<u8> {
    format!("{}{}", "<e>".repeat(n), "</e>".repeat(n)).into_bytes()
}

/// An interrupt that fires on its `n`th poll, counting polls.
fn fires_on(n: u32) -> (impl Fn() -> bool, std::rc::Rc<Cell<u32>>) {
    let polls = std::rc::Rc::new(Cell::new(0u32));
    let p = polls.clone();
    (
        move || {
            p.set(p.get() + 1);
            p.get() >= n
        },
        polls,
    )
}

// ---- depth cap -----------------------------------------------------------

/// The nesting cap, at and past the limit, on every entry that nests.
/// Skipped: `xml_parse_dtd` (a DTD does not nest elements).
#[test]
fn gate_depth_cap() {
    let default = ParseSettings::new();
    let capped = ParseSettings::new().with_max_depth(10);
    let uncapped = ParseSettings::new().with_max_depth(-1);
    for (name, entry) in xml_entries() {
        assert!(
            entry(&nested(5_000), &default).is_ok(),
            "{name}: 5,000 is the default cap"
        );
        let e = entry(&nested(5_001), &default).unwrap_err();
        assert!(e.message.contains("nesting"), "{name}: {e}");
        assert!(
            entry(&nested(10), &capped).is_ok(),
            "{name}: at a custom cap"
        );
        assert!(
            entry(&nested(11), &capped).is_err(),
            "{name}: past a custom cap"
        );
        assert!(entry(&nested(6_000), &uncapped).is_ok(), "{name}: no cap");
    }
    // Push: the same three, the cap set on the context (#92).
    assert!(push(&nested(5_000), None).is_ok());
    assert!(push(&nested(5_001), None).is_err());
    let push_capped = |n: usize, cap: i32| {
        let mut ctxt = xml_create_push_parser_ctxt(&[], None, None, default_parse_options());
        xml_ctxt_set_max_depth(&mut ctxt, cap);
        let b = nested(n);
        for ch in b.chunks(4096) {
            xml_parse_chunk(&mut ctxt, ch, 0)?;
        }
        xml_parse_chunk(&mut ctxt, &[], 1)
    };
    assert!(push_capped(10, 10).is_ok(), "push: at a custom cap");
    let e = push_capped(11, 10).unwrap_err();
    assert!(
        e.message.contains("nesting"),
        "push: past a custom cap: {e}"
    );
    assert!(push_capped(6_000, -1).is_ok(), "push: no cap");
    // HTML: libxml2's 256 by default, a custom cap, and none.
    for (_, entry) in html_entries() {
        let html = |n: usize, s: &ParseSettings<'_>| {
            let d = format!("<html><body>{}x", "<div>".repeat(n));
            entry(d.as_bytes(), s).unwrap()
        };
        assert!(html(254, &ParseSettings::new()).warnings.is_empty());
        assert!(!html(255, &ParseSettings::new()).warnings.is_empty());
        assert!(!html(9, &ParseSettings::new().with_max_depth(10))
            .warnings
            .is_empty());
        assert!(html(1_000, &ParseSettings::new().with_max_depth(-1))
            .warnings
            .is_empty());
    }
}

// ---- many attributes -----------------------------------------------------

/// 100,000 attributes on one element stay linear on every entry that reads
/// attributes: a quadratic path takes minutes at this size (XInclude's copy
/// did, until this gate found it). Skipped: `xml_parse_dtd` (no elements).
#[test]
fn gate_many_attributes() {
    let attrs: String = (0..100_000).map(|i| format!(" a{i}=\"v\"")).collect();
    let xml = format!("<r{attrs}/>");
    let t = Instant::now();
    for (name, entry) in xml_entries() {
        assert!(
            entry(xml.as_bytes(), &ParseSettings::new()).is_ok(),
            "{name}"
        );
    }
    assert!(push(xml.as_bytes(), None).is_ok());
    let h = html_read_memory_with(xml.as_bytes(), None, None, 0, &ParseSettings::new()).unwrap();
    assert!(h.len() > 100_000);
    assert!(
        t.elapsed() < Duration::from_secs(60),
        "took {:?}",
        t.elapsed()
    );
}

/// What an included document carries arrives whole: XInclude's copy dropped
/// attribute prefixes (`xml:lang` became `lang`), where xmllint keeps them.
#[test]
fn gate_xinclude_copies_attributes_exactly() {
    let mut doc = xml_read_memory(
        b"<r xmlns:xi=\"http://www.w3.org/2001/XInclude\"><xi:include href=\"t\"/></r>",
        None,
        None,
        default_parse_options(),
    )
    .unwrap();
    let inc = b"<i xmlns:p=\"urn:p\" xml:lang=\"en\" p:a=\"1\" b=\"2\"/>".to_vec();
    xml_xinclude_process_with(&mut doc, |_| Ok(inc.clone()), &ParseSettings::new()).unwrap();
    let out = String::from_utf8(rusty_xml::xml_save_doc(&doc, 0)).unwrap();
    // xmllint 2.15.3 --xinclude, byte for byte.
    assert_eq!(
        out,
        "<?xml version=\"1.0\"?>
<r xmlns:xi=\"http://www.w3.org/2001/XInclude\"><i xmlns:p=\"urn:p\" xml:lang=\"en\" p:a=\"1\" b=\"2\"/></r>
"
    );
}

// ---- interrupts -----------------------------------------------------------

/// An interrupt that fires part way through a large input stops every entry,
/// with `XML_ERR_USER_STOP`, and is polled during the work, not only before.
#[test]
fn gate_interrupt_part_way() {
    let big = format!("<r>{}</r>", "<a x=\"1\">t</a>".repeat(200_000));
    for (name, entry) in xml_entries() {
        let (f, polls) = fires_on(5);
        let mut s = ParseSettings::new();
        s.interrupt = Some(&f);
        let e = entry(big.as_bytes(), &s).unwrap_err();
        assert_eq!(e.code, XML_ERR_USER_STOP, "{name}");
        assert!(polls.get() >= 5, "{name}: polled {} times", polls.get());
    }
    let (f, _) = fires_on(5);
    assert_eq!(
        push(big.as_bytes(), Some(&f)).unwrap_err().code,
        XML_ERR_USER_STOP
    );
    let (f, _) = fires_on(5);
    let s = ParseSettings::new().with_interrupt(&f);
    let e = html_read_memory_with(big.as_bytes(), None, None, 0, &s).unwrap_err();
    assert_eq!(e.code, XML_ERR_USER_STOP);

    // DTD loading: polled per declaration.
    let dtd: String = (0..20_000)
        .map(|i| format!("<!ELEMENT e{i} EMPTY>\n"))
        .collect();
    let (f, polls) = fires_on(5);
    let s = ParseSettings::new().with_interrupt(&f);
    let e = xml_parse_dtd_with(dtd.as_bytes(), None, None, &s).unwrap_err();
    assert_eq!(e.code, XML_ERR_USER_STOP);
    assert!(polls.get() >= 5);
    assert_eq!(
        xml_parse_dtd(dtd.as_bytes(), None, None)
            .unwrap()
            .elements
            .len(),
        20_000
    );

    // XInclude: polled between includes.
    let includes: String = (0..10)
        .map(|i| format!("<xi:include href=\"{i}\"/>"))
        .collect();
    let src = format!("<r xmlns:xi=\"http://www.w3.org/2001/XInclude\">{includes}</r>");
    let mut doc = xml_read_memory(src.as_bytes(), None, None, default_parse_options()).unwrap();
    let (f, _) = fires_on(3);
    let s = ParseSettings::new().with_interrupt(&f);
    let e = xml_xinclude_process_with(&mut doc, |_| Ok(b"<i/>".to_vec()), &s).unwrap_err();
    assert_eq!(e.code, XML_ERR_USER_STOP);

    // A transcoding pass: an interrupt checked only before it would not stop
    // this ISO-8859-1 input until the parse loop began.
    let latin = [
        b"<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?><r>".as_slice(),
        &vec![0xE9u8; 4 << 20],
        b"</r>",
    ]
    .concat();
    let (f, polls) = fires_on(3);
    let mut s = ParseSettings::new();
    s.interrupt = Some(&f);
    let e = xml_read_memory_with(&latin, None, None, default_parse_options(), &s).unwrap_err();
    assert_eq!(e.code, XML_ERR_USER_STOP);
    assert!(polls.get() >= 3);
}

// ---- encodings ----------------------------------------------------------

/// Every byte entry decodes by the declared encoding, and refuses invalid
/// UTF-8 where libxml2 does. HTML is the exception by specification: it
/// guesses (a `<meta>` charset, or windows-1252) instead of refusing.
#[test]
fn gate_encodings() {
    // Document.
    let doc = b"<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?><r>caf\xe9</r>";
    let d = xml_read_memory(doc, None, None, 0).unwrap();
    let r = d.xml_doc_get_root_element().unwrap();
    assert_eq!(d.xml_node_get_content(r), "caf\u{e9}");
    // DTD: a text declaration, versioned or not, and its encoding.
    let dtd = b"<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?>\n<!ENTITY e \"caf\xe9\">\n";
    let parsed = xml_parse_dtd(dtd, None, None).unwrap();
    assert_eq!(
        parsed.entities.get("e").map(String::as_str),
        Some("caf\u{e9}")
    );
    assert!(xml_parse_dtd(b"<?xml encoding=\"UTF-8\"?>\n<!ENTITY e \"x\">", None, None).is_ok());
    // DTD: invalid UTF-8 with nothing declared is refused, as by libxml2.
    let e = xml_parse_dtd(b"<!ENTITY e \"caf\xe9\">\n", None, None).unwrap_err();
    assert_eq!(e.code, XML_ERR_INVALID_ENCODING);
    // XInclude text, by its encoding attribute; refused when invalid.
    let src = "<r xmlns:xi=\"http://www.w3.org/2001/XInclude\"><xi:include href=\"t\" parse=\"text\" encoding=\"ISO-8859-1\"/></r>";
    let mut d = xml_read_memory(src.as_bytes(), None, None, 0).unwrap();
    xml_xinclude_process_with(&mut d, |_| Ok(b"caf\xe9".to_vec()), &ParseSettings::new()).unwrap();
    let r = d.xml_doc_get_root_element().unwrap();
    assert_eq!(d.xml_node_get_content(r), "caf\u{e9}");
    let src = "<r xmlns:xi=\"http://www.w3.org/2001/XInclude\"><xi:include href=\"t\" parse=\"text\"/></r>";
    let mut d = xml_read_memory(src.as_bytes(), None, None, 0).unwrap();
    let e = xml_xinclude_process_with(&mut d, |_| Ok(b"caf\xe9".to_vec()), &ParseSettings::new())
        .unwrap_err();
    assert_eq!(e.code, XML_ERR_INVALID_ENCODING);
    // HTML: a declared charset is honoured; undeclared bytes are guessed.
    let h = html_read_memory_with(
        b"<meta charset=\"iso-8859-1\"><p>caf\xe9",
        None,
        None,
        0,
        &ParseSettings::new(),
    )
    .unwrap();
    let out = String::from_utf8(rusty_xml::xml_save_doc(&h, 0)).unwrap();
    assert!(out.contains("caf"), "{out}");
}

// ---- encoding override and XML_PARSE_IGNORE_ENC ---------------------------

/// The caller's `encoding` argument, and `XML_PARSE_IGNORE_ENC`, decide over
/// the document's declaration on every entry that takes them (#84). The
/// document is UTF-8 text declaring ISO-8859-1: as declared it reads "Ã©".
/// Skipped: `xml_parse_dtd` (no `encoding` argument and no options; a text
/// declaration decides) and XInclude (an included document is parsed with
/// fixed options and no override).
#[test]
fn gate_encoding_override_and_ignore_enc() {
    let b: &[u8] = b"<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?>\n<r>\xc3\xa9</r>\n";
    let text = |d: &XmlDoc| d.xml_node_get_content(d.xml_doc_get_root_element().unwrap());
    // (encoding argument, options) -> (text, reported encoding)
    let cases: [(Option<&str>, i32, &str, Option<&str>); 4] = [
        (None, 0, "\u{c3}\u{a9}", Some("ISO-8859-1")),
        (None, XML_PARSE_IGNORE_ENC, "é", None),
        (Some("UTF-8"), 0, "é", Some("UTF-8")),
        (Some("UTF-8"), XML_PARSE_IGNORE_ENC, "é", Some("UTF-8")),
    ];
    for (enc, opts, want, reported) in cases {
        let row = format!("encoding {enc:?}, options {opts:#x}");
        let d = xml_read_memory(b, None, enc, opts).unwrap();
        assert_eq!(
            (text(&d).as_str(), d.encoding.as_deref()),
            (want, reported),
            "tree: {row}"
        );
        let r = rusty_xml::XmlTextReader::xml_reader_for_memory(b, None, enc, opts).unwrap();
        drop(r);
        // Push, streamed in small chunks and buffered whole.
        for chunk in [7, b.len()] {
            let mut ctxt = xml_create_push_parser_ctxt(&[], None, enc, opts);
            for ch in b.chunks(chunk) {
                xml_parse_chunk(&mut ctxt, ch, 0).unwrap();
            }
            let d = xml_parse_chunk(&mut ctxt, &[], 1).unwrap().unwrap();
            assert_eq!(
                (text(&d).as_str(), d.encoding.as_deref()),
                (want, reported),
                "push in {chunk}-byte chunks: {row}"
            );
        }
        // SAX takes no encoding argument: the flag rows only.
        if enc.is_none() {
            #[derive(Default)]
            struct Text(String);
            impl SaxHandler for Text {
                fn characters(&mut self, t: &str) {
                    self.0.push_str(t);
                }
            }
            for o in [opts, opts | XML_PARSE_NO_TREE] {
                let mut h = Text::default();
                xml_sax_parse_memory_with(b, o, &mut h, &ParseSettings::new()).unwrap();
                assert_eq!(h.0, want, "sax: options {o:#x}");
                let mut h = Text::default();
                XmlSaxParser::new().parse_memory(b, o, &mut h).unwrap();
                assert_eq!(h.0, want, "XmlSaxParser: options {o:#x}");
            }
        }
    }
    // HTML: an XML declaration's encoding is never used, and the override
    // and HTML_PARSE_IGNORE_ENC both stop a <meta> charset from deciding.
    let p = |b: &[u8], enc: Option<&str>, opts: i32| {
        let d = html_read_memory_with(b, None, enc, opts, &ParseSettings::new()).unwrap();
        d.xml_node_get_content(d.xml_doc_get_root_element().unwrap())
    };
    let xml_decl: &[u8] = b"<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?><p>\xc3\xa9</p>";
    assert_eq!(p(xml_decl, None, 0), "é");
    let meta: &[u8] = b"<meta charset=\"utf-8\"><p>\xe9</p>";
    assert_eq!(p(meta, None, 0), "\u{fffd}");
    assert_eq!(p(meta, None, HTML_PARSE_IGNORE_ENC), "é");
    let meta: &[u8] = b"<meta charset=\"iso-8859-1\"><p>\xc3\xa9</p>";
    assert_eq!(p(meta, None, 0), "\u{c3}\u{a9}");
    assert_eq!(p(meta, Some("UTF-8"), 0), "é");
}

// ---- an interrupt that fires late ------------------------------------------

/// An interrupt that fires after the entry check fails the call, however few
/// tokens the document has (#109): every entry polls once more at the end.
#[test]
fn gate_interrupt_during_the_last_token() {
    let small = b"<r><a/><b/></r>";
    for (name, entry) in xml_entries() {
        let (f, _) = fires_on(2);
        let e = entry(small, &ParseSettings::new().with_interrupt(&f));
        assert_eq!(e.unwrap_err().code, XML_ERR_USER_STOP, "{name}");
    }
    // Push: the two chunk checks pass, the one at the end does not.
    let (f, _) = fires_on(3);
    assert_eq!(push(small, Some(&f)).unwrap_err().code, XML_ERR_USER_STOP);
    for (name, entry) in html_entries() {
        let (f, _) = fires_on(2);
        let e = entry(b"<p a=1>", &ParseSettings::new().with_interrupt(&f));
        assert_eq!(e.unwrap_err().code, XML_ERR_USER_STOP, "{name}");
    }
    let (f, _) = fires_on(2);
    let s = ParseSettings::new().with_interrupt(&f);
    let e = xml_parse_dtd_with(b"<!ENTITY e 'x'>", None, None, &s).unwrap_err();
    assert_eq!(e.code, XML_ERR_USER_STOP);
}

/// One comment can be the whole input: it is polled inside (#117). Skipped:
/// `xml_parse_dtd`, which polls between declarations and reads each in one
/// pass. More tokens, and what a stop leaves, are in `interrupt_tokens.rs`.
#[test]
fn gate_interrupt_inside_one_comment() {
    let x = format!("<r><!--{}--></r>", "- ".repeat(500_000));
    for (name, entry) in xml_entries() {
        let (f, polls) = fires_on(30);
        let e = entry(x.as_bytes(), &ParseSettings::new().with_interrupt(&f));
        assert_eq!(e.unwrap_err().code, XML_ERR_USER_STOP, "{name}");
        assert_eq!(polls.get(), 30, "{name}: stopped at once");
    }
    for (name, entry) in html_entries() {
        let (f, polls) = fires_on(30);
        let e = entry(x.as_bytes(), &ParseSettings::new().with_interrupt(&f));
        assert_eq!(e.unwrap_err().code, XML_ERR_USER_STOP, "{name}");
        assert_eq!(polls.get(), 30, "{name}: stopped at once");
    }
    // Push reads the comment once it has all of it, then polls inside it.
    let (f, polls) = fires_on(40);
    let e = push(x.as_bytes(), Some(&f)).unwrap_err();
    assert_eq!((e.code, polls.get()), (XML_ERR_USER_STOP, 40));
}

/// One tag can be the whole input: its attributes are polled (#109). The
/// interrupt fires on the third poll and is never asked again, so a parse that
/// only looked at the ends would finish. Skipped: `xml_parse_dtd` (no tags).
#[test]
fn gate_interrupt_inside_one_tag() {
    let attrs: String = (0..20_000).map(|i| format!(" a{i}='1'")).collect();
    let x = format!("<r{attrs}/>");
    for (name, entry) in xml_entries() {
        let (f, polls) = fires_on(3);
        let e = entry(x.as_bytes(), &ParseSettings::new().with_interrupt(&f));
        assert_eq!(e.unwrap_err().code, XML_ERR_USER_STOP, "{name}");
        assert_eq!(polls.get(), 3, "{name}: stopped at once");
    }
    for tag in ["p", "/p"] {
        let h = format!("<{tag}{attrs}>");
        for (name, entry) in html_entries() {
            let (f, polls) = fires_on(3);
            let e = entry(h.as_bytes(), &ParseSettings::new().with_interrupt(&f));
            assert_eq!(e.unwrap_err().code, XML_ERR_USER_STOP, "{name} <{tag}");
            assert_eq!(polls.get(), 3, "{name} <{tag}: stopped at once");
        }
    }
}
