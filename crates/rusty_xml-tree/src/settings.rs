//! One settings type for every long-running call (#71).
//!
//! Every long call takes a [`ParseSettings`] in its `*_with` form: the HTML
//! and XML parsers, SAX, DTD loading, XInclude, the reader, XPath, the
//! validators, C14N and save. It carries the interrupt they poll, the nesting
//! cap and the entity amplification factor; a call ignores the fields it has
//! no use for. Since 0.11 it is the only settings type (#92).

use crate::{Interrupt, InterruptPoll};

/// libxml2's default entity amplification factor (`maxAmpl`).
pub const PARSE_MAX_AMPLIFICATION_DEFAULT: u32 = 5;

/// Settings for a long-running call beyond its option bits.
///
/// Build it from [`Default`] (or [`ParseSettings::new`]) and the `with_*`
/// methods; the struct is `#[non_exhaustive]` so later settings can be added
/// without a break. A field a call does not use is ignored: the HTML parser
/// has no entities, so it ignores [`ParseSettings::max_amplification`].
#[derive(Clone, Copy)]
#[non_exhaustive]
pub struct ParseSettings<'a> {
    /// `xmlCtxtSetMaxAmplification`: the entity amplification factor, default
    /// [`PARSE_MAX_AMPLIFICATION_DEFAULT`]. Once entity expansion passes
    /// 1,000,000 bytes, the parse fails if the expanded size divided by this
    /// factor exceeds the input consumed so far. 0 is treated as 1. Raise it
    /// only for trusted input.
    pub max_amplification: u32,
    /// The nesting cap.
    ///
    /// - `0` (the default): the parser's own. HTML: libxml2's 256, or 2048
    ///   under `XML_PARSE_HUGE`. XML: 5,000, or 1,000,000 under
    ///   `XML_PARSE_HUGE`.
    /// - A positive value: that cap.
    /// - A negative value (`-1`): no cap.
    pub max_depth: i32,
    /// The most nodes a parse may put in its tree, attributes and the document
    /// node included ([`XmlDoc::len`](crate::XmlDoc::len)); `0` (the default)
    /// for no cap. Memory per input byte is high (8 MiB of `<a/>` peaks at
    /// 432 MiB), so a caller parsing untrusted input can bound it here (#110).
    ///
    /// Past the cap XML fails with `XML_ERR_RESOURCE_LIMIT` (114). HTML stops,
    /// keeps the tree built so far and records the error in
    /// [`XmlDoc::warnings`](crate::XmlDoc::warnings), as at the nesting cap.
    /// The check runs between tokens, so a tree can pass the cap by the nodes
    /// of one token. Not used where no tree is built (`XML_PARSE_NO_TREE`).
    pub max_nodes: usize,
    /// The most attributes one tag may have, repeats and namespace
    /// declarations included; `0` (the default) for no cap. Reported as
    /// [`ParseSettings::max_nodes`] is; HTML drops the tag that passed it.
    pub max_attributes: usize,
    /// Cooperative cancellation: polled during the call; when it fires the
    /// call fails with its "interrupted" error (`XML_ERR_USER_STOP`, 111, for
    /// the parsers), even under `XML_PARSE_RECOVER`.
    pub interrupt: Option<&'a dyn Interrupt>,
}

impl Default for ParseSettings<'_> {
    fn default() -> Self {
        Self {
            max_amplification: PARSE_MAX_AMPLIFICATION_DEFAULT,
            max_depth: 0,
            max_nodes: 0,
            max_attributes: 0,
            interrupt: None,
        }
    }
}

impl std::fmt::Debug for ParseSettings<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ParseSettings")
            .field("max_amplification", &self.max_amplification)
            .field("max_depth", &self.max_depth)
            .field("max_nodes", &self.max_nodes)
            .field("max_attributes", &self.max_attributes)
            .field("interrupt", &self.interrupt.is_some())
            .finish()
    }
}

impl<'a> ParseSettings<'a> {
    /// The defaults: amplification factor 5, the parser's nesting cap, no
    /// interrupt.
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the entity amplification factor (`xmlCtxtSetMaxAmplification`).
    pub fn with_max_amplification(mut self, max_amplification: u32) -> Self {
        self.max_amplification = max_amplification;
        self
    }

    /// Sets the nesting cap: `0` for the parser's own, a positive cap, or
    /// `-1` for none.
    pub fn with_max_depth(mut self, max_depth: i32) -> Self {
        self.max_depth = max_depth;
        self
    }

    /// Sets the most nodes a parse may build; `0` for no cap.
    pub fn with_max_nodes(mut self, max_nodes: usize) -> Self {
        self.max_nodes = max_nodes;
        self
    }

    /// Sets the most attributes one tag may have; `0` for no cap.
    pub fn with_max_attributes(mut self, max_attributes: usize) -> Self {
        self.max_attributes = max_attributes;
        self
    }

    /// Sets the interrupt the call polls.
    pub fn with_interrupt(mut self, interrupt: &'a dyn Interrupt) -> Self {
        self.interrupt = Some(interrupt);
        self
    }

    /// The nesting cap these settings give a parser whose own cap is
    /// `default`, or `huge_default` when `huge` (`XML_PARSE_HUGE`) is set.
    /// `usize::MAX` means no cap. One rule for both parsers (#71).
    pub fn depth_cap(&self, default: usize, huge_default: usize, huge: bool) -> usize {
        match self.max_depth {
            0 if huge => huge_default,
            0 => default,
            d if d < 0 => usize::MAX,
            d => d as usize,
        }
    }

    /// [`ParseSettings::max_nodes`] as a bound: `usize::MAX` for no cap.
    pub fn node_cap(&self) -> usize {
        match self.max_nodes {
            0 => usize::MAX,
            n => n,
        }
    }

    /// [`ParseSettings::max_attributes`] as a bound: `usize::MAX` for no cap.
    pub fn attribute_cap(&self) -> usize {
        match self.max_attributes {
            0 => usize::MAX,
            n => n,
        }
    }

    /// An amortized poll of the interrupt, if there is one.
    pub fn poll(&self) -> Option<InterruptPoll<'a>> {
        self.interrupt.map(InterruptPoll::new)
    }

    /// Whether the interrupt has fired, polled now.
    pub fn is_interrupted(&self) -> bool {
        self.interrupt.is_some_and(|i| i.is_interrupted())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};

    #[test]
    fn depth_cap_follows_the_documented_rule() {
        let s = ParseSettings::new();
        assert_eq!(s.depth_cap(256, 2048, false), 256);
        assert_eq!(s.depth_cap(256, 2048, true), 2048);
        assert_eq!(s.with_max_depth(10).depth_cap(256, 2048, true), 10);
        assert_eq!(s.with_max_depth(-1).depth_cap(256, 2048, false), usize::MAX);
    }

    #[test]
    fn interrupt_is_seen() {
        let f = AtomicBool::new(false);
        let s = ParseSettings::new().with_interrupt(&f);
        assert!(!s.is_interrupted());
        f.store(true, Ordering::Relaxed);
        assert!(s.is_interrupted());
        assert!(s.poll().unwrap().check().is_err());
        assert!(ParseSettings::new().poll().is_none());
    }
}
