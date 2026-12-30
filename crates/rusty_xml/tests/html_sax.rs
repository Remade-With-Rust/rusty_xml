//! The HTML event interface (#111): the events of a page are its tree, in
//! order, with or without the tree being built.
//!
//! Against the pinned `xmllint --html --sax` (2.15.3) the event sequence is
//! the same on 330 of 341 pages (these fixtures and libxml2's own HTML
//! inputs), where an event is one the tree keeps: libxml2 also announces
//! blanks after `</html>` and doctypes past the prolog, which its tree drops,
//! and its printing handler has no nesting cap. The other 11 are a doctype
//! without a name (`(null)` there, empty here), those late doctypes, and
//! undeclared UTF-8 text, which stays UTF-8 here (`html_encoding.rs`).

use rusty_xml::*;
use std::path::PathBuf;

/// The events written out, adjacent text merged as the tree merges it.
#[derive(Default)]
struct Log {
    out: String,
    /// The run of text being merged: raw text or not.
    run: Option<bool>,
    subset: Option<(String, Option<String>, Option<String>)>,
    errors: Vec<String>,
    open: Vec<String>,
}

impl Log {
    fn text(&mut self, data: &str, raw: bool) {
        if self.run != Some(raw) {
            self.out.push_str(if raw { "\n#raw " } else { "\n#text " });
            self.run = Some(raw);
        }
        self.out.push_str(&format!("{data:?}").replace('"', ""));
    }
    fn line(&mut self, s: &str) {
        self.run = None;
        self.out.push('\n');
        self.out.push_str(s);
    }
}

impl SaxHandler for Log {
    fn start_element_ns(
        &mut self,
        name: &str,
        prefix: Option<&str>,
        uri: Option<&str>,
        ns: &[(Option<String>, String)],
        attrs: &[SaxAttr],
        _: i32,
    ) {
        assert!(prefix.is_none() && uri.is_none() && ns.is_empty());
        self.line(&format!("<{name}"));
        for a in attrs {
            self.out.push_str(&format!(" {}={:?}", a.local, a.value));
        }
        self.open.push(name.to_string());
    }
    fn end_element_ns(&mut self, name: &str, _: Option<&str>, _: Option<&str>) {
        assert_eq!(self.open.pop().as_deref(), Some(name), "balanced");
        self.line(&format!("</{name}"));
    }
    fn characters(&mut self, data: &str) {
        self.text(data, false);
    }
    fn cdata_block(&mut self, data: &str) {
        self.text(data, true);
    }
    fn comment(&mut self, data: &str) {
        self.line(&format!("<!--{data:?}"));
    }
    fn internal_subset(&mut self, name: &str, p: Option<&str>, s: Option<&str>) {
        self.subset = Some((name.into(), p.map(Into::into), s.map(Into::into)));
    }
    fn error(&mut self, msg: &str) {
        self.errors.push(msg.to_string());
    }
}

/// A tree written out as [`Log`] writes events.
fn log_of(d: &XmlDoc) -> String {
    let log = std::cell::RefCell::new(Log::default());
    d.walk(
        NodeId::DOCUMENT,
        |n| {
            let mut l = log.borrow_mut();
            match d.kind(n) {
                NodeKind::Element => {
                    l.line(&format!("<{}", d.name(n)));
                    for a in d.attrs(n) {
                        l.out
                            .push_str(&format!(" {}={:?}", d.name(a), d.content(a)));
                    }
                }
                NodeKind::Text => l.text(d.content(n), false),
                NodeKind::CData => l.text(d.content(n), true),
                NodeKind::Comment => l.line(&format!("<!--{:?}", d.content(n))),
                k => panic!("{k:?} in an HTML tree"),
            }
            Walk::Descend
        },
        |n| {
            if d.kind(n) == NodeKind::Element {
                log.borrow_mut().line(&format!("</{}", d.name(n)));
            }
        },
    );
    log.into_inner().out
}

fn check(name: &str, page: &[u8], options: i32) {
    let tree = html_read_memory(page, None, None, options).unwrap();
    let want = log_of(&tree);
    // Events beside the tree: the same tree.
    let mut both = Log::default();
    let d = html_sax_parse_memory(page, None, options, &mut both).unwrap();
    assert_eq!(both.out, want, "{name}: events and tree");
    assert_eq!(d.len(), tree.len(), "{name}: the tree");
    assert_eq!(
        xml_save_doc(&d, 0),
        xml_save_doc(&tree, 0),
        "{name}: the tree"
    );
    // Events alone.
    let mut alone = Log::default();
    let d = html_sax_parse_memory(page, None, options | XML_PARSE_NO_TREE, &mut alone).unwrap();
    assert_eq!(alone.out, want, "{name}: events alone");
    assert!(alone.open.is_empty(), "{name}: every element closed");
    assert_eq!(d.len(), 1, "{name}: no nodes");
    assert_eq!(d.warnings, tree.warnings, "{name}");
    assert_eq!(alone.errors.len(), tree.warnings.len(), "{name}");
    assert_eq!(format!("{:?}", d.dtd), format!("{:?}", tree.dtd), "{name}");
    let dtd = tree
        .dtd
        .map(|t| (t.name.unwrap_or_default(), t.public_id, t.system_id));
    assert_eq!(alone.subset, dtd, "{name}: doctype");
}

#[test]
fn the_events_of_every_fixture_are_its_tree() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/html_fixtures");
    let mut n = 0;
    for sub in ["cases", "libxml2"] {
        for f in std::fs::read_dir(dir.join(sub)).unwrap() {
            let f = f.unwrap().path();
            if f.is_file() {
                let page = std::fs::read(&f).unwrap();
                check(&f.display().to_string(), &page, 0);
                check(&f.display().to_string(), &page, HTML_PARSE_NOIMPLIED);
                n += 1;
            }
        }
    }
    assert!(n > 200, "{n} fixtures");
}

#[test]
fn deep_wide_and_raw_pages() {
    let deep = "<div>".repeat(400) + &"</div>".repeat(100) + "<body><b>x";
    let wide: String = (0..100)
        .map(|i| format!(" a{i}={i} a7=again b{i}"))
        .collect();
    for page in [
        deep.as_str(),
        &format!("<p{wide}>x</p>"),
        "<script>a<b</script><style>c</style><textarea>&lt;x</textarea><title>t",
        "<input checked value><td selected=''>",
        "text<table><tr><td>1<td>2<tr><td>3</table></p></b>",
        "<qé x=é>é</qé>",
        "<!doctype html public 'p' 's'><!--c--><!doctype b><p>",
        "<plaintext>a<b>c",
        "",
    ] {
        check(&page[..page.len().min(20)], page.as_bytes(), 0);
        let mut log = Log::default();
        let all = ParseSettings::new().with_max_depth(-1);
        let o = XML_PARSE_NO_TREE;
        html_sax_parse_memory_with(page.as_bytes(), None, o, &mut log, &all).unwrap();
        let tree = html_read_memory_with(page.as_bytes(), None, None, 0, &all).unwrap();
        assert_eq!(log.out, log_of(&tree), "no depth cap");
    }
}

/// `value_input_off` tells an attribute written without a value from an empty
/// one, and points at the value.
#[test]
fn a_valueless_attribute_can_be_told_apart() {
    struct Attrs(Vec<(String, String, Option<usize>)>);
    impl SaxHandler for Attrs {
        fn start_element_ns(
            &mut self,
            _: &str,
            _: Option<&str>,
            _: Option<&str>,
            _: &[(Option<String>, String)],
            attrs: &[SaxAttr],
            _: i32,
        ) {
            for a in attrs {
                self.0
                    .push((a.local.clone(), a.value.clone(), a.value_input_off));
            }
        }
    }
    let page = "<input value checked id='' class=\"a&amp;b\" n=1 n=2>";
    let mut h = Attrs(Vec::new());
    html_sax_parse_memory(page.as_bytes(), None, XML_PARSE_NO_TREE, &mut h).unwrap();
    let at = |s: &str| Some(page.find(s).unwrap());
    let want = [
        ("value", "", None),
        ("checked", "checked", None),
        ("id", "", Some(page.find("''").unwrap() + 1)),
        ("class", "a&b", at("a&amp;b")),
        ("n", "1", at("1")),
    ];
    let got: Vec<_> =
        h.0.iter()
            .map(|(n, v, o)| (n.as_str(), v.as_str(), *o))
            .collect();
    assert_eq!(got, want);
}

/// Stopping after any event: nothing but `end_document` follows, and the
/// parse fails with 111.
#[test]
fn a_handler_can_stop_the_parse_anywhere() {
    struct Stop {
        rec: SaxRecorder,
        after: usize,
    }
    impl SaxHandler for Stop {
        fn start_document(&mut self) {
            self.rec.start_document();
        }
        fn end_document(&mut self) {
            self.rec.end_document();
        }
        fn start_element_ns(
            &mut self,
            n: &str,
            p: Option<&str>,
            u: Option<&str>,
            ns: &[(Option<String>, String)],
            a: &[SaxAttr],
            d: i32,
        ) {
            self.rec.start_element_ns(n, p, u, ns, a, d);
        }
        fn end_element_ns(&mut self, n: &str, p: Option<&str>, u: Option<&str>) {
            self.rec.end_element_ns(n, p, u);
        }
        fn characters(&mut self, d: &str) {
            self.rec.characters(d);
        }
        fn stop_requested(&self) -> bool {
            self.rec.events.len() >= self.after
        }
    }
    let page = b"<title>t</title><p>a<b>c</b><p>d";
    let mut all = Stop {
        rec: SaxRecorder::new(),
        after: usize::MAX,
    };
    html_sax_parse_memory(page, None, XML_PARSE_NO_TREE, &mut all).unwrap();
    let events = all.rec.events;
    for after in 1..events.len() {
        let mut h = Stop {
            rec: SaxRecorder::new(),
            after,
        };
        let e = html_sax_parse_memory(page, None, XML_PARSE_NO_TREE, &mut h).unwrap_err();
        assert_eq!(e.code, XML_ERR_USER_STOP);
        assert_eq!(h.rec.events[..after], events[..after]);
        assert_eq!(
            h.rec.events[after..],
            [SaxEvent::EndDocument],
            "after {after}"
        );
    }
}

/// XML reports its doctype through the same callback.
#[test]
fn xml_reports_its_doctype_too() {
    let doc = b"<!DOCTYPE r PUBLIC 'pub' 'sys' [<!ENTITY e 'x'>]><r/>";
    let mut log = Log::default();
    xml_sax_parse_memory(doc, XML_PARSE_NO_TREE, &mut log).unwrap();
    let want = ("r".into(), Some("pub".into()), Some("sys".into()));
    assert_eq!(log.subset, Some(want));
}
