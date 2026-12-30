//! Inputs whose cost grew with the square or the cube of their size (#112).
//! Each one is large enough that the old code took from ten seconds to minutes
//! in a debug build; the bound is generous for a slow machine. The outcome is
//! checked too, since each fix replaced a search.

use rusty_xml::*;
use std::time::{Duration, Instant};

const BOUND: Duration = Duration::from_secs(8);

fn join(n: usize, f: impl Fn(usize) -> String) -> String {
    (0..n).map(f).collect()
}

fn timed<T>(what: &str, f: impl FnOnce() -> T) -> T {
    let t = Instant::now();
    let r = f();
    assert!(t.elapsed() < BOUND, "{what}: {:?}", t.elapsed());
    r
}

fn xml(s: &str, options: i32) -> XmlDoc {
    xml_read_memory(s.as_bytes(), None, None, options).unwrap()
}

fn root(d: &XmlDoc) -> NodeId {
    d.xml_doc_get_root_element().unwrap()
}

#[test]
fn an_html_attribute_repeated_after_many_others() {
    let n = 60_000;
    let s = format!(
        "<p{}{}>",
        join(n, |i| format!(" a{i}={i}")),
        format!(" a{}=x", n - 1).repeat(n)
    );
    let d = timed("html repeats", || {
        html_read_memory(s.as_bytes(), None, None, HTML_PARSE_NOIMPLIED).unwrap()
    });
    let p = root(&d);
    assert_eq!(d.attrs(p).count(), n);
    // The first occurrence wins.
    let last = d.last_attr(p).unwrap();
    assert_eq!(d.content(last), (n - 1).to_string());
}

#[test]
fn two_prefixes_for_one_uri_on_many_attributes() {
    let n = 25_000;
    let s = format!(
        "<r xmlns:p='urn:u' xmlns:q='urn:u'{}{}/>",
        join(n, |i| format!(" p:a{i}='1'")),
        join(n, |i| format!(" q:a{i}='1'"))
    );
    let d = timed("expanded names", || xml(&s, 0));
    assert_eq!(d.attrs(root(&d)).count(), 2 * n);
    assert_eq!(d.namespace_errors.len(), n, "one per collision");
    // The same QName twice is still fatal, past the scan limit too.
    let s = format!("<r{} a7='2'/>", join(100, |i| format!(" a{i}='1'")));
    let e = xml_read_memory(s.as_bytes(), None, None, 0).unwrap_err();
    assert_eq!(e.code, XML_ERR_ATTRIBUTE_REDEFINED);
}

#[test]
fn a_content_model_of_many_names() {
    let n = 60_000;
    for sep in ["|", ","] {
        let s = format!(
            "<!DOCTYPE r [<!ELEMENT r (a{})>]><r/>",
            join(n, |i| format!("{sep}n\u{e9}{i}"))
        );
        timed("content model", || xml(&s, 0));
    }
    // A name cut short is still refused.
    let bad = "<!DOCTYPE r [<!ELEMENT r (a|\u{d7})>]><r/>";
    assert!(xml_read_memory(bad.as_bytes(), None, None, 0).is_err());
}

#[test]
fn many_tokenized_attributes() {
    let n = 25_000;
    let s = format!(
        "<!DOCTYPE r [<!ATTLIST r{} p:t NMTOKEN #IMPLIED c CDATA #IMPLIED>]><r xmlns:p='urn:p'{} p:t=' v  w ' c=' v'/>",
        join(n, |i| format!(" a{i} NMTOKENS #IMPLIED")),
        join(n, |i| format!(" a{i}=' v'"))
    );
    let d = timed("tokenized", || xml(&s, 0));
    let v: Vec<&str> = d.attrs(root(&d)).map(|a| d.content(a)).collect();
    assert!(v[..n].iter().all(|v| *v == "v"));
    // A prefixed attribute is looked up by its QName; CDATA is left alone.
    assert_eq!(&v[n..], ["v w", " v"]);
}

#[test]
fn many_attribute_defaults() {
    let n = 25_000;
    let s = format!(
        "<!DOCTYPE r [<!ATTLIST r{}>]><r xmlns:p='urn:p' a5='own' p:a6='prefixed'/>",
        join(n, |i| format!(" a{i} CDATA 'd'"))
    );
    let d = timed("defaults", || xml(&s, XML_PARSE_DTDATTR));
    let r = root(&d);
    // `a5` keeps its value; `p:a6` is another attribute than `a6`.
    assert_eq!(d.attrs(r).count(), n + 1);
    assert_eq!(d.xml_get_prop(r, "a5").as_deref(), Some("own"));
    assert_eq!(d.xml_get_prop(r, "a6").as_deref(), Some("d"));
}

#[test]
fn c14n_of_many_namespaces() {
    let n = 4_000;
    let ns = join(n, |i| format!(" xmlns:p{i}='urn:u{i}'"));
    // Children that use one, and children that each declare their own.
    let s = format!(
        "<r{ns}>{}{}</r>",
        "<p0:a p0:b='1'/>".repeat(n),
        join(n, |i| format!("<c xmlns:q{i}='urn:q{i}' q{i}:x='1'/>"))
    );
    let d = xml(&s, 0);
    for exclusive in [false, true] {
        let out = timed("c14n", || {
            xml_c14n_doc_dump_memory(&d, exclusive, false).unwrap()
        });
        let out = String::from_utf8(out).unwrap();
        let on_child = out.matches("<p0:a xmlns:p0=\"urn:u0\" p0:b=\"1\">").count();
        assert_eq!(on_child, if exclusive { n } else { 0 });
        assert_eq!(out.matches(" xmlns:q").count(), n);
    }
}

/// A binding written by an element ends with it, redeclared or undone.
#[test]
fn c14n_scopes_end_with_their_element() {
    let s = "<r xmlns='urn:a' xmlns:p='urn:p'><x xmlns=''><y xmlns='urn:a'/><z/></x><p:w xmlns:p='urn:q'><p:v/></p:w><p:u/></r>";
    let d = xml(s, 0);
    let c = |ex| String::from_utf8(xml_c14n_doc_dump_memory(&d, ex, false).unwrap()).unwrap();
    assert_eq!(
        c(false),
        "<r xmlns=\"urn:a\" xmlns:p=\"urn:p\"><x xmlns=\"\"><y xmlns=\"urn:a\"></y><z></z></x><p:w xmlns:p=\"urn:q\"><p:v></p:v></p:w><p:u></p:u></r>"
    );
    assert_eq!(
        c(true),
        "<r xmlns=\"urn:a\"><x xmlns=\"\"><y xmlns=\"urn:a\"></y><z></z></x><p:w xmlns:p=\"urn:q\"><p:v></p:v></p:w><p:u xmlns:p=\"urn:p\"></p:u></r>"
    );
}
