//! Canonical XML 1.0 / exclusive C14N. Byte-identity vs `xmllint --c14n`.

use crate::interrupt::{NoPoll, Poll};
use crate::ValidError;
use rusty_xml_tree::{InterruptPoll, NodeId, NodeKind, ParseSettings, XmlDoc};
use std::cmp::Ordering;
use std::collections::HashMap;

/// The namespace bindings at the point being written, by prefix (`""` for
/// the default namespace).
type Bindings<'d> = HashMap<&'d str, Binding<'d>>;

/// One prefix's URIs, innermost last. An element pushes what it declares and
/// what it writes, and its end tag pops them, so nothing is copied per
/// element. Each declaring element used to clone the whole scope, and every
/// element searched all of it: 1,000 namespaces over 1,000 children took 1.4 s
/// (#112).
#[derive(Default)]
struct Binding<'d> {
    /// Declared by the open elements.
    scope: Vec<&'d str>,
    /// Written on the open elements' start tags.
    written: Vec<&'d str>,
}

/// libxml2 `xmlC14NMode`.
pub const XML_C14N_1_0: i32 = 0;
pub const XML_C14N_EXCLUSIVE_1_0: i32 = 1;
pub const XML_C14N_1_1: i32 = 2;

const XML_NS: &str = "http://www.w3.org/XML/1998/namespace";

/// `xmlC14NDocDumpMemory`.
#[doc(alias = "xmlC14NDocDumpMemory")]
pub fn xml_c14n_doc_dump_memory(
    doc: &XmlDoc,
    exclusive: bool,
    with_comments: bool,
) -> Result<Vec<u8>, String> {
    c14n(doc, exclusive, with_comments, &mut NoPoll).map_err(ValidError::into_message)
}

/// [`xml_c14n_doc_dump_memory`] with [`ParseSettings`], and typed errors.
/// With an interrupt it stops with [`ValidError::Interrupted`] once that
/// fires; it is polled every few hundred nodes written. The other fields are
/// not used (#92).
pub fn xml_c14n_doc_dump_memory_with(
    doc: &XmlDoc,
    exclusive: bool,
    with_comments: bool,
    settings: &ParseSettings<'_>,
) -> Result<Vec<u8>, ValidError> {
    match settings.interrupt {
        Some(i) => c14n(doc, exclusive, with_comments, &mut InterruptPoll::new(i)),
        None => c14n(doc, exclusive, with_comments, &mut NoPoll),
    }
}

fn c14n<P: Poll>(
    doc: &XmlDoc,
    exclusive: bool,
    with_comments: bool,
    poll: &mut P,
) -> Result<Vec<u8>, ValidError> {
    poll.check()?;
    let mut out = String::new();
    emit_node(
        doc,
        NodeId::DOCUMENT,
        exclusive,
        with_comments,
        &mut out,
        poll,
    )?;
    Ok(out.into_bytes())
}

/// Inclusive C14N 1.0 without comments.
pub fn xml_c14n_1_0(doc: &XmlDoc) -> Result<Vec<u8>, String> {
    xml_c14n_doc_dump_memory(doc, false, false)
}

/// Exclusive C14N 1.0 without comments.
pub fn xml_exc_c14n_1_0(doc: &XmlDoc) -> Result<Vec<u8>, String> {
    xml_c14n_doc_dump_memory(doc, true, false)
}

/// One unit of canonicalization work, replacing recursion into children.
///
/// This used to recurse, carrying the inherited namespace rendering down with
/// it, so depth cost stack: a 2000-deep document ABORTED THE PROCESS while
/// being canonicalized, inside a parser limit of 5000. It was bounded at 400
/// as a stopgap; the bound is gone now because the traversal is.
///
/// The namespace bindings live beside the stack ([`Bindings`]), so a step
/// carries none: an element's `Close` undoes what its `Open` pushed.
enum Step<'d> {
    /// Emit this element's start tag, then its children and end tag.
    Open(NodeId),
    /// A leaf: text, CDATA, a PI or a comment.
    Inline(NodeId),
    /// Emit the end tag of an element whose children are done, and drop its
    /// declarations and the prefixes its start tag wrote.
    Close(NodeId, String, Vec<&'d str>),
}

fn emit_node<P: Poll>(
    doc: &XmlDoc,
    id: NodeId,
    exclusive: bool,
    with_comments: bool,
    out: &mut String,
    poll: &mut P,
) -> Result<(), ValidError> {
    match doc.kind(id) {
        NodeKind::Document | NodeKind::HtmlDocument => {
            let mut kids = Vec::new();
            let mut c = doc.first_child(id);
            while let Some(x) = c {
                kids.push(x);
                c = doc.next_sibling(x);
            }
            let mut after_element = false;
            let mut before_element = true;
            let mut seen_pi_or_comment = false;
            for kid in &kids {
                match doc.kind(*kid) {
                    NodeKind::Element => {
                        before_element = false;
                        emit_node(doc, *kid, exclusive, with_comments, out, poll)?;
                        after_element = true;
                    }
                    NodeKind::Pi => {
                        if after_element || seen_pi_or_comment {
                            out.push('\n');
                        }
                        emit_pi(doc, *kid, out);
                        if before_element {
                            out.push('\n');
                        }
                        seen_pi_or_comment = true;
                    }
                    NodeKind::Comment if with_comments => {
                        if after_element || seen_pi_or_comment {
                            out.push('\n');
                        }
                        emit_comment(doc, *kid, out);
                        if before_element {
                            out.push('\n');
                        }
                        seen_pi_or_comment = true;
                    }
                    _ => {}
                }
            }
        }
        NodeKind::Element => emit_element(doc, id, exclusive, with_comments, out, poll)?,
        NodeKind::Text => out.push_str(&escape_text(doc.content(id))),
        NodeKind::CData => out.push_str(&escape_text(doc.content(id))),
        NodeKind::Pi => emit_pi(doc, id, out),
        NodeKind::Comment if with_comments => emit_comment(doc, id, out),
        _ => {}
    }
    Ok(())
}

fn emit_pi(doc: &XmlDoc, id: NodeId, out: &mut String) {
    out.push_str("<?");
    out.push_str(doc.name(id));
    let data = doc.content(id);
    if !data.is_empty() {
        out.push(' ');
        out.push_str(data);
    }
    out.push_str("?>");
}

fn emit_comment(doc: &XmlDoc, id: NodeId, out: &mut String) {
    out.push_str("<!--");
    out.push_str(doc.content(id));
    out.push_str("-->");
}

fn emit_element<P: Poll>(
    doc: &XmlDoc,
    id: NodeId,
    exclusive: bool,
    with_comments: bool,
    out: &mut String,
    poll: &mut P,
) -> Result<(), ValidError> {
    let mut ns: Bindings<'_> = HashMap::new();
    // Its own stack, not `XmlDoc::walk`: an end tag needs what its start tag
    // wrote, which enter and leave cannot pass.
    let mut stack: Vec<Step<'_>> = vec![Step::Open(id)];
    while let Some(step) = stack.pop() {
        poll.tick()?;
        let id = match step {
            Step::Close(id, qn, written) => {
                out.push_str("</");
                out.push_str(&qn);
                out.push('>');
                for (pre, _) in doc.ns_defs(id) {
                    if let Some(b) = ns.get_mut(pre.as_deref().unwrap_or("")) {
                        b.scope.pop();
                    }
                }
                for pre in written {
                    if let Some(b) = ns.get_mut(pre) {
                        b.written.pop();
                    }
                }
                continue;
            }
            // Text, CDATA, PIs and comments have no children, so they never
            // needed a frame; emit them where they stand.
            Step::Inline(id) => {
                match doc.kind(id) {
                    NodeKind::Text | NodeKind::CData => out.push_str(&escape_text(doc.content(id))),
                    NodeKind::Pi => emit_pi(doc, id, out),
                    NodeKind::Comment if with_comments => emit_comment(doc, id, out),
                    _ => {}
                }
                continue;
            }
            Step::Open(id) => id,
        };

        // A later duplicate wins: it is pushed last.
        let defs = doc.ns_defs(id);
        for (pre, href) in defs {
            ns.entry(pre.as_deref().unwrap_or(""))
                .or_default()
                .scope
                .push(href);
        }

        let qn = qname(doc.prefix(id), doc.name(id));
        out.push('<');
        out.push_str(&qn);

        // The only prefixes that can need writing here. Inclusive: the ones
        // declared here, since an ancestor wrote its own. Exclusive: the ones
        // this element or its attributes use.
        let mut pres: Vec<&str> = if exclusive {
            std::iter::once(doc.prefix(id).unwrap_or(""))
                .chain(doc.attrs(id).filter_map(|a| doc.prefix(a)))
                .collect()
        } else {
            defs.iter()
                .map(|(p, _)| p.as_deref().unwrap_or(""))
                .collect()
        };
        pres.sort_unstable();
        pres.dedup();
        pres.retain(|&pre| {
            let Some(b) = ns.get_mut(pre) else {
                return false;
            };
            let Some(&href) = b.scope.last() else {
                return false;
            };
            if !must_write(pre, href, b.written.last().copied()) {
                return false;
            }
            b.written.push(href);
            out.push(' ');
            if pre.is_empty() {
                out.push_str("xmlns");
            } else {
                out.push_str("xmlns:");
                out.push_str(pre);
            }
            out.push_str("=\"");
            out.push_str(&escape_attr(href));
            out.push('"');
            true
        });

        let mut attrs: Vec<(&str, String, &str)> = doc
            .attrs(id)
            .map(|x| (doc.ns_uri(x).unwrap_or(""), doc.qname(x), doc.content(x)))
            .collect();
        attrs.sort_by(|a, b| cmp_attr(a.0, &a.1, b.0, &b.1));
        for (_ns, name, val) in attrs {
            out.push(' ');
            out.push_str(&name);
            out.push_str("=\"");
            out.push_str(&escape_attr(val));
            out.push('"');
        }
        out.push('>');

        // The children go on in reverse, so they pop in document order.
        stack.push(Step::Close(id, qn, pres));
        let kids = stack.len();
        for x in doc.children(id) {
            stack.push(if doc.kind(x) == NodeKind::Element {
                Step::Open(x)
            } else {
                Step::Inline(x)
            });
        }
        stack[kids..].reverse();
    }
    Ok(())
}

/// Does binding `pre` to `href` have to be written on this start tag, given
/// what the innermost ancestor to write `pre` wrote? Not when it wrote the
/// same, and an empty default namespace only to undo one written above.
fn must_write(pre: &str, href: &str, written: Option<&str>) -> bool {
    if pre == "xml" && href == XML_NS {
        return false;
    }
    if pre.is_empty() && href.is_empty() {
        return written.is_some_and(|h| !h.is_empty());
    }
    written != Some(href)
}

fn qname(prefix: Option<&str>, local: &str) -> String {
    match prefix {
        Some(p) if !p.is_empty() => format!("{p}:{local}"),
        _ => local.to_string(),
    }
}

fn cmp_attr(ans: &str, an: &str, bns: &str, bn: &str) -> Ordering {
    let au = ans;
    let bu = bns;
    match (au.is_empty(), bu.is_empty()) {
        (true, false) => Ordering::Less,
        (false, true) => Ordering::Greater,
        _ => au.cmp(bu).then_with(|| {
            let al = an.rsplit(':').next().unwrap_or(an);
            let bl = bn.rsplit(':').next().unwrap_or(bn);
            al.cmp(bl)
        }),
    }
}

fn escape_text(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\r' => out.push_str("&#xD;"),
            c => out.push(c),
        }
    }
    out
}

fn escape_attr(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '"' => out.push_str("&quot;"),
            '\t' => out.push_str("&#x9;"),
            '\n' => out.push_str("&#xA;"),
            '\r' => out.push_str("&#xD;"),
            c => out.push(c),
        }
    }
    out
}
