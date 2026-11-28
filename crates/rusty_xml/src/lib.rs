#![doc = include_str!("../README.md")]
#![forbid(unsafe_code)]

pub use rusty_xml_parser::*;
pub use rusty_xml_html::*;
pub use rusty_xml_tree::{
    AttrDecl, AttrDefault, CompactString, ElementDecl, Interrupt, ParseSettings, Walk, InterruptPoll, Interrupted, NeverInterrupt,
    Node, NodeId, NodeKind, XmlDoc, XmlDtd, INTERRUPT_POLL_EVERY,
};
pub use rusty_xml_sax::*;
pub use rusty_xml_reader::*;
pub use rusty_xml_writer::*;
pub use rusty_xml_xpath::*;
pub use rusty_xml_valid::*;
