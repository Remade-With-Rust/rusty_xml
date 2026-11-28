//! Well-formed XML parser (libxml2 `parser.h` semantics). No C.

#![forbid(unsafe_code)]

mod chvalid_tables;
pub mod chvalid;
mod error;
mod encoding_tables;
mod encoding_tables_more;
mod encoding;
mod arena;
mod attr_dup;
mod parse;
mod catalog;
mod html_entities;
mod html_tags;
mod charref;
mod html;
mod html_encoding;
mod xinclude;
mod dtd;

pub use error::*;
pub use chvalid::*;
pub use encoding::*;
pub use parse::*;
pub use catalog::*;
pub use html::*;
pub use html_entities::{decode_html_text, html_entity};
pub use xinclude::*;
pub use dtd::*;
/// The one settings type every long call takes (#71, #92), at this crate's
/// path too.
pub use rusty_xml_tree::{ParseSettings, PARSE_MAX_AMPLIFICATION_DEFAULT};
