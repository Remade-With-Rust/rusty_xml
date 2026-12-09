//! ISO Schematron: `rule/@context` + `assert/@test` / `report/@test` via XPath 1.0.

use crate::interrupt::{NoPoll, Poll, PollWith};
use crate::ValidError;
use rusty_xml_parser::{default_parse_options, xml_read_memory};
use rusty_xml_tree::{Interrupt, NodeId, NodeKind, ParseSettings, Walk, XmlDoc};
use rusty_xml_xpath::{
    xml_xpath_cast_to_boolean, xml_xpath_eval, xml_xpath_eval_with, XPathError, XPathObject,
    XmlXPathContext,
};

const SCH: &[&str] = &[
    "http://purl.oclc.org/dsdl/schematron",
    "http://www.ascc.net/xml/schematron",
];

/// `xmlSchematronValidateDoc`.
#[doc(alias = "xmlSchematronValidateDoc")]
pub fn xml_schematron_validate_doc(sch: &[u8], doc: &XmlDoc) -> Result<(), String> {
    schematron_validate(sch, doc, &mut NoPoll).map_err(ValidError::into_message)
}

/// [`xml_schematron_validate_doc`] with [`ParseSettings`], and typed
/// errors. With an interrupt it stops with [`ValidError::Interrupted`] once
/// that fires; it is polled before and after the schema is parsed, between
/// XPath evaluations, and inside each evaluation, so one expensive test
/// cannot run past it (#58). The other fields are not used (#92).
pub fn xml_schematron_validate_doc_with(
    sch: &[u8],
    doc: &XmlDoc,
    settings: &ParseSettings<'_>,
) -> Result<(), ValidError> {
    match settings.interrupt {
        Some(i) => schematron_validate(sch, doc, &mut PollWith::new(i)),
        None => schematron_validate(sch, doc, &mut NoPoll),
    }
}

fn schematron_validate<P: Poll>(sch: &[u8], doc: &XmlDoc, poll: &mut P) -> Result<(), ValidError> {
    poll.check()?;
    let sdoc =
        xml_read_memory(sch, None, None, default_parse_options()).map_err(|e| e.to_string())?;
    poll.check()?;
    let mut errors = Vec::new();
    walk_schema(
        &sdoc,
        sdoc.xml_doc_get_root_element(),
        doc,
        &mut errors,
        poll,
    )?;
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("; ").into())
    }
}

fn is_sch(doc: &XmlDoc, id: NodeId, name: &str) -> bool {
    doc.kind(id) == NodeKind::Element
        && doc.name(id) == name
        && (doc.ns_uri(id).map(|u| SCH.contains(&u)).unwrap_or(true))
}

/// Run every rule, visiting the schema document in document order. It used to
/// recurse once per level of the schema, so a deeply nested schema could
/// overflow the stack.
fn walk_schema<P: Poll>(
    sdoc: &XmlDoc,
    node: Option<NodeId>,
    doc: &XmlDoc,
    errors: &mut Vec<String>,
    poll: &mut P,
) -> Result<(), ValidError> {
    let Some(top) = node else { return Ok(()) };
    run_rule(sdoc, top, doc, errors, poll)?;
    let mut failed = Ok(());
    sdoc.walk(
        top,
        |id| match run_rule(sdoc, id, doc, errors, poll) {
            Ok(()) => Walk::Descend,
            Err(e) => {
                failed = Err(e);
                Walk::Stop
            }
        },
        |_| {},
    );
    failed
}

/// A rule's `context` as an XPath over the whole document. It is a pattern
/// (ISO Schematron; libxml2 compiles it with `xmlPatterncompile`): `r` matches
/// every `r` element wherever it is. Evaluated as a relative path it found
/// nothing below the root element, so a bare-name rule never fired and every
/// document passed. Each `|` alternative that is not already absolute is
/// taken from anywhere (`//`).
fn context_xpath(pattern: &str) -> String {
    let mut alts = Vec::new();
    let (mut depth, mut quote, mut start) = (0i32, None::<char>, 0usize);
    for (i, c) in pattern.char_indices() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), _) => {}
            (None, '\'' | '"') => quote = Some(c),
            (None, '[' | '(') => depth += 1,
            (None, ']' | ')') => depth -= 1,
            (None, '|') if depth == 0 => {
                alts.push(&pattern[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    alts.push(&pattern[start..]);
    alts.iter()
        .map(|a| {
            let a = a.trim();
            if a.starts_with('/') {
                a.to_string()
            } else {
                format!("//{a}")
            }
        })
        .collect::<Vec<_>>()
        .join(" | ")
}

fn run_rule<P: Poll>(
    sdoc: &XmlDoc,
    id: NodeId,
    doc: &XmlDoc,
    errors: &mut Vec<String>,
    poll: &mut P,
) -> Result<(), ValidError> {
    if is_sch(sdoc, id, "rule") {
        if let Some(ctx) = sdoc.xml_get_prop(id, "context") {
            poll.tick()?;
            let nodes = eval_nodeset(doc, &context_xpath(&ctx), poll.interrupt())?;
            let mut c = sdoc.first_child(id);
            while let Some(x) = c {
                if is_sch(sdoc, x, "assert") {
                    if let Some(test) = sdoc.xml_get_prop(x, "test") {
                        for n in &nodes {
                            poll.tick()?;
                            if !eval_bool(doc, *n, &test, poll.interrupt())? {
                                errors.push(sdoc.xml_node_get_content(x));
                            }
                        }
                    }
                } else if is_sch(sdoc, x, "report") {
                    if let Some(test) = sdoc.xml_get_prop(x, "test") {
                        for n in &nodes {
                            poll.tick()?;
                            if eval_bool(doc, *n, &test, poll.interrupt())? {
                                errors.push(sdoc.xml_node_get_content(x));
                            }
                        }
                    }
                }
                c = sdoc.next_sibling(x);
            }
        }
    }
    Ok(())
}

/// Evaluate `expr`, through the interruptible entry when there is an
/// interrupt. `Ok(None)` is an evaluation error, which a test reads as false
/// and a context as no nodes; an interrupt is never read that way; it ends
/// the validation.
fn eval(
    expr: &str,
    ctx: &XmlXPathContext<'_>,
    interrupt: Option<&dyn Interrupt>,
) -> Result<Option<XPathObject>, ValidError> {
    match interrupt {
        None => Ok(xml_xpath_eval(expr, ctx).ok()),
        Some(i) => match xml_xpath_eval_with(expr, ctx, &ParseSettings::new().with_interrupt(i)) {
            Ok(o) => Ok(Some(o)),
            Err(XPathError::Interrupted) => Err(ValidError::Interrupted),
            Err(_) => Ok(None),
        },
    }
}

fn eval_nodeset(
    doc: &XmlDoc,
    expr: &str,
    interrupt: Option<&dyn Interrupt>,
) -> Result<Vec<NodeId>, ValidError> {
    let ctx = XmlXPathContext::xml_xpath_new_context(doc);
    Ok(match eval(expr, &ctx, interrupt)? {
        Some(XPathObject::NodeSet(v)) => v,
        _ => vec![],
    })
}

fn eval_bool(
    doc: &XmlDoc,
    node: NodeId,
    expr: &str,
    interrupt: Option<&dyn Interrupt>,
) -> Result<bool, ValidError> {
    let mut ctx = XmlXPathContext::xml_xpath_new_context(doc);
    ctx.xml_xpath_set_context_node(node);
    Ok(eval(expr, &ctx, interrupt)?.is_some_and(|o| xml_xpath_cast_to_boolean(&o)))
}

#[cfg(test)]
mod tests {
    use super::context_xpath;

    #[test]
    fn a_context_pattern_matches_anywhere() {
        assert_eq!(context_xpath("r"), "//r");
        assert_eq!(context_xpath("/r"), "/r");
        assert_eq!(context_xpath("a | b[@x='|']"), "//a | //b[@x='|']");
        assert_eq!(context_xpath("//a"), "//a");
    }
}
