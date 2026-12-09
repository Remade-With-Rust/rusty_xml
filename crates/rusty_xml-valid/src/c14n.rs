//! Canonical XML 1.0 / exclusive C14N. Byte-identity vs `xmllint --c14n`.

use crate::interrupt::{NoPoll, Poll};
use crate::ValidError;
use rusty_xml_tree::{InterruptPoll, NodeId, NodeKind, ParseSettings, XmlDoc};
use std::cmp::Ordering;
use std::rc::Rc;

/// A namespace scope: (prefix, URI) pairs, `""` for the default namespace.
type Scope = Rc<Vec<(String, String)>>;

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
        &[],
        &[],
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
/// The inherited set is shared by `Rc` rather than cloned per child, which is
/// what made the recursive form expensive in the first place.
///
/// So is the parent's namespace scope. Each element used to rebuild its scope
/// by walking every ancestor, which cost depth² on a deep document: a
/// 100,000-deep one took minutes.
enum Step {
    /// Emit this element's start tag, then its children and end tag. Carries
    /// the namespaces already rendered and the parent's namespace scope.
    Open(NodeId, Scope, Scope),
    /// A leaf: text, CDATA, a PI or a comment.
    Inline(NodeId),
    /// Emit the end tag of an element whose children are done.
    Close(String),
}

#[allow(clippy::too_many_arguments)]
fn emit_node<P: Poll>(
    doc: &XmlDoc,
    id: NodeId,
    exclusive: bool,
    with_comments: bool,
    vis_prefixes: &[&str],
    rendered: &[(String, String)],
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
                        emit_node(
                            doc,
                            *kid,
                            exclusive,
                            with_comments,
                            vis_prefixes,
                            rendered,
                            out,
                            poll,
                        )?;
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
        NodeKind::Element => emit_element(
            doc,
            id,
            exclusive,
            with_comments,
            vis_prefixes,
            rendered,
            out,
            poll,
        )?,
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

#[allow(clippy::too_many_arguments)]
fn emit_element<P: Poll>(
    doc: &XmlDoc,
    id: NodeId,
    exclusive: bool,
    with_comments: bool,
    vis_prefixes: &[&str],
    rendered: &[(String, String)],
    out: &mut String,
    poll: &mut P,
) -> Result<(), ValidError> {
    let outer: Scope = match doc.parent(id) {
        Some(p) if p != NodeId::DOCUMENT => Rc::new(in_scope_ns(doc, p)),
        _ => Rc::new(Vec::new()),
    };
    // Its own stack, not `XmlDoc::walk`: each element carries the namespace
    // scope its children render against, which enter and leave cannot pass.
    let mut stack: Vec<Step> = vec![Step::Open(id, Rc::new(rendered.to_vec()), outer)];
    while let Some(step) = stack.pop() {
        poll.tick()?;
        let (id, rendered, outer) = match step {
            Step::Close(qn) => {
                out.push_str("</");
                out.push_str(&qn);
                out.push('>');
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
            Step::Open(id, rendered, outer) => (id, rendered, outer),
        };

        // This element's scope: the parent's, with its own declarations on
        // top (a later duplicate wins, as the ancestor walk had it).
        let scope: Scope = if doc.ns_defs(id).is_empty() {
            outer
        } else {
            let mut v: Vec<(String, String)> = outer.as_ref().clone();
            for (pre, href) in doc.ns_defs(id) {
                let key = pre.clone().unwrap_or_default();
                match v.iter_mut().find(|(k, _)| *k == key) {
                    Some(e) => e.1 = href.clone(),
                    None => v.push((key, href.clone())),
                }
            }
            Rc::new(v)
        };

        let qn = qname(doc.prefix(id), doc.name(id));
        out.push('<');
        out.push_str(&qn);

        let mut ns_attrs = namespaces_to_emit(doc, id, exclusive, vis_prefixes, &rendered, &scope);
        ns_attrs.sort_by(|a, b| a.0.cmp(&b.0));
        for (pre, href) in &ns_attrs {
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
        }

        // Every child of this element shares one inherited set, so it is
        // built once and shared by pointer rather than cloned per child.
        let child_rendered = if ns_attrs.is_empty() {
            Rc::clone(&rendered)
        } else {
            let mut v: Vec<(String, String)> = rendered.as_ref().clone();
            for (pre, href) in &ns_attrs {
                v.retain(|(p, _)| p != pre);
                v.push((pre.clone(), href.clone()));
            }
            Rc::new(v)
        };

        let mut attrs: Vec<(String, String, String)> = Vec::new();
        let mut a = doc.first_attr(id);
        while let Some(x) = a {
            let ns = doc.ns_uri(x).unwrap_or("").to_string();
            attrs.push((ns, doc.qname(x), doc.content(x).to_string()));
            a = doc.next_sibling(x);
        }
        attrs.sort_by(|a, b| cmp_attr(&a.0, &a.1, &b.0, &b.1));
        for (_ns, name, val) in attrs {
            out.push(' ');
            out.push_str(&name);
            out.push_str("=\"");
            out.push_str(&escape_attr(&val));
            out.push('"');
        }
        out.push('>');

        // Pushed in reverse so they pop in document order.
        stack.push(Step::Close(qn));
        let mut kids: Vec<NodeId> = Vec::new();
        let mut c = doc.first_child(id);
        while let Some(x) = c {
            kids.push(x);
            c = doc.next_sibling(x);
        }
        for x in kids.into_iter().rev() {
            if doc.kind(x) == NodeKind::Element {
                stack.push(Step::Open(x, Rc::clone(&child_rendered), Rc::clone(&scope)));
            } else {
                stack.push(Step::Inline(x));
            }
        }
    }
    Ok(())
}

fn qname(prefix: Option<&str>, local: &str) -> String {
    match prefix {
        Some(p) if !p.is_empty() => format!("{p}:{local}"),
        _ => local.to_string(),
    }
}

fn in_scope_ns(doc: &XmlDoc, id: NodeId) -> Vec<(String, String)> {
    let mut map: Vec<(String, String)> = Vec::new();
    let mut cur = Some(id);
    while let Some(n) = cur {
        for (pre, href) in doc.ns_defs(n).iter().rev() {
            let key = pre.clone().unwrap_or_default();
            if !map.iter().any(|(k, _)| k == &key) {
                map.push((key, href.clone()));
            }
        }
        cur = doc.parent(n);
        if cur == Some(NodeId::DOCUMENT) {
            break;
        }
    }
    map
}

fn namespaces_to_emit(
    doc: &XmlDoc,
    id: NodeId,
    exclusive: bool,
    vis_prefixes: &[&str],
    rendered: &[(String, String)],
    scope: &[(String, String)],
) -> Vec<(String, String)> {
    let mut map: Vec<(String, String)> = Vec::new();
    map.extend(
        scope
            .iter()
            .filter(|(pre, href)| {
                if pre == "xml" && href == XML_NS {
                    return false;
                }
                if exclusive {
                    if !visibly_used(doc, id, pre, vis_prefixes) {
                        return false;
                    }
                    if pre.is_empty() && href.is_empty() {
                        return rendered.iter().any(|(p, h)| p.is_empty() && !h.is_empty());
                    }
                    return !rendered.iter().any(|(p, h)| p == pre && h == href);
                }
                if rendered.iter().any(|(p, h)| p == pre && h == href) {
                    return false;
                }
                if pre.is_empty() && href.is_empty() {
                    return rendered.iter().any(|(p, h)| p.is_empty() && !h.is_empty());
                }
                true
            })
            .cloned(),
    );
    map
}

fn visibly_used(doc: &XmlDoc, id: NodeId, pre: &str, extra: &[&str]) -> bool {
    if extra.contains(&pre) {
        return true;
    }
    if pre.is_empty() {
        return doc.prefix(id).is_none();
    }
    if doc.prefix(id) == Some(pre) {
        return true;
    }
    let mut a = doc.first_attr(id);
    while let Some(x) = a {
        if doc.prefix(x) == Some(pre) {
            return true;
        }
        a = doc.next_sibling(x);
    }
    false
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
