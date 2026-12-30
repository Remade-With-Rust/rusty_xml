//! The opt-in caps on tree nodes and attributes per tag (#110), on every
//! entry that builds a tree or reads tags.

use rusty_xml::*;

const N: usize = 1_000;
const A: usize = 50;

fn caps() -> ParseSettings<'static> {
    ParseSettings::new()
        .with_max_nodes(N)
        .with_max_attributes(A)
}

fn attrs(n: usize) -> String {
    (0..n).map(|i| format!(" a{i}='1'")).collect()
}

type Entry = fn(&[u8], &ParseSettings<'_>) -> Result<usize, XmlError>;

fn push_all(b: &[u8], s: &ParseSettings<'_>, chunk: usize) -> Result<usize, XmlError> {
    let mut c = xml_create_push_parser_ctxt(&[], None, None, 0);
    xml_ctxt_set_max_nodes(&mut c, s.max_nodes);
    xml_ctxt_set_max_attributes(&mut c, s.max_attributes);
    for ch in b.chunks(chunk) {
        xml_parse_chunk(&mut c, ch, 0)?;
    }
    Ok(xml_parse_chunk(&mut c, &[], 1)?.unwrap().len())
}

/// Entries that build a tree.
fn trees() -> Vec<(&'static str, Entry)> {
    vec![
        ("read", |b, s| {
            xml_read_memory_with(b, None, None, 0, s).map(|d| d.len())
        }),
        ("sax", |b, s| {
            xml_sax_parse_memory_with(b, 0, &mut NullSax, s).map(|d| d.len())
        }),
        ("push", |b, s| push_all(b, s, 700)),
        ("push whole", |b, s| push_all(b, s, usize::MAX)),
        ("reader", |b, s| {
            XmlTextReader::xml_reader_for_memory_with(b, None, None, 0, s).map(|r| r.doc().len())
        }),
        ("xinclude", |b, s| {
            let src = b"<i xmlns:xi='http://www.w3.org/2001/XInclude'><xi:include href='t'/></i>";
            let mut d = xml_read_memory(src, None, None, 0).unwrap();
            let body = b.to_vec();
            xml_xinclude_process_with(&mut d, |_| Ok(body.clone()), s).map(|_| d.len())
        }),
    ]
}

fn limit(name: &str, r: Result<usize, XmlError>, what: &str) {
    let e = r.expect_err(name);
    assert_eq!(e.code, XML_ERR_RESOURCE_LIMIT, "{name}: {e}");
    assert!(e.message.contains(what), "{name}: {e}");
}

#[test]
fn xml_nodes() {
    // Elements, text, comments and attributes all count.
    for item in ["<a/>", "<a/>x", "<!--c-->", "<a b='1'/>"] {
        let many = format!("<r>{}</r>", item.repeat(N));
        let few = format!("<r>{}</r>", item.repeat(N / 4));
        for (name, e) in trees() {
            limit(name, e(many.as_bytes(), &caps()), "Too many nodes");
            assert!(e(few.as_bytes(), &caps()).unwrap() <= N, "{name}");
            // Off by default.
            assert!(e(many.as_bytes(), &ParseSettings::new()).unwrap() > N);
        }
    }
    // At the cap exactly: the document node, the root, and the rest.
    let doc = |n: usize| format!("<r>{}</r>", "<a/>".repeat(n));
    let s = ParseSettings::new().with_max_nodes(N);
    let read = |d: String| xml_read_memory_with(d.as_bytes(), None, None, 0, &s);
    assert_eq!(read(doc(N - 2)).unwrap().len(), N);
    assert!(read(doc(N - 1)).is_err());
}

/// Nodes that do not come from the document's own markup.
#[test]
fn xml_nodes_from_entities_defaults_and_includes() {
    let s = caps();
    let read = |d: &str, o: i32| xml_read_memory_with(d.as_bytes(), None, None, o, &s);
    let e = format!(
        "<!DOCTYPE r [<!ENTITY e '{}'>]><r>&e;</r>",
        "<a/>".repeat(2 * N)
    );
    limit(
        "entity",
        read(&e, XML_PARSE_NOENT).map(|d| d.len()),
        "Too many nodes",
    );
    let e = format!(
        "<!DOCTYPE r [<!ENTITY e '<a{}/>'>]><r>&e;</r>",
        attrs(A + 1).replace('\'', "\"")
    );
    limit(
        "entity tag",
        read(&e, XML_PARSE_NOENT).map(|d| d.len()),
        "Too many attributes",
    );
    let decls: String = (0..40).map(|i| format!(" d{i} CDATA 'v'")).collect();
    let d = format!(
        "<!DOCTYPE r [<!ATTLIST a{decls}>]><r>{}</r>",
        "<a/>".repeat(100)
    );
    limit(
        "defaults",
        read(&d, XML_PARSE_DTDATTR).map(|d| d.len()),
        "Too many nodes",
    );
    // Two includes under the cap each, over it together.
    let src = b"<i xmlns:xi='http://www.w3.org/2001/XInclude'><xi:include href='t'/><xi:include href='u'/></i>";
    let mut d = xml_read_memory(src, None, None, 0).unwrap();
    let body = format!("<r>{}</r>", "<a/>".repeat(600)).into_bytes();
    let r = xml_xinclude_process_with(&mut d, |_| Ok(body.clone()), &s);
    limit("includes", r.map(|n| n as usize), "Too many nodes");
}

#[test]
fn xml_attributes() {
    let s = caps();
    let tag = |n: usize| format!("<r><a{}/></r>", attrs(n));
    let mut entries = trees();
    entries.push(("sax, no tree", |b, s| {
        xml_sax_parse_memory_with(b, XML_PARSE_NO_TREE, &mut NullSax, s).map(|d| d.len())
    }));
    for (name, e) in entries {
        assert!(e(tag(A).as_bytes(), &s).is_ok(), "{name}: at the cap");
        limit(name, e(tag(A + 1).as_bytes(), &s), "Too many attributes");
    }
    // A node cap alone also bounds one tag, before its nodes are made.
    let s = ParseSettings::new().with_max_nodes(N);
    let r = xml_read_memory_with(tag(5 * N).as_bytes(), None, None, 0, &s);
    limit("one tag", r.map(|d| d.len()), "Too many nodes");
    // Recovery keeps the tree built before the tag.
    let o = XML_PARSE_RECOVER;
    let d = xml_read_memory_with(tag(A + 1).as_bytes(), None, None, o, &caps()).unwrap();
    assert_eq!(d.name(d.xml_doc_get_root_element().unwrap()), "r");
}

/// HTML stops, keeps what it built and says so, as at the nesting cap.
#[test]
fn html_nodes_and_attributes() {
    let read = |h: &str, s: &ParseSettings<'_>| {
        html_read_memory_with(h.as_bytes(), None, None, 0, s).unwrap()
    };
    for item in [
        "<br>",
        "x<i>",
        "<!---->",
        "<p a b=1>",
        "</p>",
        "</br >x<br>",
    ] {
        let d = read(&item.repeat(3 * N), &caps());
        assert!(d.len() <= N + 4, "{item}: {} nodes", d.len());
        let hit = d.warnings.iter().any(|w| w.contains("Too many nodes"));
        let nodes = html_read_memory(item.repeat(3 * N).as_bytes(), None, None, 0)
            .unwrap()
            .len();
        assert_eq!(hit, nodes > N && !item.contains("<i>"), "{item}");
    }
    let d = read(&format!("<p>a<b{}>x", attrs(A)), &caps());
    assert!(d.warnings.is_empty(), "at the cap: {:?}", d.warnings);
    let d = read(&format!("<p>a<b{}>x", attrs(A + 1)), &caps());
    assert_eq!(d.warnings.len(), 1);
    assert!(d.warnings[0].contains("Too many attributes"));
    // The tag is dropped, the paragraph before it is kept.
    let html = d.xml_doc_get_root_element().unwrap();
    assert_eq!(d.xml_node_get_content(html), "a");
    // End tags store none, so they do not count.
    assert!(read(&format!("<p>a</p{}>", attrs(5 * A)), &caps())
        .warnings
        .is_empty());
    // A node cap alone bounds one tag too.
    let s = ParseSettings::new().with_max_nodes(N);
    let d = read(&format!("<p{}>x", attrs(5 * N)), &s);
    assert!(d.len() <= N && d.warnings[0].contains("Too many nodes"));
}

/// Without a tree there are no nodes to count; the attribute cap applies, and
/// the handler gets the error.
#[test]
fn html_events_under_the_caps() {
    let mut rec = SaxRecorder::new();
    let page = format!("{}<p{}>x", "<br>".repeat(3 * N), attrs(A + 1));
    let o = XML_PARSE_NO_TREE;
    let d = html_sax_parse_memory_with(page.as_bytes(), None, o, &mut rec, &caps()).unwrap();
    assert!(d.warnings[0].contains("Too many attributes"));
    let brs = rec
        .events
        .iter()
        .filter(|e| matches!(e, SaxEvent::StartElementNs { local, .. } if local == "br"));
    assert_eq!(brs.count(), 3 * N);
    let errors = rec
        .events
        .iter()
        .filter(|e| matches!(e, SaxEvent::Error(_)));
    assert_eq!(errors.count(), 1);
    assert_eq!(rec.events.last(), Some(&SaxEvent::EndDocument));
}
