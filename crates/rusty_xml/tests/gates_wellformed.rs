//! Well-formedness, DTD parsing, entities, namespaces and the limits on hostile input.
//!
//! Split from `gates.rs` by area (#102); the tests are unchanged.

use rusty_xml::{
    default_parse_options, xml_read_memory, xml_save_doc, xml_sax_parse_memory, SaxRecorder, XmlDoc,
};

/// The XML side must stay panic-free on the same shapes.
#[test]
fn xml_entry_points_do_not_panic_on_malformed_input() {
    let opts = default_parse_options();
    for case in [
        &b"<r\xdd\xb7/>"[..],
        &b"<r>\xff\xfe</r>"[..],
        &b"<r a=\"\xc3\"/>"[..],
        &b"<r>\x00</r>"[..],
        &b"<?xml"[..],
        &b"<!DOCTYPE d [<!ENTITY e \"\xdd"[..],
    ] {
        let _ = xml_read_memory(case, None, None, opts);
        let mut rec = SaxRecorder::new();
        let _ = xml_sax_parse_memory(case, opts, &mut rec);
        if let Ok(mut r) = rusty_xml::xml_reader_for_memory(case, None, None, opts) {
            let mut n = 0;
            while r.read() == 1 {
                n += 1;
                if n > 10_000 {
                    break;
                }
            }
        }
    }
}

/// Defaulted attributes are an amplification vector: 13 KB with 200 ATTLIST
/// defaults expanded to 402,002 nodes (~74 MB) unbounded. libxml2 caps entity
/// amplification for the same reason. The bound must reject that WITHOUT
/// rejecting a real DTD-heavy document, so both directions are pinned here.
#[test]
fn attlist_default_amplification_is_bounded() {
    // Defaulting is what amplifies, and defaulting is opt-in (XML_PARSE_DTDATTR)
    // exactly as it is in libxml2 -- a plain parse adds no attributes at all, so
    // the bound only has anything to do when the flag asks for it.
    let opts = default_parse_options() | rusty_xml::XML_PARSE_DTDATTR;
    // abusive: ~30 defaulted attributes per input byte
    let decls: String = (0..200)
        .map(|i| format!("<!ATTLIST e a{i} CDATA \"d\">\n"))
        .collect();
    let body: String = (0..2000).map(|_| "<e/>".to_string()).collect();
    let bomb = format!("<!DOCTYPE r [<!ELEMENT e ANY>\n{decls}]><r>{body}</r>");
    assert!(
        xml_read_memory(bomb.as_bytes(), None, None, opts).is_err(),
        "a 13 KB document must not be allowed to expand to 400k attributes"
    );

    // legitimate: ~0.2 defaulted attributes per input byte, which libxml2 accepts
    let decls: String = (0..5)
        .map(|i| format!("<!ATTLIST e a{i} CDATA \"d{i}\">\n"))
        .collect();
    let body: String = (0..4000).map(|i| format!("<e id=\"{i}\">t</e>")).collect();
    let ok = format!("<!DOCTYPE r [<!ELEMENT e ANY>\n{decls}]><r>{body}</r>");
    assert!(
        xml_read_memory(ok.as_bytes(), None, None, opts).is_ok(),
        "the bound must not reject a document the C oracle accepts"
    );
}

/// Duplicate-attribute detection scanned the accepted attributes, so one tag
/// with many attributes was O(n^2) in both parsers: 100,000 took 12 s as XML
/// and 7 s as HTML (#21). At 200,000 the scan took 96 s as XML and 35 s as
/// HTML in a release build, and the sets take under a second in a debug one,
/// so the bound fails the scan on any machine without timing the sets.
#[test]
fn many_attributes_on_one_element_is_not_quadratic() {
    let wide: String = (0..200_000).map(|i| format!(" a{i}=\"v\"")).collect();
    let started = std::time::Instant::now();
    let doc = xml_read_memory(
        format!("<r{wide}/>").as_bytes(),
        None,
        None,
        default_parse_options(),
    )
    .expect("200,000 attributes parse as XML");
    assert_eq!(doc.len(), 200_002, "every attribute becomes a node");
    let doc = rusty_xml::html_read_memory(format!("<div{wide}>").as_bytes(), None, None, 0)
        .expect("200,000 attributes parse as HTML");
    assert!(doc.len() > 200_000, "every attribute becomes a node");
    let took = started.elapsed();
    assert!(
        took < std::time::Duration::from_secs(10),
        "200,000 attributes on one tag took {took:?}: the duplicate check is quadratic again"
    );

    let opts = default_parse_options();
    let build = |k: usize| {
        let mut s = String::from("<r");
        for i in 0..k {
            s.push_str(&format!(" a{i}=\"v\""));
        }
        s.push_str("/>");
        s
    };
    for k in [1000usize, 8000] {
        let doc = xml_read_memory(build(k).as_bytes(), None, None, opts)
            .unwrap_or_else(|e| panic!("{k} attributes should parse: {e:?}"));
        assert_eq!(doc.len(), k + 2, "every attribute becomes a node");
    }
    // duplicates must still be caught once the set path is active
    let mut dup = String::from("<r");
    for i in 0..40 {
        dup.push_str(&format!(" a{i}=\"v\""));
    }
    dup.push_str(" a7=\"again\"/>");
    assert!(
        xml_read_memory(dup.as_bytes(), None, None, opts).is_err(),
        "a repeated attribute must be rejected on the set path too"
    );
}

/// The XML duplicate checks give the same verdicts on the set path (past 32
/// attributes) as on the scan path, each verified against xmllint 2.15.3: a
/// repeated QName is fatal, two prefixes bound to one URI are a namespace
/// error the parse survives, and one local name under two URIs is fine.
#[test]
fn xml_duplicate_attribute_verdicts_hold_past_32_attributes() {
    let opts = default_parse_options();
    let parses = |attrs: &str| {
        let many: String = (0..40).map(|i| format!(" a{i}=\"v\"")).collect();
        let doc = format!("<r xmlns:p=\"u\" xmlns:q=\"u\" xmlns:z=\"other\"{many} {attrs}/>");
        xml_read_memory(doc.as_bytes(), None, None, opts).is_ok()
    };
    assert!(
        !parses("p:a=\"1\" p:a=\"2\""),
        "a repeated prefixed QName is fatal"
    );
    assert!(
        !parses("a39=\"again\""),
        "a repeat of the 40th attribute is fatal"
    );
    assert!(
        parses("p:a=\"1\" q:a=\"2\""),
        "one URI under two prefixes is not fatal"
    );
    assert!(
        parses("p:a=\"1\" z:a=\"2\" a=\"3\""),
        "one local name under two URIs is fine"
    );

    // The switch from scan to set happens at the 33rd attribute.
    for count in [31usize, 32, 33, 34] {
        let many: String = (0..count).map(|i| format!(" a{i}=\"v\"")).collect();
        assert!(
            xml_read_memory(format!("<r{many}/>").as_bytes(), None, None, opts).is_ok(),
            "{count} distinct attributes parse"
        );
        for repeat in [0, count - 1] {
            let doc = format!("<r{many} a{repeat}=\"again\"/>");
            assert!(
                xml_read_memory(doc.as_bytes(), None, None, opts).is_err(),
                "a repeat of attribute {repeat} of {count} is rejected"
            );
        }
    }
}

/// The parser used to recurse on document depth, so the cap had to sit below
/// the stack limit -- 64, because a debug build overflowed at 95 and a stack
/// overflow aborts the process. The content loop is iterative now, so depth
/// costs no stack and the cap is a policy limit again. This must hold in BOTH
/// build profiles: debug is where the old parser died first.
#[test]
fn deep_nesting_costs_no_stack_in_any_build_profile() {
    let build = |d: usize| {
        let mut s = String::from("<r>");
        for _ in 0..d {
            s.push_str("<a>");
        }
        s.push('x');
        for _ in 0..d {
            s.push_str("</a>");
        }
        s.push_str("</r>");
        s
    };
    let def = default_parse_options();
    let huge = def | rusty_xml::XML_PARSE_HUGE;

    // Far past where the recursive parser aborted in debug (95 levels).
    for d in [100usize, 1_000, 4_000] {
        assert!(
            xml_read_memory(build(d).as_bytes(), None, None, def).is_ok(),
            "{d} levels must parse; the parser no longer recurses on depth"
        );
    }
    // Still a policy limit, and it returns an error rather than dying.
    assert!(xml_read_memory(build(6_000).as_bytes(), None, None, def).is_err());
    // HUGE lifts it, which it can now do safely.
    assert!(xml_read_memory(build(20_000).as_bytes(), None, None, huge).is_ok());
}

/// XML is not HTML: only the five predefined entities exist, and an unknown one
/// is an error rather than literal text. The HTML change must not leak here.
#[test]
fn xml_entity_rules_are_unchanged_by_the_html_table() {
    let opts = default_parse_options();
    let doc = xml_read_memory(b"<r>&lt;&gt;&amp;&apos;&quot;</r>", None, None, opts).unwrap();
    assert_eq!(
        String::from_utf8_lossy(&xml_save_doc(&doc, 0))
            .trim_end()
            .lines()
            .last()
            .unwrap(),
        "<r>&lt;&gt;&amp;'\"</r>"
    );
    assert!(
        xml_read_memory(b"<r>&eacute;</r>", None, None, opts).is_err(),
        "an HTML name is not an XML entity"
    );
}

/// XML_PARSE_RECOVER was a declared constant that nothing read, so one bad byte
/// anywhere cost the caller the entire document. That is the wrong trade for a
/// converter: real-world markup is broken, and the text is still worth having.
/// Verified against `xmllint --recover`, which produces the same trees.
#[test]
fn recover_yields_a_partial_document_instead_of_nothing() {
    let strict = default_parse_options();
    let recover = strict | rusty_xml::XML_PARSE_RECOVER;
    let text_of = |d: &XmlDoc| {
        let mut t = String::new();
        for i in 0..d.len() {
            let id = rusty_xml::NodeId(i as u32);
            if d.kind(id) == rusty_xml::NodeKind::Text {
                t.push_str(&d.node(id).content);
            }
        }
        t
    };

    // Truncated mid-document: the text before the break must survive.
    let trunc = b"<d><e>text that should survive";
    assert!(xml_read_memory(trunc, None, None, strict).is_err());
    let d = xml_read_memory(trunc, None, None, recover).expect("recover yields a tree");
    assert!(text_of(&d).contains("text that should survive"));

    // An undeclared namespace prefix -- endemic in scraped markup -- is a
    // namespace error, not a well-formedness one. libxml2 reports it and exits
    // zero, so it must not be fatal for us either, in EITHER mode. Refusing
    // input C accepts is a worse trade than any conformance case, and it cost
    // us a valid one outright: `<A.-:x/>` is a legal Name whose colon is not a
    // prefix at all.
    let ns = b"<r><a:e>body</a:e></r>";
    for opts in [strict, recover] {
        let d = xml_read_memory(ns, None, None, opts).expect("must not be fatal");
        assert!(text_of(&d).contains("body"));
    }

    // An entity we cannot resolve keeps its reference rather than killing the parse.
    let ent = b"<?xml version=\"1.0\"?>\n<!DOCTYPE d [<!ENTITY c SYSTEM \"x.xml\">]>\n<d>before &c; after</d>";
    assert!(xml_read_memory(ent, None, None, strict).is_err());
    let d = xml_read_memory(ent, None, None, recover).expect("recover yields a tree");
    let t = text_of(&d);
    assert!(
        t.contains("before") && t.contains("after"),
        "surrounding text kept: {t:?}"
    );

    // Recovery must not change a well-formed parse.
    let good = b"<r a=\"1\"><b>t</b><!--c--></r>";
    assert_eq!(
        xml_save_doc(&xml_read_memory(good, None, None, strict).unwrap(), 0),
        xml_save_doc(&xml_read_memory(good, None, None, recover).unwrap(), 0),
    );
}

/// An entity's replacement text was returned VERBATIM, so a nested reference
/// reached the tree as literal text and the serializer escaped it:
/// `<!ENTITY b "&a;&a;">` referenced as `&b;` produced `&amp;a;&amp;a;` instead
/// of the expansion. Silent corruption of a legal document.
///
/// Expanding recursively IS the billion-laughs vector, so the bound arrives in
/// the same commit as the recursion, never after it.
#[test]
fn nested_entities_expand_and_bombs_are_refused() {
    let opts = default_parse_options();
    let text_of = |d: &XmlDoc| {
        let mut t = String::new();
        for i in 0..d.len() {
            let id = rusty_xml::NodeId(i as u32);
            if d.kind(id) == rusty_xml::NodeKind::Text {
                t.push_str(&d.node(id).content);
            }
        }
        t
    };

    let nested = b"<?xml version=\"1.0\"?>\n<!DOCTYPE d [\n<!ENTITY a \"AAA\">\n<!ENTITY b \"&a;&a;\">\n<!ENTITY c \"&b;-&b;\">\n]>\n<d>[&c;]</d>";
    let d = xml_read_memory(nested, None, None, opts).expect("nested entities are legal");
    assert_eq!(
        text_of(&d),
        "[AAAAAA-AAAAAA]",
        "nested references must expand"
    );

    // Predefined entities and character references inside a replacement.
    let mixed =
        b"<?xml version=\"1.0\"?>\n<!DOCTYPE d [<!ENTITY e \"&lt;&#65;&#x42;&gt;\">]>\n<d>&e;</d>";
    let d = xml_read_memory(mixed, None, None, opts).unwrap();
    assert_eq!(text_of(&d), "<AB>");

    // Billion laughs, at three depths. Each must be refused, not expanded.
    for depth in [6usize, 9, 12] {
        let mut s =
            String::from("<?xml version=\"1.0\"?>\n<!DOCTYPE l [\n<!ENTITY l0 \"aaaaaaaaaa\">\n");
        for i in 1..=depth {
            s.push_str(&format!("<!ENTITY l{i} \""));
            for _ in 0..10 {
                s.push_str(&format!("&l{};", i - 1));
            }
            s.push_str("\">\n");
        }
        s.push_str(&format!("]>\n<l>&l{depth};</l>"));
        assert!(
            xml_read_memory(s.as_bytes(), None, None, opts).is_err(),
            "a {depth}-deep entity bomb must be refused"
        );
    }
}

/// A deep tree must not take the process down on ANY path.
///
/// Three of these were live aborts. The HTML parser silently never nested, so
/// no deep HTML tree existed to crash on; fixing that reintroduced deep trees
/// and exposed a recursive `write_node`, which overflowed saving a 2000-deep
/// document -- inside our own MAX_DEPTH of 5000. Canonicalization recursed too.
/// The writer is now iterative; c14n is bounded and reports instead of dying.
#[test]
fn deep_tree_never_aborts_on_any_path() {
    let deep = |n: usize| -> Vec<u8> {
        format!("<r>{}t{}</r>", "<a x='1'>".repeat(n), "</a>".repeat(n)).into_bytes()
    };
    // Right under the parser's own limit: whatever it accepts, it must handle.
    let d = deep(4_990);
    let doc = xml_read_memory(&d, None, None, default_parse_options()).expect("parses");
    assert!(!xml_save_doc(&doc, 0).is_empty());
    assert!(
        !xml_save_doc(&doc, 1).is_empty(),
        "--format must not overflow either"
    );
    // Canonicalization is iterative too now, so it simply works at depth.
    assert!(!rusty_xml::xml_c14n_doc_dump_memory(&doc, false, true)
        .unwrap()
        .is_empty());
    assert!(!rusty_xml::xml_c14n_doc_dump_memory(&doc, true, true)
        .unwrap()
        .is_empty());
    drop(doc); // recursive Drop would land here

    // HTML stops at libxml2's 256 levels by default (#48); with the cap
    // lifted, a 50,000-deep tree must still save safely.
    let h = format!(
        "<html><body>{}x{}</body></html>",
        "<div>".repeat(50_000),
        "</div>".repeat(50_000)
    );
    let uncapped = rusty_xml::ParseSettings::new().with_max_depth(-1);
    let hdoc =
        rusty_xml::html_read_memory_with(h.as_bytes(), None, None, 0, &uncapped).expect("parses");
    assert!(!xml_save_doc(&hdoc, 0).is_empty());
}

/// Every literal in the language must be character-validated, not just text.
///
/// Character data was checked; attribute values, CDATA, entity values and
/// ATTLIST defaults were not. A C0 control byte in any of them was accepted
/// and the writer quietly substituted U+FFFD for it on the way out, so the
/// document came back holding a character it never contained -- and an ATTLIST
/// default propagated that into every element that took the default. C rejects
/// all four.
///
/// Found by the fuzzer, not by reading: the round-trip check saw the first
/// save escape the character as &#xFFFD; and the second emit it raw, which
/// made serialization non-idempotent.
#[test]
fn invalid_characters_are_rejected_in_every_literal() {
    let opts = default_parse_options();
    let cases: &[(&str, &[u8])] = &[
        ("attribute value", b"<a k=\"x\x1fy\">t</a>"),
        ("CDATA", b"<a><![CDATA[x\x1fy]]></a>"),
        (
            "entity value",
            b"<!DOCTYPE a [<!ENTITY e \"v\x1f\">]><a>&e;</a>",
        ),
        (
            "ATTLIST default",
            b"<!DOCTYPE a [<!ATTLIST a k CDATA 'd\x1f'>]><a/>",
        ),
        ("character data", b"<a>x\x1fy</a>"),
    ];
    for (what, src) in cases {
        assert!(
            xml_read_memory(src, None, None, opts).is_err(),
            "invalid character accepted in {what}"
        );
    }
    // The control characters XML does allow must still pass, in all of them.
    for src in [
        &b"<a k=\"x\ty\nz\rw\">t</a>"[..],
        &b"<a><![CDATA[x\ty]]></a>"[..],
        &b"<!DOCTYPE a [<!ENTITY e \"v\tw\">]><a>&e;</a>"[..],
    ] {
        assert!(
            xml_read_memory(src, None, None, opts).is_ok(),
            "legal whitespace rejected: {:?}",
            String::from_utf8_lossy(src)
        );
    }
}

/// A malformed internal subset must be reported, not silently dropped.
///
/// The subset was parsed with `unwrap_or_default()`, so ANY error in it threw
/// the whole DTD away and left an empty one. The entities and ATTLIST defaults
/// it declared vanished, and the failure surfaced later as a bogus "entity not
/// defined" pointing at the reference rather than the declaration.
#[test]
fn a_broken_internal_subset_is_reported_not_discarded() {
    let src = b"<!DOCTYPE a [<!ENTITY e \"v\x1f\">]><a>&e;</a>";
    let e = xml_read_memory(src, None, None, default_parse_options()).unwrap_err();
    assert!(
        e.message.contains("invalid character"),
        "blamed the wrong thing: {e}"
    );
    // Recovery still tolerates it -- that is what recovery is for.
    assert!(
        xml_read_memory(
            src,
            None,
            None,
            default_parse_options() | rusty_xml::XML_PARSE_RECOVER
        )
        .is_ok(),
        "recover mode should still produce a tree"
    );
}

/// A doctype is attacker-controlled text like everything else.
///
/// The first cut of the doctype reader sliced it by byte index -- `[2..9]` for
/// the keyword and `[9..]` for the body -- which panics when the index lands
/// inside a multi-byte character. The fuzzer hit it on the first run.
#[test]
fn a_malformed_doctype_does_not_panic() {
    for src in [
        "<!\u{1F600}",
        "<!DOCTYP\u{e9}",
        "<!DOCTYPE\u{1F600}>",
        "<!DOCTYPE html PUBLIC \"\u{1F600}",
        "<!DOCTYPE html SYSTEM '",
        "<!D",
        "<!",
        "<!DOCTYPE",
    ] {
        let _ = rusty_xml::html_read_memory(src.as_bytes(), None, None, 0);
    }
}

/// Declaration syntax in the internal subset is checked, not skimmed.
///
/// The subset parser was a lenient scanner: it took anything up to the next
/// '>' and shrugged. Every case below is one the W3C suite rejects and we
/// accepted, and each is a real ambiguity -- an unquoted default silently
/// became an empty string, and a bad enumeration silently lost its members.
#[test]
fn malformed_declarations_are_rejected() {
    let bad = [
        // Entity declarations.
        (
            "no space after entity name",
            "<!DOCTYPE d [<!ENTITY foo\"text\">]><d/>",
        ),
        (
            "PUBLIC needs two literals",
            "<!DOCTYPE d [<!ENTITY e PUBLIC \"only one\">]><d/>",
        ),
        (
            "no space between literals",
            "<!DOCTYPE d [<!ENTITY e PUBLIC \"a\"\"b\">]><d/>",
        ),
        (
            "SGML comment in a decl",
            "<!DOCTYPE d [<!ENTITY e \"v\" -- c -->]><d/>",
        ),
        // Attribute-list declarations.
        (
            "comma in an enumeration",
            "<!DOCTYPE d [<!ATTLIST d a (foo,bar) #IMPLIED>]><d/>",
        ),
        (
            "unquoted default value",
            "<!DOCTYPE d [<!ATTLIST d a NMTOKEN v1>]><d/>",
        ),
        (
            "NAME is not an AttType",
            "<!DOCTYPE d [<!ATTLIST d a NAME #IMPLIED>]><d/>",
        ),
    ];
    for (what, src) in bad {
        assert!(
            xml_read_memory(src.as_bytes(), None, None, default_parse_options()).is_err(),
            "accepted a malformed declaration: {what}"
        );
    }

    // The well-formed equivalents must still parse, or the strictness is just
    // breakage wearing a hat.
    let good = [
        "<!DOCTYPE d [<!ENTITY foo \"text\">]><d>&foo;</d>",
        "<!DOCTYPE d [<!ENTITY e PUBLIC \"pub\" \"sys\">]><d/>",
        "<!DOCTYPE d [<!ATTLIST d a (foo|bar) #IMPLIED>]><d a=\"foo\"/>",
        "<!DOCTYPE d [<!ATTLIST d a NMTOKEN 'v1'>]><d/>",
        "<!DOCTYPE d [<!ATTLIST d a CDATA #REQUIRED>]><d a=\"x\"/>",
        "<!DOCTYPE d [<!ATTLIST d a CDATA #FIXED 'k'>]><d/>",
        "<!DOCTYPE d [<!NOTATION n SYSTEM 'x'><!ATTLIST d a NOTATION (n) #IMPLIED>]><d/>",
        "<!DOCTYPE d [<!ENTITY e SYSTEM 'x' NDATA gif>]><d/>",
    ];
    for src in good {
        assert!(
            xml_read_memory(src.as_bytes(), None, None, default_parse_options()).is_ok(),
            "rejected a well-formed declaration: {src}"
        );
    }
}

/// A character reference belongs to the text run it sits in.
///
/// Every reference was flushed into a text node of its own, so `&#65; &#66;`
/// became three nodes and the middle one was whitespace-only --
/// XML_PARSE_NOBLANKS then deleted it and `A B` came back as `AB`. Losing a
/// space between two character references is silent text corruption, and
/// rag-converter reads exactly this kind of text.
#[test]
fn a_character_reference_does_not_split_the_text_run() {
    let src = b"<r><a>&#65; &#66; C</a><b>x &#67; y</b></r>";
    for opts in [
        default_parse_options(),
        default_parse_options() | rusty_xml::XML_PARSE_NOBLANKS,
    ] {
        let doc = xml_read_memory(src, None, None, opts).unwrap();
        let out = String::from_utf8(xml_save_doc(&doc, 0)).unwrap();
        assert!(out.contains("<a>A B C</a>"), "lost a space: {out}");
        assert!(out.contains("<b>x C y</b>"), "lost a space: {out}");
    }
}

/// Completing attributes from ATTLIST defaults is opt-in, as it is in C.
///
/// We did it on every parse. libxml2 does it for XML_PARSE_DTDATTR -- xmllint's
/// --dtdattr -- and not otherwise, not even for --valid. So any document with
/// an ATTLIST default came back carrying attributes libxml2 would not have
/// added, and serialized differently from C for that reason alone.
#[test]
fn attlist_defaults_are_opt_in_like_c() {
    let src = b"<!DOCTYPE r [<!ELEMENT e ANY><!ATTLIST e k CDATA \"dflt\">]><r><e/></r>";

    let plain = xml_read_memory(src, None, None, default_parse_options()).unwrap();
    let out = String::from_utf8(xml_save_doc(&plain, 0)).unwrap();
    // The serialized DOCTYPE carries the word too, so look at the element.
    assert!(
        out.contains("<e/>"),
        "a plain parse must not add defaults:\n{out}"
    );

    let with = xml_read_memory(
        src,
        None,
        None,
        default_parse_options() | rusty_xml::XML_PARSE_DTDATTR,
    )
    .unwrap();
    let out = String::from_utf8(xml_save_doc(&with, 0)).unwrap();
    assert!(out.contains("k=\"dflt\""), "DTDATTR must add them:\n{out}");

    // Validation does NOT imply defaulting -- C is the same.
    let valid = xml_read_memory(
        src,
        None,
        None,
        default_parse_options() | rusty_xml::XML_PARSE_DTDVALID,
    )
    .unwrap();
    let out = String::from_utf8(xml_save_doc(&valid, 0)).unwrap();
    assert!(
        out.contains("<e/>"),
        "--valid must not add defaults:\n{out}"
    );
}

/// The entity graph in a DTD has well-formedness constraints of its own.
///
/// General entity references are kept verbatim in entity values and attribute
/// defaults, because they are expanded at the point of use. Nothing then looked
/// at them, so a literal could reference an entity that was never declared, or
/// one declared NDATA (which may not be referenced at all), or itself through a
/// cycle. A cycle only surfaced later as a depth-limit error naming the wrong
/// entity.
#[test]
fn the_entity_graph_is_checked() {
    let bad = [
        ("undeclared in a default", "<!DOCTYPE d [<!ATTLIST d a CDATA \"&foo;\">]><d/>"),
        ("unparsed entity referenced", "<!DOCTYPE d [<!NOTATION n SYSTEM \"s\"><!ENTITY e SYSTEM \"x\" NDATA n><!ATTLIST d a CDATA \"&e;\">]><d/>"),
        ("direct cycle", "<!DOCTYPE d [<!ENTITY e \"&e;\">]><d/>"),
        ("indirect cycle", "<!DOCTYPE d [<!ENTITY a \"&b;\"><!ENTITY b \"&c;\"><!ENTITY c \"&a;\">]><d/>"),
    ];
    for (what, src) in bad {
        assert!(
            xml_read_memory(src.as_bytes(), None, None, default_parse_options()).is_err(),
            "accepted a broken entity graph: {what}"
        );
    }
    // A chain that terminates is fine, and so are the predefined entities.
    let good = "<!DOCTYPE d [<!ENTITY a \"x&b;\"><!ENTITY b \"y&amp;z\">]><d>&a;</d>";
    assert!(xml_read_memory(good.as_bytes(), None, None, default_parse_options()).is_ok());
}

/// Three ways a perfectly valid document was rejected or mis-validated.
///
/// All three were found by the conformance suite, and all three are the kind
/// that only show up on documents nobody in the corpus happened to write.
#[test]
fn valid_documents_that_used_to_be_rejected() {
    let opts = default_parse_options();

    // The DTD's own name parser was ASCII-only, so a non-ASCII element name in
    // a declaration came back empty and the document was refused -- while the
    // document body accepted the very same name.
    let thai = "<!DOCTYPE \u{0e40}\u{0e08} [<!ELEMENT \u{0e40}\u{0e08} (#PCDATA)>]>\
                <\u{0e40}\u{0e08}>x</\u{0e40}\u{0e08}>";
    assert!(
        xml_read_memory(thai.as_bytes(), None, None, opts).is_ok(),
        "non-ASCII name rejected in the DTD"
    );

    // An apostrophe inside a comment in the internal subset is not a quote.
    // It opened one that never closed, so the scan ate the rest of the file.
    let apos = "<!DOCTYPE d [\n<!--NOTE: XML doesn't say-->\n<!ELEMENT d EMPTY>\n]>\n<d/>";
    assert!(
        xml_read_memory(apos.as_bytes(), None, None, opts).is_ok(),
        "apostrophe in a DTD comment swallowed the document"
    );

    // An ATTLIST declares a QName. Looking it up with xmlGetProp semantics
    // (unprefixed only) meant every prefixed declared attribute looked absent,
    // so a #REQUIRED one was reported missing from a document that had it.
    let lang = "<!DOCTYPE b [<!ELEMENT b ANY><!ATTLIST b xml:lang CDATA #REQUIRED>]>\
                <b xml:lang=\"en\">t</b>";
    let doc = xml_read_memory(lang.as_bytes(), None, None, opts).unwrap();
    assert!(
        rusty_xml::xml_validate_document(&doc).is_ok(),
        "a present prefixed attribute was reported missing"
    );
}

/// An entity whose replacement text is markup must become NODES.
///
/// It was inserted as text and escaped on the way out, so `<!ENTITY e
/// "<b>x</b>">` put the literal string `&lt;b&gt;x&lt;/b&gt;` into the tree.
/// Structure lost, and DTD validation saw character data where an element was
/// declared.
///
/// The decision is made on the STORED replacement, not the expanded one, and
/// that distinction is the whole thing: a character reference in an entity
/// value is expanded when the declaration is read, so `&#60;foo/>` really does
/// hold markup -- while `&lt;` is bypassed and stays written out, so
/// `&lt;AB&gt;` is three characters and no markup at all.
#[test]
fn entity_replacement_that_is_markup_becomes_markup() {
    let opts = default_parse_options();
    let text_of =
        |d: &rusty_xml::XmlDoc| -> String { String::from_utf8(xml_save_doc(d, 0)).unwrap() };

    // Markup written directly.
    let d = xml_read_memory(
        b"<!DOCTYPE d [<!ENTITY e \"<b>x</b>\">]><d>&e;</d>",
        None,
        None,
        opts,
    )
    .unwrap();
    assert!(
        text_of(&d).contains("<d><b>x</b></d>"),
        "not spliced: {}",
        text_of(&d)
    );

    // Markup arriving by character reference -- expanded at declaration time,
    // so it IS markup.
    let d = xml_read_memory(
        b"<!DOCTYPE d [<!ELEMENT d (foo)><!ELEMENT foo EMPTY><!ENTITY e \"&#60;foo/>\">]><d>&e;</d>",
        None, None, opts,
    ).unwrap();
    assert!(
        text_of(&d).contains("<foo/>"),
        "charref markup not spliced: {}",
        text_of(&d)
    );
    assert!(
        rusty_xml::xml_validate_document(&d).is_ok(),
        "validation should see the element"
    );

    // A predefined reference is bypassed and stays a character.
    let d = xml_read_memory(
        b"<!DOCTYPE d [<!ENTITY e \"&lt;AB&gt;\">]><d>&e;</d>",
        None,
        None,
        opts,
    )
    .unwrap();
    let out = text_of(&d);
    assert!(
        out.contains("&lt;AB&gt;"),
        "predefined ref treated as markup: {out}"
    );
    assert!(
        !out.contains("<AB>"),
        "predefined ref treated as markup: {out}"
    );

    // Replacement text has to be well formed in its own right.
    for bad in [
        &b"<!DOCTYPE d [<!ENTITY e \"<foo a='&#38;'></foo>\">]><d>&e;</d>"[..],
        &b"<!DOCTYPE d [<!ENTITY e \"<foo></bar>\">]><d>&e;</d>"[..],
        &b"<!DOCTYPE d [<!ENTITY e \"<foo>\">]><d>&e;</d>"[..],
    ] {
        assert!(
            xml_read_memory(bad, None, None, opts).is_err(),
            "accepted a malformed replacement: {}",
            String::from_utf8_lossy(bad)
        );
    }
}

/// Whitespace the grammar requires and we were not asking for.
#[test]
fn required_whitespace_is_required() {
    let opts = default_parse_options();
    for src in [
        // S between attributes.
        &b"<r a=\"1\"b=\"2\"/>"[..],
        // S in the XML declaration.
        &b"<?xml version=\"1.0\"encoding=\"UTF-8\"?><r/>"[..],
        // S between the two literals of an ExternalID.
        &b"<!DOCTYPE r PUBLIC \"-//X//DTD//EN\"\"x.dtd\"><r/>"[..],
        // A version number is a restricted character set.
        &b"<?xml version=\"1.0?\"?><r/>"[..],
    ] {
        assert!(
            xml_read_memory(src, None, None, opts).is_err(),
            "accepted: {}",
            String::from_utf8_lossy(src)
        );
    }
    // The legal forms still parse.
    for src in [
        &b"<r a=\"1\" b=\"2\"/>"[..],
        &b"<?xml version=\"1.0\" encoding=\"UTF-8\"?><r/>"[..],
        &b"<!DOCTYPE r PUBLIC \"-//X//DTD//EN\" \"x.dtd\"><r/>"[..],
    ] {
        assert!(
            xml_read_memory(src, None, None, opts).is_ok(),
            "rejected: {}",
            String::from_utf8_lossy(src)
        );
    }
}

/// A colon that does not form a QName is not a prefix marker.
///
/// The colon is an ordinary XML 1.0 name character. `:`, `:x`, `x:` and
/// `a.-:x` are all legal Names, and we rejected every document that used one.
/// libxml2 reports the namespace problem and carries on with the name
/// unprefixed; anything else refuses input C accepts.
#[test]
fn a_colon_that_is_not_a_prefix_is_just_a_colon() {
    let opts = default_parse_options();
    for src in [
        &b"<!DOCTYPE d [<!ELEMENT d (#PCDATA)><!ATTLIST d : CDATA #IMPLIED>]><d :=\"v\"></d>"[..],
        &b"<:foo/>"[..],
        &b"<foo:/>"[..],
        &b"<a.-:x/>"[..],
        &b"<foo a:b:c=\"1\"/>"[..],
    ] {
        assert!(
            xml_read_memory(src, None, None, opts).is_ok(),
            "rejected a legal Name: {}",
            String::from_utf8_lossy(src)
        );
    }
    // A real prefix still resolves.
    let d = xml_read_memory(b"<r xmlns:p=\"urn:x\"><p:e/></r>", None, None, opts).unwrap();
    let out = String::from_utf8(xml_save_doc(&d, 0)).unwrap();
    assert!(out.contains("<p:e/>"), "prefix handling broke: {out}");
}

/// Attribute-value normalization for the tokenized types (XML 1.0 3.3.3).
///
/// A value whose declared type is anything but CDATA has its leading and
/// trailing space discarded and its internal runs collapsed to one space. We
/// did none of it, so `id="  x  y  "` stayed as written where C reports
/// `x y` -- a different value for the same document, on anything with a DTD
/// that declares a non-CDATA attribute.
///
/// It is normalization, not defaulting, so it happens whether or not
/// XML_PARSE_DTDATTR was asked for. libxml2 is the same.
#[test]
fn tokenized_attribute_values_are_normalized() {
    let src = b"<!DOCTYPE r [<!ELEMENT r EMPTY>\
                <!ATTLIST r id ID #IMPLIED><!ATTLIST r n NMTOKENS #IMPLIED>\
                <!ATTLIST r c CDATA #IMPLIED>]>\
                <r id=\"  x  y  \" n=\"  a\tb\nc  \" c=\"  keep  me  \"/>";
    let doc = xml_read_memory(src, None, None, default_parse_options()).unwrap();
    let out = String::from_utf8(xml_save_doc(&doc, 0)).unwrap();
    assert!(out.contains("id=\"x y\""), "ID not normalized:\n{out}");
    assert!(
        out.contains("n=\"a b c\""),
        "NMTOKENS not normalized:\n{out}"
    );
    // CDATA is left exactly as the parser produced it.
    assert!(
        out.contains("c=\"  keep  me  \""),
        "CDATA was normalized:\n{out}"
    );
}

/// A parameter entity reference in the subset changes what "Entity Declared"
/// means.
///
/// XML 1.0 4.1: when the subset used one, the declarations may be incomplete,
/// so an unresolvable entity is a VALIDITY error rather than a well-formedness
/// one. Killing the parse there refused documents libxml2 reads -- and the
/// reference is recorded so the validator still reports it.
#[test]
fn an_incomplete_subset_downgrades_undeclared_entities() {
    let opts = default_parse_options();
    // With a PE reference: parses, but does not validate.
    let src = b"<!DOCTYPE foo [<!ENTITY % pe \"<!ENTITY ent1 'text'>\">\n%pe;\n\
                <!ELEMENT foo ANY>]><foo>&ent2;</foo>";
    let doc = xml_read_memory(src, None, None, opts).expect("must not be fatal");
    assert!(
        rusty_xml::xml_validate_document(&doc).is_err(),
        "an unresolved entity is still an error, just a validity one"
    );

    // Without one, the declarations are complete and it stays fatal.
    let strict = b"<!DOCTYPE foo [<!ELEMENT foo ANY>]><foo>&nope;</foo>";
    assert!(xml_read_memory(strict, None, None, opts).is_err());
}

/// Where whitespace came from decides whether it is ignorable.
///
/// The XML 1.0 2e erratum E15 draws a line that the tree alone cannot: a
/// character reference standing in the DOCUMENT is character data, while an
/// entity whose replacement IS whitespace contributes ignorable whitespace,
/// because the reference is replaced by its content.
///
/// All four of these have the same shape and the suite splits them two and
/// two, so getting it right means tracking provenance, not inspecting text.
#[test]
fn whitespace_provenance_decides_ignorability() {
    let opts = default_parse_options();
    let verdict = |src: &str| -> bool {
        let d = xml_read_memory(src.as_bytes(), None, None, opts)
            .unwrap_or_else(|e| panic!("should parse: {src}\n{e}"));
        rusty_xml::xml_validate_document(&d).is_ok()
    };
    // An entity whose value is whitespace: ignorable, so valid.
    assert!(
        verdict(
            "<!DOCTYPE foo [<!ELEMENT foo (foo*)><!ENTITY s \" \">]>\
                     <foo><foo/>&s;<foo/></foo>"
        ),
        "literal-space entity should be valid"
    );
    // Same, where the entity value used a character reference -- resolved when
    // the declaration was read, so the replacement is a space.
    assert!(
        verdict(
            "<!DOCTYPE foo [<!ELEMENT foo (foo*)><!ENTITY s \"&#32;\">]>\
                     <foo><foo/>&s;<foo/></foo>"
        ),
        "charref-in-value should be valid"
    );
    // A character reference in the document itself: character data.
    assert!(
        !verdict(
            "<!DOCTYPE foo [<!ELEMENT foo (foo*)>]>\
                      <foo><foo/>&#32;<foo/></foo>"
        ),
        "charref in content should be invalid"
    );
    // An entity whose replacement TEXT is literally `&#32;`, so the reference
    // is read in content when the entity is used.
    assert!(
        !verdict(
            "<!DOCTYPE foo [<!ELEMENT foo (foo*)><!ENTITY s \"&#38;#32;\">]>\
                      <foo><foo/>&s;<foo/></foo>"
        ),
        "charref via replacement should be invalid"
    );

    // An entity reference is content even when it expands to nothing.
    assert!(
        !verdict("<!DOCTYPE foo [<!ELEMENT foo EMPTY><!ENTITY e \"\">]><foo>&e;</foo>"),
        "EMPTY element with an entity reference should be invalid"
    );
    assert!(
        verdict("<!DOCTYPE foo [<!ELEMENT foo EMPTY>]><foo/>"),
        "EMPTY should still be valid"
    );
}

/// List-typed attribute values separate on #x20 and nothing else.
///
/// Literal tab and newline become spaces during attribute-value normalization,
/// but a character reference contributes its character unchanged -- so
/// `abc&#9;xyz` is ONE token holding a tab, and not a valid Nmtoken at all.
/// Splitting on any whitespace turned it into two tokens that both looked fine.
#[test]
fn list_attributes_split_on_space_only() {
    let opts = default_parse_options();
    let d = xml_read_memory(
        b"<!DOCTYPE f [<!ELEMENT f ANY><!ATTLIST f bar NMTOKENS #IMPLIED>]>\
          <f bar=\"abc&#9;xyz\"/>",
        None,
        None,
        opts,
    )
    .unwrap();
    assert!(
        rusty_xml::xml_validate_document(&d).is_err(),
        "referenced tab should not separate"
    );

    // Literal whitespace does separate, and the value normalizes.
    let d = xml_read_memory(
        b"<!DOCTYPE f [<!ELEMENT f ANY><!ATTLIST f bar NMTOKENS #IMPLIED>]>\
          <f bar=\"  abc\txyz  \"/>",
        None,
        None,
        opts,
    )
    .unwrap();
    rusty_xml::xml_validate_document(&d).expect("literal whitespace should separate");
    let out = String::from_utf8(xml_save_doc(&d, 0)).unwrap();
    assert!(out.contains("bar=\"abc xyz\""), "not normalized: {out}");

    // A default value in the DTD normalizes the same way.
    let d = xml_read_memory(
        b"<!DOCTYPE f [<!ELEMENT f ANY><!ATTLIST f bar NMTOKENS \" 1  \tx \t\">]>\
          <f/>",
        None,
        None,
        opts | rusty_xml::XML_PARSE_DTDATTR,
    )
    .unwrap();
    rusty_xml::xml_validate_document(&d).expect("default should normalize too");
}

/// Namespace violations are reported, never fatal.
///
/// libxml2 parses the document and logs a namespace error, and its own
/// conformance harness (`xmlconfTestNotNSWF` in runxmlconf.c) scores the
/// namespace tests by requiring exactly that: the parse must SUCCEED and an
/// error must have been reported. We were rejecting several of these, which
/// both refused documents C reads and failed the tests it was meant to pass.
///
/// The messages land on the document because the default SAX handler discards
/// errors and a tree-parsing caller would never see them.
#[test]
fn namespace_violations_are_reported_not_fatal() {
    let opts = default_parse_options();
    let reported = |src: &str| -> bool {
        match xml_read_memory(src.as_bytes(), None, None, opts) {
            Err(e) => panic!("must not be fatal: {src}\n{e}"),
            Ok(d) => !d.namespace_errors.is_empty(),
        }
    };
    for src in [
        // Reserved prefixes and namespaces.
        "<foo xmlns:xml=\"http://example.org/\"/>",
        "<foo xmlns:a=\"http://www.w3.org/XML/1998/namespace\"/>",
        "<foo xmlns:xmlns=\"http://example.org/\"/>",
        "<foo xmlns:a=\"http://www.w3.org/2000/xmlns/\"/>",
        "<foo xmlns=\"http://www.w3.org/XML/1998/namespace\"/>",
        "<foo xmlns=\"http://www.w3.org/2000/xmlns/\"/>",
        // Prefix undeclaring is XML 1.1 only.
        "<foo xmlns:a=\"\"/>",
        // Unbound prefixes, on an element and on an attribute.
        "<foo><a:bar/></foo>",
        "<foo a:attr=\"1\"/>",
        // QNames that are not QNames.
        "<foo><bar a:b:attr=\"1\"/></foo>",
        "<foo: />",
        "<:foo />",
        "<foo xmlns:=\"http://example.org/\"/>",
        // xmlns is not an element prefix.
        "<xmlns:foo/>",
        // Colons where a QName cannot go.
        "<?a:b bogus?><foo/>",
        "<!DOCTYPE foo [<!ELEMENT foo ANY><!ENTITY a:b \"x\">]><foo/>",
        "<!DOCTYPE foo [<!ELEMENT foo ANY><!NOTATION a:b SYSTEM \"n\">]><foo/>",
        // Two prefixes bound to one URI colliding after expansion.
        "<foo xmlns:a=\"urn:x\" xmlns:b=\"urn:x\"><bar a:attr=\"1\" b:attr=\"2\"/></foo>",
    ] {
        assert!(reported(src), "no namespace error reported for: {src}");
    }

    // The SAME QName twice is a well-formedness error, not a namespace one,
    // and stays fatal. libxml2 rejects it too.
    assert!(xml_read_memory(b"<foo a=\"1\" a=\"2\"/>", None, None, opts).is_err());

    // A well-formed namespaced document reports nothing.
    let d = xml_read_memory(
        b"<r xmlns:p=\"urn:x\"><p:e p:a=\"1\"/></r>",
        None,
        None,
        opts,
    )
    .unwrap();
    assert!(
        d.namespace_errors.is_empty(),
        "false positive: {:?}",
        d.namespace_errors
    );
}
