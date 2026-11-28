//! The code the XML and HTML parsers share (#71, #92): the error type, byte
//! decoding, the node-arena rule, the attribute-duplicate set, numeric
//! character references, and the option bits both read.
//!
//! A crate of its own so the boundary is checked by the compiler: neither
//! parser can call into the other, and whatever both need is here, in a diff
//! of this crate. Use it through `rusty_xml` (or `rusty_xml-parser`, which
//! re-exports it). The modules marked hidden are the parsers' plumbing, not
//! an API.

#![forbid(unsafe_code)]

#[doc(hidden)]
pub mod arena;
#[doc(hidden)]
pub mod attr_dup;
#[doc(hidden)]
pub mod charref;
mod encoding;
mod encoding_tables;
mod encoding_tables_more;
mod error;
mod options;

pub use encoding::*;
pub use error::*;
pub use options::*;
