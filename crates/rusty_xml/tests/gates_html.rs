//! The HTML parser: tree shape, entities, encodings and serialization.
//!
//! Split from `gates.rs` by area (#102); the tests are unchanged.

use rusty_xml::{default_parse_options, xml_save_doc};

#[test]
fn m6_html_implied() {
    let doc = rusty_xml::html_read_memory(b"<p>hi</p>", None, None, 0).unwrap();
    let root = doc.xml_doc_get_root_element().unwrap();
    assert_eq!(doc.name(root), "html");
}

/// The HTML parser skipped an unusable attribute-name character by ONE BYTE.
/// A multi-byte character there left the cursor mid-scalar and the next slice
/// panicked -- found by fuzzing, 83 distinct panic sites, all this one cause.
/// A panic in a library is an availability bug for whatever embeds it.
#[test]
fn html_multibyte_where_an_attribute_name_should_be_does_not_panic() {
    let opts = default_parse_options();
    for case in [
        &b"<r\xdd\xb7/>"[..],          // U+0777 where a name must start
        &b"<r \xdd\xb7 a=\"1\"/>"[..], // ... between attributes
        &b"<r\xe6\x97\xa5/>"[..],      // 3-byte
        &b"<r\xf0\x9f\x98\x80/>"[..],  // 4-byte
        &b"<a:r xmlns:a=\"u\"\xdb\xae<a:c/></a:r>"[..],
        &b"<rs&##65;&#x42\xdd\xb7&l"[..],
    ] {
        // Must not panic. Accepting or rejecting is both fine; crashing is not.
        let _ = rusty_xml::html_read_memory(case, None, None, opts);
    }
}

/// `decode_html` jumps 16 bytes after a reference that has no `&` within reach;
/// the jump used to land inside a multi-byte character and the next slice
/// panicked (issue #15, a regression from the 16-byte probe).
#[test]
fn html_reference_before_multibyte_text_does_not_panic() {
    let tail = "é".repeat(20);
    assert_eq!(
        rusty_xml::decode_html_text(&format!("&amp;x{tail}")),
        format!("&x{tail}")
    );
    let html = format!("<p>&amp;x{tail}");
    assert!(rusty_xml::html_read_memory(html.as_bytes(), None, None, 0).is_ok());
}

/// A reference whose remaining input is shorter than the 16-byte probe takes
/// the end-of-input branch, which must keep the multi-byte tail.
#[test]
fn decode_html_text_keeps_a_multibyte_tail_shorter_than_the_probe() {
    for ch in ['é', '日', '😀'] {
        for len in 1..=5 {
            let tail = ch.to_string().repeat(len);
            assert_eq!(
                rusty_xml::decode_html_text(&format!("&amp;{tail}")),
                format!("&{tail}"),
                "ch={ch} len={len}"
            );
        }
    }
}

/// Every cursor position modulo the character width, for 2-, 3- and 4-byte
/// characters, each trigger kind, and the loop re-entering the probe.
#[test]
fn decode_html_text_sweep_keeps_every_char_boundary() {
    for ch in ['é', '日', '😀'] {
        for (trigger, decoded) in [("&amp;", "&"), ("&lt;", "<"), ("&#65;", "A"), ("&", "&")] {
            for offset in 0..=32 {
                let pad = "x".repeat(offset);
                let run = ch.to_string().repeat(12);
                let input = format!("{trigger}{pad}{run}");
                let expected = format!("{decoded}{pad}{run}");
                assert_eq!(
                    rusty_xml::decode_html_text(&input),
                    expected,
                    "ch={ch} trigger={trigger} offset={offset}"
                );
                assert_eq!(
                    rusty_xml::decode_html_text(&input.repeat(3)),
                    expected.repeat(3),
                    "repeated: ch={ch} trigger={trigger} offset={offset}"
                );
            }
        }
    }
}

/// Attribute values take the same decode path with `attr = true`.
#[test]
fn html_attribute_reference_before_multibyte_text_does_not_panic() {
    for ch in ['é', '日', '😀'] {
        for offset in 0..=32 {
            let value = format!("{}{}", "x".repeat(offset), ch.to_string().repeat(12));
            let html = format!("<p a=\"&amp;{value}\">");
            let doc = rusty_xml::html_read_memory(html.as_bytes(), None, None, 0).unwrap();
            let child = |parent, name: &str| {
                doc.children(parent)
                    .find(|&c| doc.name(c) == name)
                    .unwrap_or_else(|| panic!("no <{name}> in {html:?}"))
            };
            let html_el = doc.xml_doc_get_root_element().unwrap();
            let p = child(child(html_el, "body"), "p");
            assert_eq!(
                doc.xml_get_prop(p, "a"),
                Some(format!("&{value}")),
                "ch={ch} offset={offset}"
            );
        }
    }
}

/// HTML keeps the first occurrence of a repeated attribute name, on the scan
/// path and on the set path (past 32 attributes). Expected output is xmllint
/// 2.15.3's.
#[test]
fn html_duplicate_attributes_keep_the_first_on_both_paths() {
    let div = |html: &str| {
        let doc = rusty_xml::html_read_memory(html.as_bytes(), None, None, 0).expect("parses");
        let out = String::from_utf8(xml_save_doc(&doc, 0)).expect("utf-8 output");
        let start = out.find("<div").expect("a div in the output");
        out[start..out.find("></div>").expect("the div's end") + 1].to_string()
    };
    assert_eq!(
        div("<div a=1 B=2 b=3 A=4 checked CHECKED c d=\"\" c=9>"),
        "<div a=\"1\" b=\"2\" checked c d=\"\">"
    );
    for count in [31usize, 32, 33, 34, 40] {
        let many: String = (0..count).map(|i| format!(" a{i}=\"{i}\"")).collect();
        let last = count - 1;
        let html = format!("<div{many} a0=dup A{last}=dup zz=1 zz=2 checked CHECKED>");
        assert_eq!(
            div(&html),
            format!("<div{many} zz=\"1\" checked>"),
            "{count} attributes, then repeats of the first, the last and two new names"
        );
    }
}

/// The HTML parser decoded no entities at all, so `caf&eacute;` reached the
/// tree verbatim and the serializer turned it into `caf&amp;eacute;`. For
/// anything reading extracted text that is silent corruption of the most common
/// characters on the web.
#[test]
fn html_named_and_numeric_entities_are_decoded() {
    let opts = default_parse_options();
    let doc = rusty_xml::html_read_memory(
        b"<html><body><p>caf&eacute; &mdash; don&rsquo;t &nbsp; &copy; AT&T &#65;&#x42; &unknown; &amp</p></body></html>",
        None,
        None,
        opts,
    )
    .unwrap();
    let mut text = String::new();
    for i in 0..doc.len() {
        let id = rusty_xml::NodeId(i as u32);
        if doc.kind(id) == rusty_xml::NodeKind::Text {
            text.push_str(&doc.node(id).content);
        }
    }
    assert!(text.contains("caf\u{e9}"), "eacute must decode: {text:?}");
    assert!(text.contains('\u{2014}'), "mdash must decode: {text:?}");
    assert!(text.contains('\u{2019}'), "rsquo must decode: {text:?}");
    assert!(text.contains('\u{a0}'), "nbsp must decode: {text:?}");
    assert!(text.contains('\u{a9}'), "copy must decode: {text:?}");
    assert!(text.contains("AB"), "numeric refs must decode: {text:?}");
    // A bare ampersand is not a reference and must survive as written.
    assert!(text.contains("AT&T"), "bare & must survive: {text:?}");
    // An unknown name is left alone, as a browser leaves it.
    assert!(
        text.contains("&unknown;"),
        "unknown name must survive: {text:?}"
    );
    // HTML allows a named reference with no semicolon.
    assert!(
        text.trim_end().ends_with('&'),
        "`&amp` without `;` decodes: {text:?}"
    );

    // Attribute values go through the same path.
    let doc = rusty_xml::html_read_memory(
        b"<html><body><a title=\"caf&eacute;\" href=x?a=1&amp;b=2>t</a></body></html>",
        None,
        None,
        opts,
    )
    .unwrap();
    let mut attrs = String::new();
    for i in 0..doc.len() {
        let id = rusty_xml::NodeId(i as u32);
        if doc.kind(id) == rusty_xml::NodeKind::Attribute {
            attrs.push_str(&doc.node(id).content);
        }
    }
    assert!(
        attrs.contains("caf\u{e9}"),
        "attribute entities decode: {attrs:?}"
    );
    assert!(
        attrs.contains("a=1&b=2"),
        "attribute &amp; decodes: {attrs:?}"
    );
}

/// The HTML parser used to hand every generic element the body as its parent,
/// so nothing nested: fifty nested <div> came out as fifty empty siblings and
/// the tree was 4 deep where C measured 53. Every text node landed in the wrong
/// place, which is exactly what rag-converter reads.
#[test]
fn html_elements_actually_nest() {
    let depth_of = |doc: &rusty_xml::XmlDoc| -> usize {
        fn walk(d: &rusty_xml::XmlDoc, id: rusty_xml::NodeId) -> usize {
            let mut best = 0;
            let mut c = d.first_child(id);
            while let Some(x) = c {
                best = best.max(walk(d, x));
                c = d.next_sibling(x);
            }
            best + 1
        }
        walk(doc, rusty_xml::NodeId::DOCUMENT)
    };
    let h = format!(
        "<html><body>{}deep{}</body></html>",
        "<div>".repeat(50),
        "</div>".repeat(50)
    );
    let doc = rusty_xml::html_read_memory(h.as_bytes(), None, None, 0).expect("parses");
    assert!(
        depth_of(&doc) >= 53,
        "elements did not nest: depth {}",
        depth_of(&doc)
    );

    // And the text must be reachable underneath, not stranded at the top.
    let out = String::from_utf8_lossy(&xml_save_doc(&doc, 0)).to_string();
    assert!(
        out.contains("<div><div>"),
        "no nesting in the output: {}",
        &out[..out.len().min(200)]
    );
    assert!(out.matches("<div>").count() == 50 && out.matches("</div>").count() == 50);
}

/// An HTML document must serialize by HTML rules, not XML ones.
///
/// There was no HTML serializer: html_read_memory produced a plain Document
/// and xml_save_doc wrote it as XML. That produced three defects at once --
/// an `<?xml ... encoding="HTML"?>` declaration where C writes the doctype,
/// `<br/>` where C writes `<br>`, and `&#xFFFD;` for control characters C
/// passes through.
///
/// The `<br/>` one was not cosmetic. Re-parsed as HTML, a trailing slash is
/// not an end tag, so every following node became a CHILD of the br instead of
/// a sibling -- the tree moved on every save/parse cycle. The fuzzer found
/// 3084 unstable HTML round trips in 30,000 inputs; there are none now.
#[test]
fn html_serializes_as_html() {
    let save = |src: &str| -> String {
        let d = rusty_xml::html_read_memory(src.as_bytes(), None, None, 0).expect("parses");
        String::from_utf8(xml_save_doc(&d, 0)).unwrap()
    };

    // No doctype in the source: C supplies HTML 4.0 Transitional.
    let out = save("<html><body><p>x</p></body></html>");
    assert!(out.starts_with("<!DOCTYPE html PUBLIC \"-//W3C//DTD HTML 4.0 Transitional//EN\""));
    assert!(
        !out.contains("<?xml"),
        "XML declaration in HTML output:\n{out}"
    );

    // A doctype that was there is kept.
    assert!(save("<!DOCTYPE html><html><body>x</body></html>").starts_with("<!DOCTYPE html>"));

    // Void elements take no end tag and no slash; everything else takes one.
    let out = save("<html><body><br><img src=x><el k=v></el></body></html>");
    assert!(out.contains("<br>"), "void element not minimized:\n{out}");
    assert!(
        !out.contains("<br/>") && !out.contains("</br>"),
        "br closed:\n{out}"
    );
    assert!(out.contains("<img src=\"x\">"), "img not minimized:\n{out}");
    assert!(
        out.contains("<el k=\"v\"></el>"),
        "empty element self-closed:\n{out}"
    );

    // Control characters are legal in HTML and C writes them verbatim.
    assert!(save("<html><body>a\u{8}b</body></html>").contains("a\u{8}b"));
}

/// Saving HTML and re-parsing it must be a fixed point.
///
/// This is the invariant that catches a serializer the parser disagrees with,
/// and it is the one rag-converter depends on: read HTML, write it, read it
/// back, and the tree must not have moved.
#[test]
fn html_round_trip_is_stable() {
    let cases = [
        "<html><body><br>after<p>x</p></body></html>",
        "<html><body><div><span>a</span>b<img src=i>c</div></body></html>",
        "<!DOCTYPE html><html><body><ul><li>1<li>2</ul></body></html>",
        "<html><body><table><tr><td><div>x</div></td></tr></table></body></html>",
        "<html><body>a\u{8}b\u{1}c</body></html>",
        "<html><body><hr><meta charset=utf-8><input value=v></body></html>",
    ];
    for src in cases {
        let d1 = rusty_xml::html_read_memory(src.as_bytes(), None, None, 0).expect("parses");
        let once = xml_save_doc(&d1, 0);
        let d2 = rusty_xml::html_read_memory(&once, None, None, 0).expect("reparses");
        let twice = xml_save_doc(&d2, 0);
        assert_eq!(
            String::from_utf8_lossy(&once),
            String::from_utf8_lossy(&twice),
            "round trip moved the tree for {src}"
        );
    }
}

/// A block element closes an open paragraph.
///
/// Only same-name autoclose was implemented, so `<p>two<div>three` nested the
/// div INSIDE the paragraph where C makes them siblings. Anything reading the
/// tree for structure -- rag-converter, in particular -- saw the text one level
/// too deep and attributed it to the wrong block.
#[test]
fn a_block_element_closes_an_open_paragraph() {
    let save = |src: &str| -> String {
        let d = rusty_xml::html_read_memory(src.as_bytes(), None, None, 0).expect("parses");
        String::from_utf8(xml_save_doc(&d, 0)).unwrap()
    };
    let out = save("<html><body><div><p>one<p>two<div>three</body></html>");
    assert!(
        out.contains("<p>one</p><p>two</p><div>three</div>"),
        "paragraph not closed by the block element:\n{out}"
    );
    // Inline elements do NOT close it.
    let out = save("<html><body><p>a<span>b</span>c</p></body></html>");
    assert!(
        out.contains("<p>a<span>b</span>c</p>"),
        "inline closed a p:\n{out}"
    );
    // Nor does a block element close anything other than a paragraph.
    let out = save("<html><body><div>a<div>b</div></div></body></html>");
    assert!(
        out.contains("<div>a<div>b</div></div>"),
        "div closed a div:\n{out}"
    );
}

/// #27: with no BOM and no `encoding` argument, the input encoding is decided
/// as libxml2 2.15.3 decides it: a `<meta>` charset (in HTML mode, where
/// iso-8859-1 means windows-1252), else a text search for an http-equiv
/// charset at the first non-ASCII byte (without that mapping), else
/// windows-1252. Each expected body is xmllint's (`--encode UTF-8`, with each
/// charset meta reduced to `<meta>`), except the two rows marked deliberate.
#[test]
fn html_input_encoding_is_decided_as_libxml2_decides_it() {
    let body = |input: &[u8]| {
        let doc = rusty_xml::html_read_memory(input, None, None, 0).expect("parses");
        let out = String::from_utf8(xml_save_doc(&doc, 0)).expect("utf-8 output");
        let start = out.find("<body>").map_or(0, |i| i + 6);
        let end = out.rfind("</body>").unwrap_or(out.len());
        let mut s = String::new();
        let mut rest = &out[start..end];
        while let Some(i) = rest.find("<meta ") {
            let j = rest[i..].find('>').map_or(rest.len(), |k| i + k + 1);
            s.push_str(&rest[..i]);
            s.push_str("<meta>");
            rest = &rest[j..];
        }
        s.push_str(rest);
        s
    };
    let cases: &[(&[u8], &str)] = &[
        // The issue's table.
        (b"<meta charset=\"iso-8859-1\"><p>caf\xE9", "<p>caf\u{e9}</p>"),
        (b"<meta charset=\"iso-8859-1\"><p>\x93q\x94", "<p>\u{201c}q\u{201d}</p>"),
        (
            b"<meta http-equiv=\"Content-Type\" content=\"text/html; charset=iso-8859-1\"><p>caf\xE9",
            "<p>caf\u{e9}</p>",
        ),
        (b"<meta charset=\"latin2\"><p>\xB1", "<p>\u{105}</p>"),
        (b"<p>caf\xE9 \x93q\x94", "<p>caf\u{e9} \u{201c}q\u{201d}</p>"),
        // Deliberate: undeclared valid UTF-8 stays UTF-8 (libxml2: `caf\u{c3}\u{a9}`).
        (b"<p>caf\xC3\xA9", "<p>caf\u{e9}</p>"),
        // A meta that cannot be used is skipped; one in <body> still counts.
        (b"<meta charset=\"bogus\"><meta charset=\"latin2\"><p>\xB1", "<p>\u{105}</p>"),
        (b"<meta charset=\"utf-16\"><p>caf\xE9", "<p>caf\u{e9}</p>"),
        (b"<p>x</p><meta charset=\"latin2\"><p>\xB1", "<p>x</p><meta><p>\u{105}</p>"),
        // Meta text that is not a tag does not count.
        (b"<!--<meta charset=\"latin2\">--><p>\xB1", "<p>\u{b1}</p>"),
        (b"<script><meta charset=\"latin2\"></script><p>\xB1", "<p>\u{b1}</p>"),
        (b"<title><meta charset=\"latin2\"></title><p>\xB1", "<p>\u{b1}</p>"),
        // The first non-ASCII byte in text, a value or a doctype decides first.
        (b"<p>\xE9</p><meta charset=\"latin2\"><p>\xB1", "<p>\u{e9}</p><meta><p>\u{b1}</p>"),
        (
            b"<p title=\"\xB1\"></p><meta charset=\"latin2\"><p>\xB1",
            "<p title=\"\u{b1}\"></p><meta><p>\u{b1}</p>",
        ),
        (b"<!DOCTYPE html SYSTEM \"\xB1\"><meta charset=\"latin2\"><p>\xB1", "<p>\u{b1}</p>"),
        // ... but a non-ASCII tag name does not, and is read as UTF-8.
        (
            b"<x\xC3\xA9><meta charset=\"latin2\"><p>\xB1",
            "<x\u{e9}><meta><p>\u{105}</p></x\u{e9}>",
        ),
        // The text search finds a later http-equiv meta, without the HTML mapping.
        (
            b"<p>a</p><p>b\xB1</p><meta http-equiv=Content-Type content=\"text/html; charset=latin2\">",
            "<p>a</p><p>b\u{105}</p><meta>",
        ),
        (
            b"<p>\x93</p><meta http-equiv=\"Content-Type\" content=\"text/html; charset=iso-8859-1\">",
            "<p>\u{93}</p><meta>",
        ),
        (
            b"<p>caf\xE9</p><meta http-equiv=\"Content-Type\" content=\"text/html; charset=bogus\">",
            "<p>caf\u{fffd}</p><meta>",
        ),
        // Deliberate: a table libxml2 reaches only through iconv (pinned oracle: `\u{c0}`).
        (b"<meta charset=\"windows-1251\"><p>\xC0", "<p>\u{410}</p>"),
    ];
    for (input, expected) in cases {
        assert_eq!(
            body(input),
            *expected,
            "input {:?}",
            String::from_utf8_lossy(input)
        );
    }
}

/// `&lt;` `&gt;` `&quot;` are matched before the entity table: with and without
/// `;`, and near misses, they decode as the table does.
#[test]
fn html_common_references_skip_the_table_without_changing_the_text() {
    for (input, expected) in [
        ("&lt;&gt;&quot;", "<>\""),
        ("&lt&gt&quot", "<>\""),
        ("&ltx;&gtx;&quotx;", "<x;>x;\"x;"),
        ("&l;&g;&quo;", "&l;&g;&quo;"),
        ("&LT;&Lt;", "<\u{226a}"),
    ] {
        assert_eq!(rusty_xml::decode_html_text(input), expected, "{input}");
    }
}

/// The decoder reserves the raw length of a run; the tree must not keep it. A
/// later run joined to the shrunk node keeps all its text.
#[test]
fn html_a_text_node_of_references_keeps_no_raw_length() {
    for unit in ["&amp;", "&lt;", "&gt;", "&quot;", "&nbsp;", "&lt;\0"] {
        let html = format!("<p>{}</p>", unit.repeat(1000));
        let doc = rusty_xml::html_read_memory(html.as_bytes(), None, None, 0).unwrap();
        let text = last_node(&doc);
        let content = &doc.node(text).content;
        assert!(
            content.capacity() <= content.len() * 2,
            "{unit:?}: {} held for {}",
            content.capacity(),
            content.len()
        );
    }

    let html = format!("<p>{}</x>{}</p>", "&lt;".repeat(100), "&gt;".repeat(100));
    let doc = rusty_xml::html_read_memory(html.as_bytes(), None, None, 0).unwrap();
    assert_eq!(
        doc.content(last_node(&doc)),
        format!("{}{}", "<".repeat(100), ">".repeat(100))
    );
}

/// The deepest last child: the text node of a one-paragraph document.
fn last_node(doc: &rusty_xml::XmlDoc) -> rusty_xml::NodeId {
    let mut id = doc.xml_doc_get_root_element().unwrap();
    while let Some(child) = doc.children(id).last() {
        id = child;
    }
    id
}
