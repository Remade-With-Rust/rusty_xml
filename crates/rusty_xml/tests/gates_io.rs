//! The tree, save and the writer, the reader, push, encodings, catalogs and the corpora.
//!
//! Split from `gates.rs` by area (#102); the tests are unchanged.

mod common;

use common::{assert_sax_matches_oracle, oracle_bin, tempfile_dir, workspace_root};

use rusty_xml::{
    default_parse_options, xml_new_text_writer_memory, xml_read_memory, xml_reader_for_memory,
    xml_save_doc, ReaderType, XmlDoc, XML_SAVE_NO_DECL, XML_SAVE_NO_EMPTY,
};

#[test]
fn xml_read_memory_root() {
    let doc = xml_read_memory(b"<a/>", None, None, default_parse_options()).unwrap();
    let root = doc.xml_doc_get_root_element().unwrap();
    assert_eq!(doc.name(root), "a");
}

#[test]
fn save_empty_element() {
    let doc = xml_read_memory(b"<a/>", None, None, default_parse_options()).unwrap();
    let bytes = xml_save_doc(&doc, 0);
    let s = String::from_utf8(bytes).unwrap();
    assert_eq!(s, "<?xml version=\"1.0\"?>\n<a/>\n");
}

#[test]
fn save_no_empty() {
    let doc = xml_read_memory(b"<a/>", None, None, default_parse_options()).unwrap();
    let s = String::from_utf8(xml_save_doc(&doc, XML_SAVE_NO_EMPTY)).unwrap();
    assert_eq!(s, "<?xml version=\"1.0\"?>\n<a></a>\n");
}

#[test]
fn save_no_decl() {
    let doc = xml_read_memory(b"<a/>", None, None, default_parse_options()).unwrap();
    let s = String::from_utf8(xml_save_doc(&doc, XML_SAVE_NO_DECL)).unwrap();
    assert_eq!(s, "<a/>\n");
}

#[test]
fn tree_mutation() {
    let mut doc = XmlDoc::xml_new_doc(Some("1.0"));
    let root = doc.xml_new_node(None, "root");
    doc.xml_doc_set_root_element(root);
    doc.xml_set_prop(root, "id", "1");
    doc.xml_new_child(root, None, "child", Some("x"));
    assert_eq!(doc.xml_get_prop(root, "id").as_deref(), Some("1"));
    let s = String::from_utf8(xml_save_doc(&doc, XML_SAVE_NO_DECL)).unwrap();
    assert!(s.contains("<root id=\"1\">"));
    assert!(s.contains("<child>x</child>"));
}

#[test]
fn writer_document() {
    let mut w = xml_new_text_writer_memory();
    w.start_document(Some("1.0"), None, None).unwrap();
    w.start_element("a").unwrap();
    w.write_attribute("b", "c").unwrap();
    w.write_string("x").unwrap();
    w.end_element().unwrap();
    w.end_document().unwrap();
    let xml = w.into_bytes();
    let doc = xml_read_memory(&xml, None, None, default_parse_options()).unwrap();
    let root = doc.xml_doc_get_root_element().unwrap();
    assert_eq!(doc.name(root), "a");
    assert_eq!(doc.xml_get_prop(root, "b").as_deref(), Some("c"));
    assert_eq!(doc.xml_node_get_content(root), "x");
}

#[test]
fn reader_empty_and_nested() {
    let mut r = xml_reader_for_memory(b"<a><b/></a>", None, None, default_parse_options()).unwrap();
    assert_eq!(r.read(), 1);
    assert_eq!(r.node_type(), ReaderType::Element);
    assert_eq!(r.local_name(), Some("a"));
    assert!(!r.is_empty_element());
    assert_eq!(r.read(), 1);
    assert_eq!(r.local_name(), Some("b"));
    assert!(r.is_empty_element());
    assert_eq!(r.read(), 1);
    assert_eq!(r.node_type(), ReaderType::EndElement);
    assert_eq!(r.local_name(), Some("a"));
    assert_eq!(r.read(), 0);
}

#[test]
fn corpora_parse() {
    for name in [
        "title.xml",
        "slashdot.xml",
        "android-lite.xml",
        "svg-lite.xml",
        "atom-lite.xml",
    ] {
        let p = workspace_root().join("corpora").join(name);
        let bytes = std::fs::read(&p).unwrap_or_else(|_| panic!("missing {}", p.display()));
        xml_read_memory(&bytes, Some(name), None, default_parse_options())
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        if oracle_bin().is_some() {
            assert_sax_matches_oracle(&bytes);
        }
    }
}

#[test]
fn title_xml_exists() {
    assert!(workspace_root().join("corpora/title.xml").exists());
}

#[test]
fn m3_latin1_document() {
    let mut xml = b"<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?><a>".to_vec();
    xml.push(0xE9);
    xml.extend_from_slice(b"</a>");
    let doc = xml_read_memory(&xml, None, None, default_parse_options()).unwrap();
    let root = doc.xml_doc_get_root_element().unwrap();
    assert_eq!(doc.xml_node_get_content(root), "é");
}

#[test]
fn m3_push_parser() {
    let mut ctxt =
        rusty_xml::xml_create_push_parser_ctxt(b"<a", None, None, default_parse_options());
    assert!(rusty_xml::xml_parse_chunk(&mut ctxt, b"/>", 1)
        .unwrap()
        .is_some());
}

#[test]
fn m3_read_io() {
    let data = b"<io/>";
    let mut off = 0;
    let doc = rusty_xml::xml_read_io(
        |buf| {
            let n = (data.len() - off).min(buf.len());
            buf[..n].copy_from_slice(&data[off..off + n]);
            off += n;
            Ok(n)
        },
        None,
        None,
        default_parse_options(),
    )
    .unwrap();
    assert_eq!(doc.name(doc.xml_doc_get_root_element().unwrap()), "io");
}

#[test]
fn m3_catalog_local() {
    let dir = tempfile_dir();
    let cat = dir.join("catalog.xml");
    std::fs::write(
        &cat,
        r#"<?xml version="1.0"?>
<catalog xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">
  <public publicId="-//FOO" uri="foo.dtd"/>
  <system systemId="bar.dtd" uri="local-bar.dtd"/>
</catalog>"#,
    )
    .unwrap();
    let c = rusty_xml::XmlCatalog::xml_load_catalog(&cat).unwrap();
    assert!(c
        .xml_catalog_resolve(Some("-//FOO"), None)
        .unwrap()
        .ends_with("foo.dtd"));
}

/// The push parser used to accumulate the whole document and parse it at
/// terminate, so "push" cost more memory than xml_read_memory, not less. It
/// streams now: content is parsed as each chunk arrives and consumed bytes are
/// released. The result must still be byte-identical to a whole-document parse
/// at EVERY chunk size, which is the only contract that matters here.
#[test]
fn push_parser_streams_and_matches_a_whole_parse() {
    let root = workspace_root();
    let opts = default_parse_options();
    for name in [
        "slashdot.xml",
        "big-300k.xml",
        "big-attr.xml",
        "svg-lite.xml",
        "atom-lite.xml",
        "title.xml",
    ] {
        let path = root.join("corpora").join(name);
        if !path.exists() {
            continue;
        }
        let d = std::fs::read(&path).unwrap();
        let whole = xml_save_doc(&xml_read_memory(&d, None, None, opts).unwrap(), 0);

        // Byte-at-a-time is the harshest split: it lands a boundary inside
        // every construct, including the CRLF that XML must fold to one LF.
        for chunk in [1usize, 2, 3, 7, 997, 65536] {
            let mut ctx = rusty_xml::xml_create_push_parser_ctxt(&[], None, None, opts);
            let mut i = 0;
            while i < d.len() {
                let n = chunk.min(d.len() - i);
                let _ = rusty_xml::xml_parse_chunk(&mut ctx, &d[i..i + n], 0);
                i += n;
            }
            let doc = rusty_xml::xml_parse_chunk(&mut ctx, &[], 1)
                .unwrap_or_else(|e| panic!("{name} chunk={chunk}: {e:?}"))
                .unwrap_or_else(|| panic!("{name} chunk={chunk}: no document"));
            assert_eq!(
                xml_save_doc(&doc, 0),
                whole,
                "{name} chunk={chunk}: streamed result differs from a whole parse"
            );
        }
    }
}

/// It must actually stream: the buffer holds the unparsed tail, not the
/// document seen so far.
#[test]
fn push_parser_does_not_hoard_the_document() {
    let path = workspace_root().join("corpora").join("big-300k.xml");
    if !path.exists() {
        return;
    }
    let d = std::fs::read(&path).unwrap();
    let mut ctx = rusty_xml::xml_create_push_parser_ctxt(&[], None, None, default_parse_options());
    let mut peak = 0usize;
    let mut i = 0;
    while i < d.len() {
        let n = 4096.min(d.len() - i);
        let _ = rusty_xml::xml_parse_chunk(&mut ctx, &d[i..i + n], 0);
        i += n;
        peak = peak.max(ctx.buffered());
    }
    assert!(
        rusty_xml::xml_parse_chunk(&mut ctx, &[], 1)
            .unwrap()
            .is_some(),
        "terminating chunk must produce the document"
    );
    assert!(
        peak < d.len() / 10,
        "peak buffered {peak} of {} bytes -- the push parser is hoarding the document",
        d.len()
    );
}

/// Twelve single-byte encodings beyond ISO-8859 and windows-1252. Real corpora
/// use them -- Cyrillic, Greek, Arabic, Hebrew, Baltic, Turkish, Vietnamese --
/// and each costs 256 bytes of table. The pinned oracle cannot read any of them
/// because it is built ICONV=OFF, so these are checked against the expected
/// text directly rather than against C.
#[test]
fn single_byte_encodings_decode() {
    let opts = default_parse_options();
    // (encoding label, bytes of the high-half characters, expected text)
    let cases: &[(&str, &[u8], &str)] = &[
        (
            "windows-1251",
            &[0xF2, 0xE5, 0xF1, 0xF2],
            "\u{442}\u{435}\u{441}\u{442}",
        ),
        (
            "KOI8-R",
            &[0xD4, 0xC5, 0xD3, 0xD4],
            "\u{442}\u{435}\u{441}\u{442}",
        ),
        ("windows-1253", &[0xE5, 0xEB, 0xEB], "\u{3b5}\u{3bb}\u{3bb}"),
        ("windows-1250", &[0xE8, 0x65, 0xF0], "\u{10d}e\u{111}"),
        ("IBM866", &[0xE2, 0xA5, 0xE1], "\u{442}\u{435}\u{441}"),
        ("macintosh", &[0x8E], "\u{e9}"),
    ];
    for (label, high, want) in cases {
        let mut doc = format!("<?xml version=\"1.0\" encoding=\"{label}\"?><d>").into_bytes();
        doc.extend_from_slice(high);
        doc.extend_from_slice(b"</d>");
        let d = xml_read_memory(&doc, None, None, opts)
            .unwrap_or_else(|e| panic!("{label} should decode: {e:?}"));
        let mut text = String::new();
        for i in 0..d.len() {
            let id = rusty_xml::NodeId(i as u32);
            if d.kind(id) == rusty_xml::NodeKind::Text {
                text.push_str(&d.node(id).content);
            }
        }
        assert_eq!(&text, want, "{label} decoded wrongly");
    }
}

/// Two streaming defects found by differential fuzzing -- feeding mutated
/// documents through both paths and comparing -- which no single-split test
/// could reach.
#[test]
fn streaming_handles_encodings_and_split_characters() {
    let opts = default_parse_options();
    let run = |d: &[u8], chunk: usize| -> Option<Vec<u8>> {
        let mut c = rusty_xml::xml_create_push_parser_ctxt(&[], None, None, opts);
        let mut i = 0;
        while i < d.len() {
            let n = chunk.min(d.len() - i);
            if rusty_xml::xml_parse_chunk(&mut c, &d[i..i + n], 0).is_err() {
                return None;
            }
            i += n;
        }
        rusty_xml::xml_parse_chunk(&mut c, &[], 1)
            .ok()
            .flatten()
            .map(|x| xml_save_doc(&x, 0))
    };
    let cases: Vec<Vec<u8>> = vec![
        // Not UTF-8: the streaming path hands raw bytes to the parser and
        // cannot convert as it goes, so these must fall back to buffering.
        b"<?xml version=\"1.0\" encoding=\"windows-1251\"?><d>\xf2\xe5\xf1\xf2</d>".to_vec(),
        b"<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?><d>\xe9</d>".to_vec(),
        // A BOM shifts every offset.
        b"\xef\xbb\xbf<r>bom</r>".to_vec(),
        // Multi-byte characters split across a chunk boundary: 2-, 3- and
        // 4-byte sequences, plus CRLF which folds to one LF.
        "<r>caf\u{e9} \u{65e5}\u{672c} \u{1F600}</r>"
            .as_bytes()
            .to_vec(),
        b"<r>a\r\nb\rc</r>".to_vec(),
        "<r a=\"\u{1F600}\">\u{e9}</r>".as_bytes().to_vec(),
    ];
    for d in cases {
        let whole = xml_read_memory(&d, None, None, opts)
            .ok()
            .map(|x| xml_save_doc(&x, 0));
        for chunk in [1usize, 2, 3, 5, 64] {
            assert_eq!(
                run(&d, chunk),
                whole,
                "chunk={chunk} differs from a whole parse for {:?}",
                String::from_utf8_lossy(&d)
            );
        }
    }
}

/// `--format` must re-indent, not echo the source indentation back.
///
/// The writer disables formatting for any element with a text child -- as
/// libxml2's does -- so pretty-printing only works if the blank text between
/// tags is dropped at PARSE time. xmllint does that by making --format imply
/// noblanks; we did not, so an already-indented document came back with its
/// original spacing and no reformatting at all. On the 300 KB corpus 1699
/// lines differed from C.
#[test]
fn format_reindents_rather_than_echoing_source_whitespace() {
    let src = b"<r>\n <a>\n  <b>x</b>\n </a>\n</r>";
    // Source is indented by 1 and 2 spaces; the writer's unit is 2 spaces, so
    // a real reformat must widen it.
    let doc = xml_read_memory(
        src,
        None,
        None,
        default_parse_options() | rusty_xml::XML_PARSE_NOBLANKS,
    )
    .expect("parses");
    let out = String::from_utf8(xml_save_doc(&doc, rusty_xml::XML_SAVE_FORMAT)).unwrap();
    assert!(out.contains("\n  <a>"), "level 1 not reindented:\n{out}");
    assert!(
        out.contains("\n    <b>x</b>"),
        "level 2 not reindented:\n{out}"
    );

    // Without noblanks the blank text nodes survive and formatting is
    // suppressed -- that is libxml2's behaviour too, and why the flag matters.
    let kept = xml_read_memory(src, None, None, default_parse_options()).expect("parses");
    let out2 = String::from_utf8(xml_save_doc(&kept, rusty_xml::XML_SAVE_FORMAT)).unwrap();
    assert!(
        out2.contains("\n <a>"),
        "blank text should have been preserved:\n{out2}"
    );
}

/// Saving a document must not lose its DOCTYPE.
///
/// The writer never emitted one, so a read-modify-write silently dropped every
/// entity, ATTLIST default and notation the document declared. Found by
/// widening the corpus past the original seven files.
///
/// We emit the internal subset VERBATIM. libxml2 re-serializes it from its
/// parsed form, which reorders the declarations and respaces the content
/// models; faithful to the meaning, but not to the document. This is the one
/// deliberate serialization divergence from C.
#[test]
fn the_doctype_survives_a_round_trip() {
    let src = concat!(
        "<!DOCTYPE cat [\n",
        "  <!ELEMENT cat (item+)>\n",
        "  <!ATTLIST item id ID #REQUIRED>\n",
        "  <!ENTITY co \"Example Ltd\">\n",
        "]>\n<cat><item id=\"a\">&co;</item></cat>"
    );
    let doc = xml_read_memory(src.as_bytes(), None, None, default_parse_options()).unwrap();
    let out = String::from_utf8(xml_save_doc(&doc, 0)).unwrap();
    assert!(
        out.contains("<!DOCTYPE cat ["),
        "no doctype in output:\n{out}"
    );
    assert!(
        out.contains("<!ENTITY co \"Example Ltd\">"),
        "subset lost:\n{out}"
    );
    // And it must still parse, with the entity still declared.
    let again = xml_read_memory(out.as_bytes(), None, None, default_parse_options()).unwrap();
    assert!(String::from_utf8(xml_save_doc(&again, 0))
        .unwrap()
        .contains("<!ENTITY co"));

    // External identifiers round-trip too.
    let ext = "<!DOCTYPE html PUBLIC \"-//W3C//DTD XHTML 1.0 Strict//EN\" \
               \"http://www.w3.org/TR/xhtml1/DTD/xhtml1-strict.dtd\">\n<html/>";
    let d = xml_read_memory(ext.as_bytes(), None, None, default_parse_options()).unwrap();
    let o = String::from_utf8(xml_save_doc(&d, 0)).unwrap();
    assert!(
        o.contains("PUBLIC \"-//W3C//DTD XHTML 1.0 Strict//EN\""),
        "external id lost:\n{o}"
    );
    // XHTML serializes empty elements as `<html />`, with the space, so that
    // pre-XML HTML parsers do not read the slash as part of the name.
    assert!(o.contains("<html />"), "not XHTML empty-tag form:\n{o}");
}

/// Indentation stops growing at 60 columns, as libxml2's does.
///
/// C keeps a fixed 60-character indent buffer and writes as much of it as the
/// level calls for. We grew without limit, so a deep document diverged from C
/// at level 31 with the default two-space unit.
#[test]
fn indentation_is_capped_like_c() {
    let mut src = String::from("<r>");
    for i in 0..80 {
        src.push_str(&format!("<l n=\"{i}\">"));
    }
    src.push('x');
    for _ in 0..80 {
        src.push_str("</l>");
    }
    src.push_str("</r>");
    let doc = xml_read_memory(src.as_bytes(), None, None, default_parse_options()).unwrap();
    let out = String::from_utf8(xml_save_doc(&doc, rusty_xml::XML_SAVE_FORMAT)).unwrap();
    let deepest = out
        .lines()
        .map(|l| l.len() - l.trim_start().len())
        .max()
        .unwrap();
    assert_eq!(
        deepest, 60,
        "indent should cap at 60 columns, got {deepest}"
    );
}

/// A declared encoding that contradicts the byte-order mark is reported.
///
/// A UTF-16 file declaring `utf-8` decodes correctly from the mark, and we
/// said nothing at all about the contradiction -- exactly the kind of thing
/// that bites the next program along. libxml2 reports it and carries on, so we
/// do too, and the message is on the document because the default SAX handler
/// discards errors and a tree-parsing caller would never see it.
#[test]
fn a_lying_encoding_declaration_is_reported() {
    // UTF-16BE with a BOM, declaring utf-8.
    let text = "<?xml version='1.0' encoding='utf-8'?><x/>";
    let mut bytes = vec![0xFE, 0xFF];
    for c in text.encode_utf16() {
        bytes.extend_from_slice(&c.to_be_bytes());
    }
    let doc = xml_read_memory(&bytes, None, None, default_parse_options())
        .expect("must still parse -- the mark is authoritative");
    assert!(
        doc.warnings
            .iter()
            .any(|w| w.contains("doesn't match auto-detected")),
        "no mismatch reported: {:?}",
        doc.warnings
    );

    // An honest declaration says nothing.
    let plain = b"<?xml version='1.0' encoding='utf-8'?><x/>";
    let doc = xml_read_memory(plain, None, None, default_parse_options()).unwrap();
    assert!(
        doc.warnings.is_empty(),
        "false positive: {:?}",
        doc.warnings
    );
}
