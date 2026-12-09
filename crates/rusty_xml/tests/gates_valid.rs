//! Validation (DTD, RelaxNG, XSD, Schematron), C14N and XInclude.
//!
//! Split from `gates.rs` by area (#102); the tests are unchanged.

mod common;

use common::{oracle_bin, workspace_root};

use rusty_xml::{default_parse_options, xml_read_memory};
use std::process::Command;

#[test]
fn m5_dtd_internal() {
    let xml = b"<!DOCTYPE a [ <!ELEMENT a (#PCDATA)> ]><a>x</a>";
    let doc = xml_read_memory(xml, None, None, default_parse_options()).unwrap();
    rusty_xml::xml_validate_document(&doc).expect("valid");
}

#[test]
fn m5_c14n_simple() {
    let doc = xml_read_memory(b"<a>x</a>", None, None, default_parse_options()).unwrap();
    let bytes = rusty_xml::xml_c14n_1_0(&doc).unwrap();
    assert_eq!(bytes, b"<a>x</a>");
}

#[test]
fn m5_c14n_oracle_example1() {
    let Some(oracle) = oracle_bin() else { return };
    let p = workspace_root().join("oracle/src/test/c14n/without-comments/example-3.xml");
    if !p.exists() {
        return;
    }
    let xml = std::fs::read(&p).unwrap();
    let doc = xml_read_memory(
        &xml,
        None,
        None,
        default_parse_options() | rusty_xml::XML_PARSE_DTDATTR,
    );
    let Ok(doc) = doc else { return };
    let ours = rusty_xml::xml_c14n_1_0(&doc).unwrap();
    let out = Command::new(oracle)
        .args(["--c14n", p.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(ours, out.stdout, "c14n mismatch");
}

#[test]
fn m5_xinclude() {
    let mut doc = xml_read_memory(
        br#"<r xmlns:xi="http://www.w3.org/2001/XInclude"><xi:include href="frag.xml"/></r>"#,
        None,
        None,
        default_parse_options() | rusty_xml::XML_PARSE_DTDATTR,
    )
    .unwrap();
    rusty_xml::xml_xinclude_process(&mut doc, |uri| {
        assert_eq!(uri, "frag.xml");
        Ok(b"<frag>ok</frag>".to_vec())
    })
    .unwrap();
    let root = doc.xml_doc_get_root_element().unwrap();
    let child = doc.first_child(root).unwrap();
    assert_eq!(doc.name(child), "frag");
}

#[test]
fn m6_relaxng_tutor() {
    let rng = br#"<element name="addressBook" xmlns="http://relaxng.org/ns/structure/1.0">
  <zeroOrMore>
    <element name="card">
      <attribute name="name"><text/></attribute>
      <attribute name="email"><text/></attribute>
    </element>
  </zeroOrMore>
</element>"#;
    let xml = br#"<addressBook><card name="John Smith" email="js@example.com"/></addressBook>"#;
    let doc = xml_read_memory(xml, None, None, default_parse_options()).unwrap();
    rusty_xml::xml_relaxng_validate_doc(rng, &doc).expect("rng valid");
}

#[test]
fn m6_xsd_sequence() {
    let xsd = br#"<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema">
  <xs:element name="doc">
    <xs:complexType>
      <xs:sequence>
        <xs:element name="a" minOccurs="1" maxOccurs="1"/>
      </xs:sequence>
    </xs:complexType>
  </xs:element>
  <xs:element name="a"/>
</xs:schema>"#;
    let doc = xml_read_memory(b"<doc><a/></doc>", None, None, default_parse_options()).unwrap();
    rusty_xml::xml_schema_validate_doc(xsd, &doc).expect("xsd valid");
}

#[test]
fn m6_schematron() {
    let sch = br#"<schema xmlns="http://purl.oclc.org/dsdl/schematron">
  <pattern>
    <rule context="*">
      <assert test="true()">ok</assert>
    </rule>
  </pattern>
</schema>"#;
    let doc = xml_read_memory(b"<a/>", None, None, default_parse_options()).unwrap();
    rusty_xml::xml_schematron_validate_doc(sch, &doc).expect("sch valid");
}

#[test]
fn m5_c14n_examples() {
    let Some(oracle) = oracle_bin() else { return };
    let dir = workspace_root().join("oracle/src/test/c14n/without-comments");
    for name in ["example-1.xml", "example-2.xml", "example-3.xml"] {
        let p = dir.join(name);
        if !p.exists() {
            continue;
        }
        let xml = std::fs::read(&p).unwrap();
        let Ok(doc) = xml_read_memory(
            &xml,
            None,
            None,
            default_parse_options() | rusty_xml::XML_PARSE_DTDATTR,
        ) else {
            continue;
        };
        let ours = rusty_xml::xml_c14n_doc_dump_memory(&doc, false, true).unwrap();
        let out = Command::new(&oracle)
            .args(["--c14n", p.to_str().unwrap()])
            .output()
            .unwrap();
        assert_eq!(ours, out.stdout, "c14n {name}");
    }
}

#[test]
fn m5_exc_c14n_oracle() {
    let Some(oracle) = oracle_bin() else { return };
    let p = workspace_root().join("oracle/src/test/c14n/exc-without-comments/test-0.xml");
    if !p.exists() {
        return;
    }
    let xml = std::fs::read(&p).unwrap();
    let Ok(doc) = xml_read_memory(
        &xml,
        None,
        None,
        default_parse_options() | rusty_xml::XML_PARSE_DTDATTR,
    ) else {
        return;
    };
    let ours = rusty_xml::xml_c14n_doc_dump_memory(&doc, true, true).unwrap();
    let out = Command::new(oracle)
        .args(["--exc-c14n", p.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(ours, out.stdout);
}

#[test]
fn m6_relaxng_oracle_tutor3_1() {
    let root = workspace_root();
    let rng_path = root.join("oracle/src/test/relaxng/tutor3_1.rng");
    let xml_path = root.join("oracle/src/test/relaxng/tutor3_1_1.xml");
    if !rng_path.exists() || !xml_path.exists() {
        return;
    }
    let rng = std::fs::read(&rng_path).unwrap();
    let xml = std::fs::read(&xml_path).unwrap();
    let doc = xml_read_memory(&xml, None, None, default_parse_options()).unwrap();
    rusty_xml::xml_relaxng_validate_doc(&rng, &doc).expect("tutor3_1_1");
}

/// RelaxNG had two ways to kill the caller. `<start/>` with no pattern inside
/// unwrapped an Err and panicked. A definition referencing itself recursed
/// until the stack ran out, which ABORTS THE PROCESS and cannot be caught.
/// Both must now be reported as errors -- and a grammar that recurses THROUGH
/// an element is legal and must still validate.
#[test]
fn relaxng_malformed_and_cyclic_schemas_are_errors_not_crashes() {
    let doc = xml_read_memory(
        b"<r><a k=\"1\">t</a></r>",
        None,
        None,
        default_parse_options(),
    )
    .unwrap();
    const NS: &str = "http://relaxng.org/ns/structure/1.0";
    for bad in [
        "<grammar><start/></grammar>".to_string(),
        format!("<grammar xmlns=\"{NS}\"><define name=\"a\"><ref name=\"a\"/></define><start><ref name=\"a\"/></start></grammar>"),
        format!("<grammar xmlns=\"{NS}\"><define name=\"a\"><ref name=\"b\"/></define><define name=\"b\"><ref name=\"a\"/></define><start><ref name=\"a\"/></start></grammar>"),
        format!("<grammar xmlns=\"{NS}\"><define name=\"a\"><choice><ref name=\"a\"/></choice></define><start><ref name=\"a\"/></start></grammar>"),
    ] {
        // Reaching this line at all is the test: it must return, not abort.
        let _ = rusty_xml::xml_relaxng_validate_doc(bad.as_bytes(), &doc);
    }

    // Recursion through an element consumes input, so it terminates and is legal.
    let ok = format!(
        "<grammar xmlns=\"{NS}\"><start><ref name=\"r\"/></start>\
         <define name=\"r\"><element name=\"r\"><zeroOrMore><ref name=\"r\"/></zeroOrMore></element></define></grammar>"
    );
    let nested = xml_read_memory(b"<r><r/></r>", None, None, default_parse_options()).unwrap();
    let res = rusty_xml::xml_relaxng_validate_doc(ok.as_bytes(), &nested);
    assert!(
        res.is_ok(),
        "a grammar recursing through an element must still validate: {res:?}"
    );
}

/// Canonicalization is the XML-DSig path, so depth must not be a limit on it.
///
/// It recursed, carrying the inherited namespace rendering down with it, and a
/// 2000-deep document ABORTED THE PROCESS while being canonicalized -- inside
/// a parser limit of 5000. It was bounded at 400 as a stopgap. The traversal
/// is driven by an explicit stack now, the inherited set shared by Rc rather
/// than cloned per child, and the bound is gone.
#[test]
fn c14n_handles_any_depth_the_parser_accepts() {
    let deep = |n: usize| -> Vec<u8> {
        format!("<r>{}t{}</r>", "<a>".repeat(n), "</a>".repeat(n)).into_bytes()
    };
    for n in [1, 399, 400, 401, 4_000, 4_990] {
        let doc = xml_read_memory(&deep(n), None, None, default_parse_options()).unwrap();
        for exclusive in [false, true] {
            let out = rusty_xml::xml_c14n_doc_dump_memory(&doc, exclusive, true)
                .unwrap_or_else(|e| panic!("c14n failed at depth {n}: {e}"));
            // n nested <a> plus the root, opened and closed.
            assert_eq!(
                String::from_utf8_lossy(&out).matches("<a>").count(),
                n,
                "lost elements at depth {n}"
            );
        }
    }
}

/// A malformed content model must not eat the machine.
///
/// `<!ELEMENT doc (a & b)?>` uses SGML's "and" connector. `&` is not a name
/// character, so the content-model reader's take_name returned "" and the
/// position never advanced -- the loop pushed an empty token forever. Thirty-two
/// bytes of DTD grew a Vec until the process died asking for 32 GB, and any
/// document with a DTD could do it to anything that validates.
///
/// Found by the W3C conformance suite (not-wf-sa-135) on its very first run.
#[test]
fn a_malformed_content_model_terminates() {
    for model in [
        "(a & b)?",
        "(a b)",
        "(&)",
        "((((",
        "(a|",
        "(a,,b)",
        "(",
        "()",
        "(#PCDATA|a)*",
        "(a,b,c)+",
        "(a**)",
        "(|)",
        "(a|)",
        "(~)",
    ] {
        let src = format!("<!DOCTYPE doc [\n<!ELEMENT doc {model}>\n]>\n<doc></doc>");
        // Either verdict is fine. Returning at all is the point.
        if let Ok(doc) = xml_read_memory(src.as_bytes(), None, None, default_parse_options()) {
            let _ = rusty_xml::xml_validate_document(&doc);
        }
    }
}

/// Validity constraints on the declarations and on what elements carry.
///
/// Every one of these was found by the conformance suite, and every one was
/// silently accepted before.
#[test]
fn validity_constraints_on_declarations() {
    let opts = default_parse_options();
    let invalid = |src: &str| {
        let d = xml_read_memory(src.as_bytes(), None, None, opts)
            .unwrap_or_else(|e| panic!("should parse: {src}\n{e}"));
        assert!(
            rusty_xml::xml_validate_document(&d).is_err(),
            "should be invalid: {src}"
        );
    };
    // Unique Element Type Declaration.
    invalid("<!DOCTYPE r [<!ELEMENT r ANY><!ELEMENT e EMPTY><!ELEMENT e EMPTY>]><r/>");
    // ID Attribute Default: an ID cannot carry a default value.
    invalid("<!DOCTYPE r [<!ELEMENT r ANY><!ATTLIST r id ID \"x23\">]><r/>");
    // No Duplicate Types in a mixed content model.
    invalid("<!DOCTYPE r [<!ELEMENT r (#PCDATA|a|a)*><!ELEMENT a EMPTY>]><r/>");
    // No Duplicate Tokens in an enumeration.
    invalid("<!DOCTYPE r [<!ELEMENT r ANY><!ATTLIST r b (one|one) #IMPLIED>]><r/>");
    // Attribute Value Type: the attribute has to be declared.
    invalid("<!DOCTYPE r [<!ELEMENT r EMPTY>]><r xml:space='preserve'/>");
    // A CDATA section is character data even when it is empty, so it breaks an
    // element-only content model.
    invalid("<!DOCTYPE r [<!ELEMENT r (a+)><!ELEMENT a EMPTY>]><r><a/><![CDATA[]]></r>");

    // And the well-formed equivalents must still validate.
    let good = "<!DOCTYPE r [<!ELEMENT r (a+)><!ELEMENT a EMPTY>\
                <!ATTLIST r id ID #IMPLIED><!ATTLIST a k (one|two) \"one\">]>\
                <r id=\"x\"><a/><a k=\"two\"/></r>";
    let d = xml_read_memory(good.as_bytes(), None, None, opts).unwrap();
    rusty_xml::xml_validate_document(&d).expect("should be valid");
}

/// The notation constraints, which could not be checked at all before.
///
/// `<!NOTATION>` was parsed and its name thrown away, so nothing could tell
/// whether an NDATA annotation or a NOTATION attribute type named one that
/// exists.
#[test]
fn notations_must_be_declared() {
    let opts = default_parse_options();
    let invalid = |src: &str| {
        let d = xml_read_memory(src.as_bytes(), None, None, opts)
            .unwrap_or_else(|e| panic!("should parse: {src}\n{e}"));
        assert!(
            rusty_xml::xml_validate_document(&d).is_err(),
            "should be invalid: {src}"
        );
    };
    invalid("<!DOCTYPE p [<!ELEMENT p EMPTY><!ENTITY b SYSTEM \"u\" NDATA Missing>]><p/>");
    invalid("<!DOCTYPE p [<!ELEMENT p EMPTY><!ATTLIST p a NOTATION (nope) #IMPLIED>]><p/>");

    // Not an EMPTY element: a NOTATION attribute on one of those is its own
    // violation, and would mask the thing under test.
    let good = "<!DOCTYPE p [<!ELEMENT p (#PCDATA)><!NOTATION n SYSTEM \"u\">\
                <!ENTITY b SYSTEM \"u\" NDATA n><!ATTLIST p a NOTATION (n) #IMPLIED>]>\
                <p a=\"n\">x</p>";
    let d = xml_read_memory(good.as_bytes(), None, None, opts).unwrap();
    rusty_xml::xml_validate_document(&d).expect("should be valid");
}

/// Declarations name QNames, and so does the DOCTYPE.
///
/// The validator looked elements up by their local part, so an element
/// declared `<!ELEMENT xml:foo>` was reported as having no declaration.
#[test]
fn declarations_are_matched_by_qname() {
    let src = b"<!DOCTYPE xml:foo [<!ELEMENT xml:foo EMPTY>]><xml:foo/>";
    let d = xml_read_memory(src, None, None, default_parse_options()).unwrap();
    rusty_xml::xml_validate_document(&d).expect("declared element reported undeclared");
}

/// An ID or IDREF value is an NCName (Namespaces in XML erratum NE05).
///
/// Stricter than libxml2, which does not check it -- but a VALIDITY constraint
/// costs nothing at parse time and refuses no document anyone can read.
#[test]
fn id_values_are_ncnames() {
    let opts = default_parse_options();
    let d = xml_read_memory(
        b"<!DOCTYPE f [<!ELEMENT f ANY><!ATTLIST f id ID #REQUIRED>]><f id=\"a:b\"/>",
        None,
        None,
        opts,
    )
    .unwrap();
    assert!(
        rusty_xml::xml_validate_document(&d).is_err(),
        "colon in an ID should be invalid"
    );

    let d = xml_read_memory(
        b"<!DOCTYPE f [<!ELEMENT f ANY><!ATTLIST f id ID #REQUIRED>]><f id=\"ab\"/>",
        None,
        None,
        opts,
    )
    .unwrap();
    rusty_xml::xml_validate_document(&d).expect("a plain NCName is fine");
}
