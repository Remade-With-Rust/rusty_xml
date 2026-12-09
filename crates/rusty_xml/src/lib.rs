// The README is this crate's documentation on docs.rs: Cargo packages the
// workspace README at the crate root, where `../README.md` resolves. In the
// workspace there is only the root README (#100), so other builds carry a
// short summary, and the README's examples run as doctests from the root.
#![cfg_attr(docsrs, doc = include_str!("../README.md"))]
#![cfg_attr(
    not(docsrs),
    doc = "libxml2 remade in Rust: parse, tree, SAX, reader, writer, XPath, \
           validation. No C.\n\nThe guide is the README: \
           <https://github.com/Remade-With-Rust/rusty_xml#readme>."
)]
#![forbid(unsafe_code)]

pub use rusty_xml_html::*;
pub use rusty_xml_parser::*;
pub use rusty_xml_reader::*;
pub use rusty_xml_sax::*;
pub use rusty_xml_tree::{
    AttrDecl, AttrDefault, CompactString, ElementDecl, Interrupt, InterruptPoll, Interrupted,
    NeverInterrupt, Node, NodeId, NodeKind, ParseSettings, Walk, XmlDoc, XmlDtd,
    INTERRUPT_POLL_EVERY,
};
pub use rusty_xml_valid::*;
pub use rusty_xml_writer::*;
pub use rusty_xml_xpath::*;

/// The README's examples, run as doctests from the workspace README (#100).
#[cfg(doctest)]
#[doc = include_str!("../../../README.md")]
struct ReadmeDoctests;
