//! HTML parser (libxml2 2.15 `HTMLparser.h` semantics). No C.
//!
//! Split from `rusty_xml-parser` (#92): it shares only `rusty_xml-core` with
//! the XML parser, and the compiler holds it to that. Use it through
//! `rusty_xml`, which re-exports it.

#![forbid(unsafe_code)]

mod html;
mod html_encoding;
mod html_entities;
mod html_scan;
mod html_tags;

pub use html::*;
pub use html_entities::{decode_html_text, html_entity};
/// The one settings type every long call takes (#71, #92), at this crate's
/// path too.
pub use rusty_xml_tree::ParseSettings;
