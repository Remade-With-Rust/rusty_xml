//! An interrupt inside one long token (#117): it is polled, it stops the
//! parse, and when it does not fire it changes nothing.

use rusty_xml::*;
use std::cell::Cell;

/// Input bytes between two polls inside a token, as the parsers have it.
const BLOCK: usize = 16 * 1024;

fn fill(head: &str, unit: &str, tail: &str, len: usize) -> String {
    format!("{head}{}{tail}", unit.repeat(len / unit.len()))
}

/// (head, repeated unit, tail): one token each.
const HTML: &[(&str, &str, &str)] = &[
    ("<p>", "\r", ""),
    ("<p>", "a\r\n", ""),
    ("<p>", "a", ""),
    ("<p>", "&amp;", ""),
    ("<p>", "&", ""),
    ("<p>", "\0", ""),
    ("<p>\0", "&lt;\u{e9}", ""),
    ("<p>", "\u{20ac}", ""),
    ("<!--", "-", "-->"),
    ("<!--\r\0", "-", "-->"),
    ("<!--", "-\r", "-->"),
    ("<!--", "--x", "--!>"),
    ("<!--", "a", "-->"),
    ("<!--", "\u{20ac}", ""),
    ("<?", "a", ">"),
    ("<script>", "a", "</script>"),
    ("<script>", "<", "</script>"),
    ("<script><!--", "-", "--></script>"),
    ("<script><!--", "<script>", "</script>"),
    ("<style>\0", "b\0", "</style>"),
    ("<title>", "&eacute;", "</title>"),
    ("<plaintext>", "<\0", ""),
    ("<p a='", "a", "'>"),
    ("<p a='", "&amp;", "'>"),
    ("<p a=", "a", ">"),
    ("<!DOCTYPE html SYSTEM '", "a", "'><p>"),
];

const XML: &[(&str, &str, &str)] = &[
    ("<r>", "a", "</r>"),
    ("<r>", "\r", "</r>"),
    ("<r>", "&amp;", "</r>"),
    ("<r><!--", "a", "--></r>"),
    ("<r><!--", "-\r", "--></r>"),
    ("<r><!--", "\u{20ac}", "--></r>"),
    ("<r><?p ", "a", "?></r>"),
    ("<r><?p ", "?", "?></r>"),
    ("<r><![CDATA[", "a", "]]></r>"),
    ("<r><![CDATA[", "]", "]]></r>"),
    ("<r a='", "a", "'/>"),
    ("<r a='", "&amp;", "'/>"),
    ("<!DOCTYPE r [<!--", "a", "-->]><r/>"),
    ("<!DOCTYPE r [", "\n", "]><r/>"),
];

type Parse = fn(&[u8], &ParseSettings<'_>) -> Result<XmlDoc, XmlError>;

fn html(b: &[u8], s: &ParseSettings<'_>) -> Result<XmlDoc, XmlError> {
    html_read_memory_with(b, None, None, 0, s)
}

fn html_sax(b: &[u8], s: &ParseSettings<'_>) -> Result<XmlDoc, XmlError> {
    html_sax_parse_memory_with(b, None, XML_PARSE_NO_TREE, &mut NullSax, s)
}

fn xml(b: &[u8], s: &ParseSettings<'_>) -> Result<XmlDoc, XmlError> {
    xml_read_memory_with(b, None, None, 0, s)
}

fn xml_sax(b: &[u8], s: &ParseSettings<'_>) -> Result<XmlDoc, XmlError> {
    xml_sax_parse_memory_with(b, XML_PARSE_NO_TREE, &mut NullSax, s)
}

#[test]
fn every_long_token_is_polled_and_stops() {
    const LEN: usize = 1 << 20;
    let groups: [(&[(&str, &str, &str)], [(&str, Parse); 2]); 2] = [
        (HTML, [("html", html), ("html sax", html_sax)]),
        (XML, [("xml", xml), ("xml sax", xml_sax)]),
    ];
    for (rows, entries) in groups {
        for (head, unit, tail) in rows {
            let src = fill(head, unit, tail, LEN);
            for (name, entry) in &entries {
                let what = format!("{name}: {head:?} {unit:?}");
                // Often: at least once for every two blocks of the input.
                let polls = Cell::new(0);
                let count = || {
                    polls.set(polls.get() + 1);
                    false
                };
                entry(src.as_bytes(), &ParseSettings::new().with_interrupt(&count)).unwrap();
                assert!(
                    polls.get() >= LEN / BLOCK / 2,
                    "{what}: {} polls",
                    polls.get()
                );
                // At once: asked no more after it fired.
                let half = polls.get() / 2;
                polls.set(0);
                let fires = || {
                    polls.set(polls.get() + 1);
                    polls.get() >= half
                };
                let e = entry(src.as_bytes(), &ParseSettings::new().with_interrupt(&fires));
                assert_eq!(e.unwrap_err().code, XML_ERR_USER_STOP, "{what}");
                assert_eq!(polls.get(), half, "{what}");
            }
        }
    }
}

/// Everything a parse produces, as text.
fn outcome(r: Result<XmlDoc, XmlError>) -> String {
    match r {
        Ok(d) => format!(
            "{} {}",
            d.len(),
            String::from_utf8_lossy(&xml_save_doc(&d, 0))
        ),
        Err(e) => format!("{e:?}"),
    }
}

/// Whatever a block boundary falls on, the result is the plain parse's.
#[test]
fn an_interrupt_that_does_not_fire_changes_nothing() {
    let never = NeverInterrupt;
    let s = ParseSettings::new().with_interrupt(&never);
    let same = |parse: Parse, src: &[u8]| {
        let plain = outcome(parse(src, &ParseSettings::new()));
        assert!(
            plain == outcome(parse(src, &s)),
            "{:?}",
            String::from_utf8_lossy(&src[..40])
        );
    };
    for (rows, parse) in [(HTML, html as Parse), (XML, xml as Parse)] {
        for (head, unit, tail) in rows {
            for extra in 0..12 {
                // The unit's own phase, then the tail across the boundary.
                let pad = "x".repeat(extra);
                let src = format!("{}{pad}{tail}<i>z</i>", fill(head, unit, "", BLOCK - 8));
                same(parse, src.as_bytes());
                let src = format!("{}{pad}{tail}", fill(head, unit, "", 2 * BLOCK));
                same(parse, src.as_bytes());
            }
        }
    }
    // Bytes that are not UTF-8, a declared encoding, and the charset search.
    for head in [
        &b"<p>\xe9"[..],
        b"<meta charset=latin2><p>\xb1",
        b"<meta charset=utf-8><p>\xe9",
        b"<!--\xe9",
        "<p>\u{e9}".as_bytes(),
    ] {
        for unit in [
            &b"\xe9"[..],
            b"\x80",
            b"ch",
            "\u{20ac}".as_bytes(),
            b"<b a=1>",
            b"--x",
        ] {
            for extra in 0..4 {
                let src = [
                    head,
                    &b"x".repeat(extra),
                    &unit.repeat(140_000 / unit.len()),
                ]
                .concat();
                same(html, &src);
            }
        }
    }
}

/// Every event, with the size of what it carries.
#[derive(Default)]
struct Events(Vec<(&'static str, usize)>);

impl SaxHandler for Events {
    fn start_element_ns(
        &mut self,
        name: &str,
        _: Option<&str>,
        _: Option<&str>,
        _: &[(Option<String>, String)],
        attrs: &[SaxAttr],
        _: i32,
    ) {
        let values: usize = attrs.iter().map(|a| a.value.len()).sum();
        self.0.push(("start", name.len() + values));
    }
    fn end_element_ns(&mut self, name: &str, _: Option<&str>, _: Option<&str>) {
        self.0.push(("end", name.len()));
    }
    fn characters(&mut self, t: &str) {
        self.0.push(("text", t.len()));
    }
    fn cdata_block(&mut self, t: &str) {
        self.0.push(("raw", t.len()));
    }
    fn comment(&mut self, t: &str) {
        self.0.push(("comment", t.len()));
    }
}

/// A token the interrupt cut short is not sent in part: what a stopped parse
/// sent is how the whole parse starts.
#[test]
fn a_stopped_parse_sends_the_start_of_the_events() {
    fn events(src: &str, html: bool, stop_at: u32) -> Vec<(&'static str, usize)> {
        let n = Cell::new(0);
        let fires = || {
            n.set(n.get() + 1);
            n.get() >= stop_at
        };
        let s = ParseSettings::new().with_interrupt(&fires);
        let mut h = Events::default();
        let b = src.as_bytes();
        let _ = if html {
            html_sax_parse_memory_with(b, None, XML_PARSE_NO_TREE, &mut h, &s)
        } else {
            xml_sax_parse_memory_with(b, XML_PARSE_NO_TREE, &mut h, &s)
        };
        h.0
    }
    for (rows, html) in [(HTML, true), (XML, false)] {
        for (head, unit, tail) in rows {
            let src = fill(head, unit, tail, 6 * BLOCK);
            let whole = events(&src, html, u32::MAX);
            for stop_at in 1..24 {
                let sent = events(&src, html, stop_at);
                assert!(
                    whole.starts_with(&sent),
                    "{head:?} {unit:?}, poll {stop_at}: {sent:?} of {whole:?}"
                );
            }
        }
    }
}
