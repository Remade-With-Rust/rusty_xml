//! rusty_xml-tree's own API (#101): building and mutating a document,
//! properties, content, the non-recursive walk, the settings rule and the
//! interrupt implementations.

use rusty_xml_tree::{Interrupt, NeverInterrupt, NodeId, NodeKind, ParseSettings, Walk, XmlDoc};
use std::sync::atomic::{AtomicBool, Ordering};

/// `<r a="1"><x>one</x><y>two</y></r>`, built through the API.
fn sample() -> (XmlDoc, NodeId, NodeId, NodeId) {
    let mut d = XmlDoc::xml_new_doc(Some("1.0"));
    let r = d.xml_new_doc_node(None, "r", None);
    d.xml_doc_set_root_element(r);
    d.xml_set_prop(r, "a", "1");
    let x = d.xml_new_child(r, None, "x", Some("one"));
    let y = d.xml_new_child(r, None, "y", Some("two"));
    (d, r, x, y)
}

#[test]
fn a_built_document_has_its_shape() {
    let (d, r, x, y) = sample();
    assert_eq!(d.xml_doc_get_root_element(), Some(r));
    assert_eq!(d.name(r), "r");
    assert_eq!(d.first_child(r), Some(x));
    assert_eq!(d.next_sibling(x), Some(y));
    assert_eq!(d.parent(y), Some(r));
    assert_eq!(d.xml_node_get_content(r), "onetwo");
    assert_eq!(d.xml_get_prop(r, "a").as_deref(), Some("1"));
}

#[test]
fn properties_are_set_replaced_and_removed() {
    let (mut d, r, _, _) = sample();
    d.xml_set_prop(r, "a", "2");
    assert_eq!(d.xml_get_prop(r, "a").as_deref(), Some("2"));
    assert_eq!(d.attrs(r).count(), 1, "replaced, not added");
    assert!(d.xml_unset_prop(r, "a"));
    assert!(!d.xml_has_prop(r, "a"));
}

#[test]
fn nodes_unlink_and_move() {
    let (mut d, r, x, y) = sample();
    d.xml_unlink_node(x);
    assert_eq!(d.first_child(r), Some(y));
    assert_eq!(d.parent(x), None);
    d.xml_add_next_sibling(y, x);
    assert_eq!(d.next_sibling(y), Some(x));
    assert_eq!(d.xml_node_get_content(r), "twoone");
}

#[test]
fn walk_visits_in_document_order_and_can_skip() {
    let (d, r, x, _) = sample();
    let mut seen = Vec::new();
    d.walk(
        r,
        |n| {
            if d.node(n).kind == NodeKind::Element {
                seen.push(d.name(n).to_string());
            }
            if n == x {
                Walk::Skip
            } else {
                Walk::Descend
            }
        },
        |_| {},
    );
    // Below `r`, not `r` itself; `x`'s text is skipped.
    assert_eq!(seen, ["x", "y"]);
}

/// A walk keeps its own stack: nesting deeper than a native stack would
/// allow is fine.
#[test]
fn walk_does_not_recurse() {
    let mut d = XmlDoc::xml_new_doc(None);
    let mut cur = d.xml_new_doc_node(None, "e", None);
    d.xml_doc_set_root_element(cur);
    for _ in 0..200_000 {
        cur = d.xml_new_child(cur, None, "e", None);
    }
    let root = d.xml_doc_get_root_element().unwrap();
    let mut n = 0usize;
    d.walk(
        root,
        |_| {
            n += 1;
            Walk::Descend
        },
        |_| {},
    );
    // Every node below the root.
    assert_eq!(n, 200_000);
}

#[test]
fn the_depth_cap_rule() {
    let s = ParseSettings::new();
    assert_eq!(s.depth_cap(256, 2048, false), 256);
    assert_eq!(s.depth_cap(256, 2048, true), 2048);
    assert_eq!(s.with_max_depth(9).depth_cap(256, 2048, true), 9);
    assert_eq!(s.with_max_depth(-1).depth_cap(256, 2048, false), usize::MAX);
}

#[test]
fn interrupts_from_a_flag_a_closure_or_never() {
    let flag = AtomicBool::new(false);
    assert!(!flag.is_interrupted());
    flag.store(true, Ordering::Relaxed);
    assert!(flag.is_interrupted());
    assert!((|| true).is_interrupted());
    assert!(!NeverInterrupt.is_interrupted());
    assert!(ParseSettings::new().with_interrupt(&flag).is_interrupted());
}
