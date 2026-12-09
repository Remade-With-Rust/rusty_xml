//! XPath against the oracle, and its limits.
//!
//! Split from `gates.rs` by area (#102); the tests are unchanged.

mod common;

use common::{oracle_bin, tempfile_dir, workspace_root, xpath_result_blocks};

use rusty_xml::{default_parse_options, xml_read_memory};
use std::process::Command;

#[test]
fn m4_xpath_arithmetic() {
    let doc = xml_read_memory(b"<a/>", None, None, default_parse_options()).unwrap();
    let ctx = rusty_xml::XmlXPathContext::xml_xpath_new_context(&doc);
    let obj = rusty_xml::xml_xpath_eval("1+2*3+4", &ctx).unwrap();
    let dump = rusty_xml::xml_xpath_debug_dump(&obj, &ctx);
    assert!(dump.contains("Object is a number : 11"), "{dump}");
}

#[test]
fn m4_xpath_nodeset() {
    let xml = br#"<?xml version="1.0"?><EXAMPLE prop1="gnome is great" prop2="&amp; linux too">
  <head>
   <title>Welcome to Gnome</title>
  </head>
  <chapter>
   <title>The Linux adventure</title>
   <p>bla bla bla ...</p>
   <image href="linus.gif"/>
   <p>...</p>
  </chapter>
</EXAMPLE>"#;
    let doc = xml_read_memory(xml, None, None, default_parse_options()).unwrap();
    let ctx = rusty_xml::XmlXPathContext::xml_xpath_new_context(&doc);
    let obj = rusty_xml::xml_xpath_eval("/child::EXAMPLE/child::*", &ctx).unwrap();
    match obj {
        rusty_xml::XPathObject::NodeSet(v) => {
            assert_eq!(v.len(), 2);
            assert_eq!(doc.name(v[0]), "head");
            assert_eq!(doc.name(v[1]), "chapter");
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn m4_xpath_oracle_expr_base() {
    let Some(oracle) = oracle_bin() else { return };
    let doc = xml_read_memory(b"<a/>", None, None, default_parse_options()).unwrap();
    let ctx = rusty_xml::XmlXPathContext::xml_xpath_new_context(&doc);
    let exprs = [
        "1",
        "1+2",
        "2*3",
        "1+2*3+4",
        "(1+2)*(3+4)",
        "true()",
        "false()",
        "string(5)",
    ];
    for expr in exprs {
        let obj =
            rusty_xml::xml_xpath_eval(expr, &ctx).unwrap_or(rusty_xml::XPathObject::Undefined);
        let ours = rusty_xml::xml_xpath_print_lint(&obj).unwrap_or_default();
        let dir = tempfile_dir();
        let f = dir.join("xpath-doc.xml");
        std::fs::write(&f, b"<a/>").unwrap();
        let out = Command::new(&oracle)
            .args(["--xpath", expr, f.to_str().unwrap()])
            .output()
            .unwrap();
        let c = String::from_utf8_lossy(&out.stdout);
        assert_eq!(ours, c.as_ref(), "xpath dump mismatch for {expr}");
    }
}

#[test]
fn m4_xpath_expr_result_files() {
    let root = workspace_root();
    let doc = xml_read_memory(b"<a/>", None, None, default_parse_options()).unwrap();
    let ctx = rusty_xml::XmlXPathContext::xml_xpath_new_context(&doc);
    for name in [
        "base",
        "functions",
        "floats",
        "strings",
        "equality",
        "compare",
    ] {
        let expected =
            std::fs::read_to_string(root.join(format!("oracle/src/result/XPath/expr/{name}")))
                .unwrap_or_else(|_| String::new());
        if expected.is_empty() {
            continue;
        }
        for (expr, want) in xpath_result_blocks(&expected) {
            let obj =
                rusty_xml::xml_xpath_eval(&expr, &ctx).unwrap_or(rusty_xml::XPathObject::Undefined);
            let dump = rusty_xml::xml_xpath_debug_dump(&obj, &ctx);
            assert_eq!(
                dump.trim_end(),
                want.trim_end(),
                "XPath expr {name}: {expr}"
            );
        }
    }
}

#[test]
fn m4_xpath_simplebase_nodes() {
    let root = workspace_root();
    let p = root.join("oracle/src/test/XPath/docs/simple");
    if !p.exists() {
        return;
    }
    let xml = std::fs::read(&p).unwrap();
    let doc = xml_read_memory(&xml, None, None, default_parse_options()).unwrap();
    let ctx = rusty_xml::XmlXPathContext::xml_xpath_new_context(&doc);
    let obj = rusty_xml::xml_xpath_eval("/child::EXAMPLE/child::*", &ctx).unwrap();
    match obj {
        rusty_xml::XPathObject::NodeSet(v) => assert_eq!(v.len(), 2),
        other => panic!("{other:?}"),
    }
}

/// A deeply nested XPath expression overflowed the stack, which ABORTS THE
/// PROCESS -- `catch_unwind` cannot recover from it, so a single bad expression
/// took down everything sharing the address space. Five shapes did it, and two
/// mechanisms: recursion while parsing, and the recursive `Drop` of the deep
/// `Box` chain the union and negation loops build.
#[test]
fn deeply_nested_xpath_is_rejected_not_fatal() {
    let doc = xml_read_memory(b"<r><a/></r>", None, None, default_parse_options()).unwrap();
    let ctx = rusty_xml::XmlXPathContext::xml_xpath_new_context(&doc);
    let n = 5000;
    let shapes = [
        ("predicates", "//*[".repeat(n)),
        ("unions", "//*|".repeat(n) + "//*"),
        ("parens", "(".repeat(n) + "1" + &")".repeat(n)),
        ("negation", "-".repeat(n) + "1"),
        ("not()", "not(".repeat(n) + "1" + &")".repeat(n)),
    ];
    for (name, expr) in shapes {
        // Must return, either Ok or Err. Reaching this line at all is the test.
        let _ = rusty_xml::xml_xpath_eval(&expr, &ctx);
        let _ = rusty_xml::xml_xpath_compile(&expr);
        assert!(!name.is_empty());
    }
}

/// The depth bound must not reject expressions people actually write.
#[test]
fn ordinary_xpath_still_compiles() {
    let doc = xml_read_memory(
        br#"<r><item id="1"><t>x</t></item><item id="2"/></r>"#,
        None,
        None,
        default_parse_options(),
    )
    .unwrap();
    let ctx = rusty_xml::XmlXPathContext::xml_xpath_new_context(&doc);
    for e in [
        "count(//item)",
        "//item[@id='1']",
        "//*[local-name()='item'][position()<3]",
        "string(//t)",
        "//a/b/c/d/e/f/g/h",
        "//x[.//y[.//z[@k]]]",
        "//*[@a or @b and not(@c)]",
        "normalize-space(//t[1])",
    ] {
        assert!(
            rusty_xml::xml_xpath_eval(e, &ctx).is_ok(),
            "ordinary expression must still evaluate: {e}"
        );
    }
    match rusty_xml::xml_xpath_eval("count(//item)", &ctx) {
        Ok(rusty_xml::XPathObject::Number(n)) => assert_eq!(n, 2.0),
        other => panic!("expected 2 items, got {other:?}"),
    }
}
