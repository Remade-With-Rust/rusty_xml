//! rusty_xml-xpath's own API (#101): evaluation and casts, document order,
//! namespaces, the operation limit and typed errors.

use rusty_xml_parser::xml_read_memory;
use rusty_xml_tree::{ParseSettings, XmlDoc};
use rusty_xml_xpath::{
    xml_xpath_cast_to_number, xml_xpath_cast_to_string, xml_xpath_eval, xml_xpath_eval_with,
    xml_xpath_order_doc_elems, XPathError, XPathObject, XmlXPathContext,
};

fn doc(s: &str) -> XmlDoc {
    xml_read_memory(s.as_bytes(), None, None, 0).unwrap()
}

#[test]
fn numbers_strings_and_booleans() {
    let d = doc("<r><a>1</a><a>2</a><a>3</a></r>");
    let ctx = XmlXPathContext::xml_xpath_new_context(&d);
    let n = |e: &str| xml_xpath_cast_to_number(&xml_xpath_eval(e, &ctx).unwrap(), &ctx);
    let s = |e: &str| xml_xpath_cast_to_string(&xml_xpath_eval(e, &ctx).unwrap(), &ctx);
    assert_eq!(n("count(//a)"), 3.0);
    assert_eq!(n("sum(//a)"), 6.0);
    assert_eq!(n("1 + 2 * 3"), 7.0);
    assert_eq!(s("string(//a[2])"), "2");
    assert_eq!(s("concat('x', 'y')"), "xy");
    assert!(matches!(
        xml_xpath_eval("//a = 2", &ctx),
        Ok(XPathObject::Boolean(true))
    ));
}

/// Node-sets come back in document order, whatever order the steps found.
#[test]
fn node_sets_are_in_document_order() {
    let d = doc("<r><a/><b/><c/></r>");
    let ctx = XmlXPathContext::xml_xpath_new_context(&d);
    let XPathObject::NodeSet(v) = xml_xpath_eval("//c | //a | //b", &ctx).unwrap() else {
        panic!("a node-set");
    };
    let names: Vec<&str> = v.iter().map(|&n| d.name(n)).collect();
    assert_eq!(names, ["a", "b", "c"]);
    let order: Vec<&str> = xml_xpath_order_doc_elems(&d)
        .iter()
        .map(|&n| d.name(n))
        .collect();
    // Every node in preorder, the document node first.
    assert_eq!(order, ["#document", "r", "a", "b", "c"]);
}

/// A registered prefix matches by namespace URI. An unregistered one matches
/// the literal prefix in the document (see `register_ns`), where libxml2
/// fails with "Undefined namespace prefix".
#[test]
fn prefixes_are_registered_on_the_context() {
    let d = doc("<r xmlns='urn:x' xmlns:p='urn:p'><e>1</e><p:f/></r>");
    let mut ctx = XmlXPathContext::xml_xpath_new_context(&d);
    let count = |ctx: &XmlXPathContext<'_>, e: &str| {
        xml_xpath_cast_to_number(&xml_xpath_eval(e, ctx).unwrap(), ctx)
    };
    assert_eq!(
        count(&ctx, "count(//x:e)"),
        0.0,
        "x is no literal prefix in the document"
    );
    assert_eq!(
        count(&ctx, "count(//p:f)"),
        1.0,
        "unregistered: the literal prefix"
    );
    ctx.register_ns("x", "urn:x");
    assert_eq!(
        count(&ctx, "count(//x:e)"),
        1.0,
        "registered: by namespace URI"
    );
}

#[test]
fn the_operation_limit_and_typed_errors() {
    let d = doc(&format!("<r>{}</r>", "<a/>".repeat(1000)));
    let mut ctx = XmlXPathContext::xml_xpath_new_context(&d);
    ctx.set_op_limit(100);
    let s = ParseSettings::new();
    assert_eq!(
        xml_xpath_eval_with("count(//a)", &ctx, &s).unwrap_err(),
        XPathError::OpLimitExceeded
    );
    assert!(matches!(
        xml_xpath_eval_with("1 +", &ctx, &s),
        Err(XPathError::Eval(_))
    ));
    let fired = || true;
    let stop = ParseSettings::new().with_interrupt(&fired);
    assert_eq!(
        xml_xpath_eval_with("1", &ctx, &stop).unwrap_err(),
        XPathError::Interrupted
    );
}

/// Strict prefixes: an unregistered prefix fails as in libxml2, a registered
/// one and `xml` still work, and the default stays lenient.
#[test]
fn strict_prefixes_fail_an_unregistered_prefix() {
    let d = doc("<r xmlns:p='urn:p'><p:f/></r>");
    let mut ctx = XmlXPathContext::xml_xpath_new_context(&d);
    assert!(
        xml_xpath_eval("count(//p:f)", &ctx).is_ok(),
        "lenient by default"
    );
    ctx.set_strict_prefixes(true);
    let s = ParseSettings::new();
    assert_eq!(
        xml_xpath_eval_with("count(//p:f)", &ctx, &s).unwrap_err(),
        XPathError::Eval("Undefined namespace prefix: p".into())
    );
    assert!(
        xml_xpath_eval("count(//@xml:lang)", &ctx).is_ok(),
        "xml is always bound"
    );
    ctx.register_ns("p", "urn:p");
    let n = xml_xpath_cast_to_number(&xml_xpath_eval("count(//p:f)", &ctx).unwrap(), &ctx);
    assert_eq!(n, 1.0);
}
