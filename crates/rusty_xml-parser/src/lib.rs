//! Well-formed XML parser (libxml2 `parser.h` semantics): one-shot, push and
//! SAX parsing, DTDs, XInclude and catalogs. No C.
//!
//! The HTML parser is `rusty_xml-html`; what both share is `rusty_xml-core`,
//! re-exported here so `XmlError`, the option bits and the encoding functions
//! keep their paths (#92).

#![forbid(unsafe_code)]

mod chvalid_tables;
pub mod chvalid;
mod parse;
mod catalog;
mod xinclude;
mod dtd;

pub use rusty_xml_core::*;
pub use chvalid::*;
pub use parse::*;
pub use catalog::*;
pub use xinclude::*;
pub use dtd::*;
/// The one settings type every long call takes (#71, #92), at this crate's
/// path too.
pub use rusty_xml_tree::{ParseSettings, PARSE_MAX_AMPLIFICATION_DEFAULT};
