//! UTF-8 well-formed document parser. No DTD / HTML / XInclude / recovery (M1).

use rusty_xml_sax::{SaxAttr, SaxHandler, StopGate};
use rusty_xml_tree::{CompactString, Interrupt, InterruptPoll, NodeId, NodeKind, Walk, XmlDoc};
pub use rusty_xml_tree::{ParseSettings, PARSE_MAX_AMPLIFICATION_DEFAULT};

use rusty_xml_core::attr_dup::{WideSeen, ATTR_SCAN_MAX};

use crate::chvalid::{xml_is_char, xml_is_name_char, xml_is_name_start_char};
use rusty_xml_core::*;

const XML_NS: &str = "http://www.w3.org/XML/1998/namespace";
const XMLNS_NS: &str = "http://www.w3.org/2000/xmlns/";

/// Element nesting limit.
///
/// This was 64 because the parser recursed and the cap had to sit below the
/// stack limit -- about 1.4 KB per level in release and 22 KB in debug, so a
/// deeper document aborted the process instead of returning an error. The
/// content loop is iterative now and document depth costs no stack, so the cap
/// is a POLICY limit again rather than a crash guard.
///
/// 5000 is deliberately above libxml2's default of 256 (2048 under
/// `XML_PARSE_HUGE`; `xmllint` 2.15.3 fails at 257 and 2049 with "Excessive
/// depth in document") and beyond any real markup. `XML_PARSE_HUGE` raises it
/// to [`MAX_DEPTH_HUGE`], which is safe because no walk over a parsed tree
/// recurses per level of nesting.
const MAX_DEPTH: u32 = 5_000;

/// The ceiling `XML_PARSE_HUGE` raises the nesting limit to. Bounded rather
/// than unlimited so a hostile document cannot make the arena grow without end.
const MAX_DEPTH_HUGE: u32 = 1_000_000;

/// Attributes of one tag between two polls of the interrupt (#109).
const ATTR_POLL: usize = 256;

/// Input bytes of one token (a comment, a CDATA section, a text run, an
/// attribute value) read between two polls of an interrupt (#117).
const TOKEN_BLOCK: usize = 16 * 1024;

/// [`Parser::run_cap`] for these settings.
fn run_cap(s: &ParseSettings<'_>) -> usize {
    if s.interrupt.is_some() {
        TOKEN_BLOCK
    } else {
        usize::MAX
    }
}

const MAX_NAME: usize = 50_000;
const MAX_TEXT: usize = 10_000_000;

/// libxml2's `XML_MAX_AMPLIFICATION_DEFAULT`: by default, entity expansion
/// may produce at most five times the input consumed so far, once it has
/// passed [`XML_PARSER_ALLOWED_EXPANSION`].
pub const XML_MAX_AMPLIFICATION_DEFAULT: u32 = PARSE_MAX_AMPLIFICATION_DEFAULT;
/// libxml2's `XML_PARSER_ALLOWED_EXPANSION`: expansion below this many bytes
/// is never refused, whatever the ratio.
const XML_PARSER_ALLOWED_EXPANSION: u64 = 1_000_000;
/// libxml2's `XML_ENT_FIXED_COST`, charged on every entity reference so that
/// many short entities cost as much as a few long ones.
const XML_ENT_FIXED_COST: u64 = 20;
/// Entity nesting limit, for expansion and for re-parsing a replacement.
const MAX_ENTITY_DEPTH: u32 = 40;

/// The XML nesting cap: 5,000, or 1,000,000 under `XML_PARSE_HUGE`, unless the
/// settings set one (#71). The rule is the HTML parser's, shared through
/// [`ParseSettings::depth_cap`].
fn xml_depth_cap(s: &ParseSettings<'_>, options: i32) -> u32 {
    let cap = s.depth_cap(
        MAX_DEPTH as usize,
        MAX_DEPTH_HUGE as usize,
        (options & XML_PARSE_HUGE) != 0,
    );
    u32::try_from(cap).unwrap_or(u32::MAX)
}

/// The most nodes to reserve up front under [`ParseSettings::max_nodes`]: the
/// cap, and room for the token that passes it, so reaching it does not double
/// the arena.
fn node_reserve_cap(s: &ParseSettings<'_>) -> usize {
    s.node_cap().saturating_add(ATTR_POLL)
}

/// Is there anything to check between tokens?
fn watches(cfg: &ParseCfg<'_>) -> bool {
    cfg.sax_stop || cfg.settings.interrupt.is_some() || cfg.settings.max_nodes != 0
}

/// Is there an interrupt or a node cap? One flag, so an ordinary SAX parse
/// tests no more per token than it did before the cap.
fn counts(s: &ParseSettings<'_>) -> bool {
    s.interrupt.is_some() || s.max_nodes != 0
}

/// The attribute count at which a tag first takes the cold path,
/// [`Parser::attr_gate`]. The same for every tag, so it is worked out once per
/// parse; `usize::MAX` when there is nothing to check.
fn first_attr_gate(s: &ParseSettings<'_>) -> usize {
    if counts(s) {
        ATTR_POLL.min(s.attribute_cap())
    } else {
        s.attribute_cap()
    }
}

/// What a parse needs from its caller beyond the option bits.
#[derive(Clone, Copy, Default)]
struct ParseCfg<'a> {
    settings: ParseSettings<'a>,
    /// Poll the SAX handler's [`SaxHandler::stop_requested`].
    sax_stop: bool,
    /// Under `XML_PARSE_RECOVER`, where the fatal error that ended the parse
    /// goes, so `xml_ctxt_read_memory` can report it as `last_error` (#46).
    recovered: Option<&'a std::cell::Cell<Option<XmlError>>>,
}

/// The error a stopped parse reports.
fn user_stop_error(line: u32, col: u32) -> XmlError {
    XmlError::new(XML_ERR_USER_STOP, "Parser stopped", line, col)
}

/// libxml2's entity amplification accounting (`sizeentcopy`, `maxAmpl`,
/// `ent->expandedSize`), carried across push chunks.
#[derive(Clone, Default)]
struct Ampl {
    /// Bytes of entity expansion charged so far, with the fixed cost.
    expanded: u64,
    max_ampl: u32,
    /// Input bytes consumed before the current buffer (push parsing).
    consumed_base: u64,
    /// A sub-parser over an entity's replacement text: the reference that
    /// started it was charged for the whole expansion already.
    off: bool,
    /// `ent->expandedSize`: each entity's length plus, for every entity
    /// reference in it, that entity's expanded size and the fixed cost.
    sizes: std::collections::HashMap<String, u64>,
}

impl Ampl {
    fn new(max_ampl: u32) -> Self {
        Self {
            max_ampl: max_ampl.max(1),
            ..Self::default()
        }
    }

    fn sub() -> Self {
        Self {
            max_ampl: 1,
            off: true,
            ..Self::default()
        }
    }
}

/// Safe defaults: no network, no XXE.
pub fn default_parse_options() -> i32 {
    XML_PARSE_NONET | XML_PARSE_NO_XXE
}

/// `xmlInitParser` — no process-global ctor in Rust.
#[doc(alias = "xmlInitParser")]
pub fn xml_init_parser() {}

/// `xmlCleanupParser` — no-op.
#[doc(alias = "xmlCleanupParser")]
pub fn xml_cleanup_parser() {}

/// Parser context (`xmlParserCtxt`).
#[derive(Debug, Default)]
pub struct XmlParserCtxt {
    pub options: i32,
    pub last_error: Option<XmlError>,
    pub doc: Option<XmlDoc>,
}

/// `xmlNewParserCtxt`.
#[doc(alias = "xmlNewParserCtxt")]
pub fn xml_new_parser_ctxt() -> XmlParserCtxt {
    XmlParserCtxt {
        options: default_parse_options(),
        last_error: None,
        doc: None,
    }
}

/// `xmlCtxtUseOptions`.
#[doc(alias = "xmlCtxtUseOptions")]
pub fn xml_ctxt_use_options(ctxt: &mut XmlParserCtxt, options: i32) -> i32 {
    ctxt.options = options | XML_PARSE_NONET | XML_PARSE_NO_XXE;
    0
}

/// `xmlCtxtSetOptions`.
#[doc(alias = "xmlCtxtSetOptions")]
pub fn xml_ctxt_set_options(ctxt: &mut XmlParserCtxt, options: i32) -> i32 {
    xml_ctxt_use_options(ctxt, options)
}

/// `xmlCtxtGetOptions`.
#[doc(alias = "xmlCtxtGetOptions")]
pub fn xml_ctxt_get_options(ctxt: &XmlParserCtxt) -> i32 {
    ctxt.options
}

/// `xmlCtxtGetLastError`.
#[doc(alias = "xmlCtxtGetLastError")]
pub fn xml_ctxt_get_last_error(ctxt: &XmlParserCtxt) -> Option<&XmlError> {
    ctxt.last_error.as_ref()
}

/// `xmlCtxtGetDocument`.
#[doc(alias = "xmlCtxtGetDocument")]
pub fn xml_ctxt_get_document(ctxt: &XmlParserCtxt) -> Option<&XmlDoc> {
    ctxt.doc.as_ref()
}

/// `xmlReadMemory`.
#[doc(alias = "xmlReadMemory")]
pub fn xml_read_memory(
    buffer: &[u8],
    url: Option<&str>,
    encoding: Option<&str>,
    options: i32,
) -> Result<XmlDoc, XmlError> {
    let mut sink = rusty_xml_sax::NullSax;
    parse_doc(
        buffer,
        url,
        encoding,
        options,
        &mut sink,
        ParseCfg::default(),
    )
}

/// [`xml_read_memory`] with [`ParseSettings`]: the entity amplification
/// factor (`xmlCtxtSetMaxAmplification`), the nesting cap and an optional
/// interrupt. With an interrupt, the parse polls it every 256 tokens, every
/// 256 attributes inside a tag, and once more at the end. It fails with
/// `XML_ERR_USER_STOP` (111) once it fires; not interrupted, it returns
/// exactly what [`xml_read_memory`] returns.
pub fn xml_read_memory_with(
    buffer: &[u8],
    url: Option<&str>,
    encoding: Option<&str>,
    options: i32,
    settings: &ParseSettings<'_>,
) -> Result<XmlDoc, XmlError> {
    let mut sink = rusty_xml_sax::NullSax;
    let cfg = ParseCfg {
        settings: *settings,
        sax_stop: false,
        recovered: None,
    };
    parse_doc(buffer, url, encoding, options, &mut sink, cfg)
}

/// `xmlReadDoc`.
#[doc(alias = "xmlReadDoc")]
pub fn xml_read_doc(
    cur: &str,
    url: Option<&str>,
    encoding: Option<&str>,
    options: i32,
) -> Result<XmlDoc, XmlError> {
    xml_read_memory(cur.as_bytes(), url, encoding, options)
}

/// `xmlReadFile`.
#[doc(alias = "xmlReadFile")]
pub fn xml_read_file(
    filename: &str,
    encoding: Option<&str>,
    options: i32,
) -> Result<XmlDoc, XmlError> {
    let bytes = std::fs::read(filename)
        .map_err(|e| XmlError::new(XML_ERR_DOCUMENT_START, e.to_string(), 0, 0))?;
    xml_read_memory(&bytes, Some(filename), encoding, options)
}

/// `xmlCtxtReadMemory`.
#[doc(alias = "xmlCtxtReadMemory")]
pub fn xml_ctxt_read_memory(
    ctxt: &mut XmlParserCtxt,
    buffer: &[u8],
    url: Option<&str>,
    encoding: Option<&str>,
    options: i32,
) -> Result<XmlDoc, XmlError> {
    xml_ctxt_read_memory_with(ctxt, buffer, url, encoding, options, &ParseSettings::new())
}

/// [`xml_ctxt_read_memory`] with [`ParseSettings`].
pub fn xml_ctxt_read_memory_with(
    ctxt: &mut XmlParserCtxt,
    buffer: &[u8],
    url: Option<&str>,
    encoding: Option<&str>,
    options: i32,
    settings: &ParseSettings<'_>,
) -> Result<XmlDoc, XmlError> {
    let opts = if options != 0 { options } else { ctxt.options };
    let recovered = std::cell::Cell::new(None);
    let cfg = ParseCfg {
        settings: *settings,
        sax_stop: false,
        recovered: Some(&recovered),
    };
    let mut sink = rusty_xml_sax::NullSax;
    match parse_doc(buffer, url, encoding, opts, &mut sink, cfg) {
        Ok(doc) => {
            ctxt.doc = Some(doc.clone());
            // libxml2 records the error a recovering parse survived as the
            // last error; a clean parse leaves none.
            ctxt.last_error = recovered.take();
            Ok(doc)
        }
        Err(e) => {
            ctxt.last_error = Some(e.clone());
            Err(e)
        }
    }
}

/// Parse, delivering SAX events to `sax`.
///
/// The handler can end the parse from any callback by returning `true` from
/// [`SaxHandler::stop_requested`] (libxml2's `xmlStopParser`): no event but
/// `end_document` follows, and the parse fails with `XML_ERR_USER_STOP` (111)
/// unless an error came first.
pub fn xml_sax_parse_memory(
    buffer: &[u8],
    options: i32,
    sax: &mut dyn SaxHandler,
) -> Result<XmlDoc, XmlError> {
    xml_sax_parse_memory_with(buffer, options, sax, &ParseSettings::new())
}

/// [`xml_sax_parse_memory`] with [`ParseSettings`]: the amplification factor,
/// the nesting cap and an optional interrupt, polled as
/// [`xml_read_memory_with`] polls it.
pub fn xml_sax_parse_memory_with(
    buffer: &[u8],
    options: i32,
    sax: &mut dyn SaxHandler,
    settings: &ParseSettings<'_>,
) -> Result<XmlDoc, XmlError> {
    with_thread_pools(|pools| sax_parse(buffer, options, sax, settings, pools))
}

/// The SAX parse behind [`xml_sax_parse_memory_with`] and [`XmlSaxParser`].
fn sax_parse(
    buffer: &[u8],
    options: i32,
    sax: &mut dyn SaxHandler,
    settings: &ParseSettings<'_>,
    pools: &mut ParsePools,
) -> Result<XmlDoc, XmlError> {
    let mut gate = StopGate::new(sax);
    let cfg = ParseCfg {
        settings: *settings,
        sax_stop: true,
        recovered: None,
    };
    parse_doc_pooled(buffer, None, None, options, &mut gate, cfg, pools)
}

/// A SAX parser kept from one document to the next (#80).
///
/// A program reading many small documents -- the thousands of XML parts in a
/// DOCX, XLSX or PPTX package -- would otherwise grow the same buffers again
/// for each one. An `XmlSaxParser` keeps what a parse grew (the namespace
/// scope, the element stacks, the attribute and text buffers) and starts the
/// next parse from it. [`xml_sax_parse_memory`] does the same with buffers
/// kept per thread, up to 64 KiB; an `XmlSaxParser` keeps them all, and the
/// caller decides how long they live.
///
/// Only capacity is kept: the events, errors and returned document of each
/// parse are exactly those of [`xml_sax_parse_memory_with`], including after
/// a parse that failed or was stopped.
///
/// ```
/// use rusty_xml_parser::{default_parse_options, XmlSaxParser, XML_PARSE_NO_TREE};
/// use rusty_xml_sax::{SaxAttr, SaxHandler};
///
/// struct Count(usize);
/// impl SaxHandler for Count {
///     fn start_element_ns(&mut self, _: &str, _: Option<&str>, _: Option<&str>,
///                         _: &[(Option<String>, String)], _: &[SaxAttr], _: i32) {
///         self.0 += 1;
///     }
/// }
///
/// let mut parser = XmlSaxParser::new();
/// let mut count = Count(0);
/// let opts = default_parse_options() | XML_PARSE_NO_TREE;
/// for part in [&b"<a><b/></a>"[..], b"<c/>"] {
///     parser.parse_memory(part, opts, &mut count).unwrap();
/// }
/// assert_eq!(count.0, 3);
/// ```
#[derive(Default)]
pub struct XmlSaxParser {
    pools: ParsePools,
}

impl std::fmt::Debug for XmlSaxParser {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("XmlSaxParser").finish_non_exhaustive()
    }
}

impl XmlSaxParser {
    /// A parser with nothing grown yet.
    pub fn new() -> XmlSaxParser {
        XmlSaxParser::default()
    }

    /// [`xml_sax_parse_memory`], starting from the buffers earlier parses
    /// grew.
    pub fn parse_memory(
        &mut self,
        buffer: &[u8],
        options: i32,
        sax: &mut dyn SaxHandler,
    ) -> Result<XmlDoc, XmlError> {
        self.parse_memory_with(buffer, options, sax, &ParseSettings::new())
    }

    /// [`xml_sax_parse_memory_with`], starting from the buffers earlier
    /// parses grew.
    pub fn parse_memory_with(
        &mut self,
        buffer: &[u8],
        options: i32,
        sax: &mut dyn SaxHandler,
        settings: &ParseSettings<'_>,
    ) -> Result<XmlDoc, XmlError> {
        sax_parse(buffer, options, sax, settings, &mut self.pools)
    }
}

/// Push parser context (`xmlCreatePushParserCtxt`).
pub struct XmlPushParserCtxt {
    buf: Vec<u8>,
    options: i32,
    url: Option<String>,
    encoding: Option<String>,
    last_error: Option<XmlError>,
    /// Parser state between chunks. `None` until the prolog and the root's
    /// start tag have been seen, because until then there is nothing to resume.
    state: Option<PushState>,
    consumed: usize,
    /// Set when the document needs an encoding conversion or has a BOM. The
    /// streaming path works on raw bytes and cannot convert as it goes, so
    /// those documents are buffered whole, as they were before streaming.
    no_stream: bool,
    /// A fatal error (or [`xml_stop_parser`]) ended the parse. As in libxml2,
    /// where a fatal error sets `disableSAX` and `xmlParseChunk` returns
    /// `errNo` from then on, every later chunk reports the same error instead
    /// of parsing the leftover bytes as the start of a new document.
    stopped: bool,
    /// Under `XML_PARSE_RECOVER`, the tree built before a fatal error. Later
    /// chunks are discarded and the terminating chunk returns it, as a
    /// one-shot recovering parse of the same bytes does.
    recovered: Option<XmlDoc>,
    /// libxml2's `maxAmpl`, see [`xml_ctxt_set_max_amplification`].
    max_ampl: u32,
    /// The nesting cap, see [`xml_ctxt_set_max_depth`].
    max_depth: i32,
    /// See [`xml_ctxt_set_max_nodes`].
    max_nodes: usize,
    /// See [`xml_ctxt_set_max_attributes`].
    max_attributes: usize,
    /// How a streamed document's decoder was chosen, and its name, kept from
    /// when the stream started: the bytes that decided it are gone by the
    /// end (#84).
    stream_enc: (EncFrom, Option<&'static str>),
    /// Buffer length at the last attempt to parse the prolog.
    prolog_tried: usize,
    /// [`xml_ctxt_set_expected_length`], until the arena is reserved from it.
    length_hint: Option<rusty_xml_core::arena::LengthHint>,
}

impl XmlPushParserCtxt {
    /// The last error, if the most recent chunk failed to parse.
    pub fn last_error(&self) -> Option<&XmlError> {
        self.last_error.as_ref()
    }

    /// Bytes buffered but not yet parsed.
    ///
    /// Once streaming starts this is only the unparsed tail, not the document
    /// seen so far -- that is the whole point of the push parser.
    pub fn buffered(&self) -> usize {
        self.buf.len()
    }

    /// Total bytes parsed and released so far.
    pub fn consumed(&self) -> usize {
        self.consumed
    }
}

/// `xmlCreatePushParserCtxt`.
#[doc(alias = "xmlCreatePushParserCtxt")]
pub fn xml_create_push_parser_ctxt(
    chunk: &[u8],
    url: Option<&str>,
    encoding: Option<&str>,
    options: i32,
) -> XmlPushParserCtxt {
    XmlPushParserCtxt {
        buf: chunk.to_vec(),
        options: options | XML_PARSE_NONET | XML_PARSE_NO_XXE,
        url: url.map(str::to_string),
        encoding: encoding.map(str::to_string),
        last_error: None,
        state: None,
        consumed: 0,
        no_stream: false,
        stopped: false,
        recovered: None,
        max_ampl: XML_MAX_AMPLIFICATION_DEFAULT,
        max_depth: 0,
        max_nodes: 0,
        max_attributes: 0,
        stream_enc: (EncFrom::Declaration, None),
        prolog_tried: 0,
        length_hint: None,
    }
}

/// `xmlStopParser` for a push context: ends the parse between chunks. Every
/// later [`xml_parse_chunk`] returns the error that stopped it, which is
/// `XML_ERR_USER_STOP` unless a fatal error came first.
///
/// A SAX handler stops a [`xml_sax_parse_memory`] parse from inside a callback
/// with [`SaxHandler::stop_requested`] instead.
#[doc(alias = "xmlStopParser")]
pub fn xml_stop_parser(ctxt: &mut XmlPushParserCtxt) {
    if !ctxt.stopped {
        ctxt.stopped = true;
        ctxt.recovered = None;
        if ctxt.last_error.is_none() {
            ctxt.last_error = Some(user_stop_error(0, 0));
        }
    }
}

/// `xmlCtxtIsStopped`: whether the push parse has ended, by a fatal error or
/// by [`xml_stop_parser`], so that every later chunk fails.
#[doc(alias = "xmlCtxtIsStopped")]
pub fn xml_ctxt_is_stopped(ctxt: &XmlPushParserCtxt) -> bool {
    ctxt.stopped
}

/// Record a fatal push-parse error.
///
/// Without `XML_PARSE_RECOVER` the context stops and the error is returned,
/// now and for every later chunk. With it, the error is recorded in
/// `last_error` and `partial` -- the tree built before the error -- is what
/// the terminating chunk returns, exactly as a one-shot recovering parse of
/// the same bytes returns its partial tree as `Ok`.
fn push_fail(
    ctxt: &mut XmlPushParserCtxt,
    e: XmlError,
    partial: Option<XmlDoc>,
    terminate: bool,
) -> Result<Option<XmlDoc>, XmlError> {
    ctxt.last_error = Some(e.clone());
    ctxt.state = None;
    ctxt.buf = Vec::new();
    // A stop is never recovered from.
    if (ctxt.options & XML_PARSE_RECOVER) != 0 && e.code != XML_ERR_USER_STOP {
        if let Some(mut doc) = partial {
            // As in a one-shot recovering parse, the tree says it was cut
            // short (#46).
            record_fatal(&mut doc, &e);
            if terminate {
                return Ok(Some(doc));
            }
            ctxt.recovered = Some(doc);
            return Ok(None);
        }
    }
    ctxt.stopped = true;
    Err(e)
}

/// `xmlCtxtSetMaxAmplification` for a push context; see
/// [`ParseSettings::max_amplification`]. 0 is treated as 1.
#[doc(alias = "xmlCtxtSetMaxAmplification")]
pub fn xml_ctxt_set_max_amplification(ctxt: &mut XmlPushParserCtxt, max_ampl: u32) {
    ctxt.max_ampl = max_ampl.max(1);
}

/// The nesting cap for a push context, as [`ParseSettings::max_depth`] sets
/// it for the one-shot parse: `0` (the default) for 5,000, or 1,000,000 under
/// `XML_PARSE_HUGE`; a positive value for that cap; `-1` for none. Set it
/// before the first [`xml_parse_chunk`]; it applies from the next chunk (#92).
pub fn xml_ctxt_set_max_depth(ctxt: &mut XmlPushParserCtxt, max_depth: i32) {
    ctxt.max_depth = max_depth;
}

/// The most nodes a push parse may build, as [`ParseSettings::max_nodes`]
/// sets it for the one-shot parse; `0` (the default) for no cap. It applies
/// from the next chunk (#110).
pub fn xml_ctxt_set_max_nodes(ctxt: &mut XmlPushParserCtxt, max_nodes: usize) {
    ctxt.max_nodes = max_nodes;
}

/// The most attributes one tag of a push parse may have, as
/// [`ParseSettings::max_attributes`] sets it for the one-shot parse; `0` (the
/// default) for no cap. It applies from the next chunk (#110).
pub fn xml_ctxt_set_max_attributes(ctxt: &mut XmlPushParserCtxt, max_attributes: usize) {
    ctxt.max_attributes = max_attributes;
}

/// Tell a push context the length of the whole document in bytes, when the
/// caller knows it (a file's size, a response's length). Call it before the
/// first [`xml_parse_chunk`]. Not in libxml2; without it nothing changes.
///
/// Once 64 KiB have arrived, or the last chunk, the node arena is reserved
/// once for the whole document, from the markup in those bytes projected over
/// `len` (the one-shot parse's 3/2 nodes per `<` or `=`, at most one node per
/// 2 bytes), and shrunk to the tree when the parse ends. Without a length the
/// arena doubles as chunks arrive; on Windows each doubling holds the old and
/// the new arena at once (#75).
///
/// The length is trusted: the reservation is made before the bytes arrive.
/// Bound a length that comes from the peer as the body itself is bounded. A
/// reservation the allocator refuses is skipped. A document that needs an
/// encoding conversion is parsed whole at the end, sized as
/// [`xml_read_memory`] sizes it, and `XML_PARSE_NO_TREE` builds no arena.
pub fn xml_ctxt_set_expected_length(ctxt: &mut XmlPushParserCtxt, len: usize) {
    if (ctxt.options & XML_PARSE_NO_TREE) == 0 {
        ctxt.length_hint = Some(rusty_xml_core::arena::LengthHint::new(len, &ctxt.buf));
    }
}

/// `xmlParseChunk`. `terminate != 0` finishes the document.
#[doc(alias = "xmlParseChunk")]
pub fn xml_parse_chunk(
    ctxt: &mut XmlPushParserCtxt,
    chunk: &[u8],
    terminate: i32,
) -> Result<Option<XmlDoc>, XmlError> {
    parse_chunk(ctxt, chunk, terminate, None)
}

/// [`xml_parse_chunk`] that polls `interrupt` while it parses this chunk.
/// When it fires the chunk fails with `XML_ERR_USER_STOP` (111) and the
/// context stops, so later chunks report the same error.
pub fn xml_parse_chunk_interruptible(
    ctxt: &mut XmlPushParserCtxt,
    chunk: &[u8],
    terminate: i32,
    interrupt: &dyn Interrupt,
) -> Result<Option<XmlDoc>, XmlError> {
    parse_chunk(ctxt, chunk, terminate, Some(interrupt))
}

fn parse_chunk(
    ctxt: &mut XmlPushParserCtxt,
    chunk: &[u8],
    terminate: i32,
    interrupt: Option<&dyn Interrupt>,
) -> Result<Option<XmlDoc>, XmlError> {
    let cfg = ParseCfg {
        settings: {
            let mut s = ParseSettings::new()
                .with_max_amplification(ctxt.max_ampl)
                .with_max_depth(ctxt.max_depth)
                .with_max_nodes(ctxt.max_nodes)
                .with_max_attributes(ctxt.max_attributes);
            s.interrupt = interrupt;
            s
        },
        sax_stop: false,
        recovered: None,
    };
    if ctxt.stopped {
        return Err(ctxt
            .last_error
            .clone()
            .unwrap_or_else(|| user_stop_error(0, 0)));
    }
    // A chunk too small to reach a poll still sees an interrupt that fired.
    if interrupt.is_some_and(|i| i.is_interrupted()) {
        let e = XmlError::new(XML_ERR_USER_STOP, "Parser interrupted", 0, 0);
        return push_fail(ctxt, e, None, true);
    }
    let terminate = terminate != 0;
    if ctxt.recovered.is_some() {
        // A recovering parse already hit a fatal error; like the one-shot
        // parse, it keeps what came before and ignores the rest.
        if !terminate {
            return Ok(None);
        }
        return Ok(ctxt.recovered.take());
    }
    ctxt.buf.extend_from_slice(chunk);
    if let Some(h) = ctxt.length_hint.as_mut() {
        h.see(chunk);
    }
    let opts = ctxt.options;
    // The arena is reserved from the hint in this call; start it small.
    let hinted = ctxt
        .length_hint
        .as_ref()
        .is_some_and(|h| h.ready(terminate));

    // Phase 1 -- prolog. Nothing can stream until the root's start tag is in
    // hand, so buffer until it parses. The prolog is small, and re-parsing it
    // per chunk is cheap; the body, which is not small, is never re-parsed.
    // Until the root's start tag is in hand the whole buffer is re-parsed,
    // so a large internal subset fed in small chunks was quadratic: 1.5 MB in
    // 4 KB chunks took 2.0 s (#41). Waiting until the buffer has doubled
    // since the last attempt keeps the total linear and changes nothing else:
    // an error here is only ever reported by the terminating chunk.
    if ctxt.state.is_none()
        && !ctxt.no_stream
        && !terminate
        && ctxt.buf.len() < ctxt.prolog_tried.saturating_mul(2)
    {
        return Ok(None);
    }
    if ctxt.state.is_none() && !ctxt.no_stream {
        ctxt.prolog_tried = ctxt.buf.len();
        // Conversion is stateful and the streaming path hands raw bytes to the
        // parser, so anything that is not already plain UTF-8 is buffered.
        let from = EncFrom::of(&ctxt.buf, ctxt.encoding.as_deref(), ctxt.options);
        let encoding = ctxt.encoding.as_deref();
        match rusty_xml_core::decode_input(
            &ctxt.buf,
            encoding,
            from.sniffs_declaration(ctxt.options),
            None,
        ) {
            Ok((std::borrow::Cow::Borrowed(b), used)) if b.len() == ctxt.buf.len() => {
                ctxt.stream_enc = (from, used);
            }
            _ => {
                ctxt.no_stream = true;
            }
        }
    }
    if ctxt.state.is_none() && !ctxt.no_stream {
        let mut sink = rusty_xml_sax::NullSax;
        let started = {
            let mut p = fresh_parser(&ctxt.buf, opts, &mut sink, cfg, hinted);
            match p
                .parse_prolog()
                .and_then(|()| p.open_element(NodeId::DOCUMENT))
            {
                Ok(Some(root)) => {
                    let at = p.pos;
                    Some((p.suspend(vec![root], false), at))
                }
                // `<root/>`, or not enough input yet, or a real error. All three
                // are handled by parsing the buffer whole -- which for the empty
                // root is correct and for an error reports it at the right time.
                _ => None,
            }
        };
        match started {
            Some((st, at)) => {
                ctxt.state = Some(st);
                ctxt.buf.drain(..at);
                ctxt.consumed += at;
            }
            None => {
                if !terminate {
                    return Ok(None);
                }
                return finish_whole(ctxt, cfg);
            }
        }
    }

    if ctxt.no_stream {
        if !terminate {
            return Ok(None);
        }
        return finish_whole(ctxt, cfg);
    }

    // Phase 2 -- content, streamed. Parse as far as the buffer allows, then
    // release what was consumed: peak memory becomes the tree plus the
    // unparsed tail rather than the tree plus the whole document.
    let mut sink = rusty_xml_sax::NullSax;
    let mut st = ctxt.state.take().expect("state is present past the prolog");
    if hinted {
        let nodes = ctxt.length_hint.take().map_or(0, |h| h.nodes());
        st.doc
            .try_reserve_nodes_total(nodes.min(node_reserve_cap(&cfg.settings)));
    }
    let mut open = std::mem::take(&mut st.open);
    let was_closed = st.root_closed;
    let mut p = Parser::resume(&ctxt.buf, opts, &mut sink, st, ctxt.consumed, cfg);

    // Once the root has closed, everything left is epilogue; re-entering the
    // content loop would parse trailing whitespace as document content.
    let safe = if was_closed {
        0
    } else {
        match p.parse_content_inner(NodeId::DOCUMENT, &mut open, !terminate, true) {
            Ok(at) => at,
            Err(e) => {
                let partial = p.suspend(open, true).doc;
                return push_fail(ctxt, e, Some(partial), terminate);
            }
        }
    };
    let root_closed = was_closed || open.is_empty();

    if !terminate {
        let at = safe.min(ctxt.buf.len());
        ctxt.state = Some(p.suspend(open, root_closed));
        ctxt.buf.drain(..at);
        // Shrinking on every chunk made the next chunk's append copy the
        // whole unparsed tail, which is quadratic while one large construct
        // arrives in many chunks (#41). Release memory only once most of the
        // capacity is unused.
        if ctxt.buf.capacity() > 4 * ctxt.buf.len() + (64 << 10) {
            ctxt.buf.shrink_to_fit();
        }
        ctxt.consumed += at;
        return Ok(None);
    }

    if let Some(o) = open.last() {
        let (_, local) = Parser::split_qname(&o.qname).unwrap_or((None, &o.qname));
        let e = p.err(
            XML_ERR_TAG_NOT_FINISHED,
            format!("Premature end of data in tag {local}"),
        );
        let partial = p.suspend(open, true).doc;
        return push_fail(ctxt, e, Some(partial), true);
    }

    if let Err(e) = p.parse_epilog() {
        let partial = p.suspend(open, true).doc;
        return push_fail(ctxt, e, Some(partial), true);
    }
    let total = ctxt.consumed + ctxt.buf.len();
    let mut doc = p.suspend(open, true).doc;
    let mut poll = interrupt.map(InterruptPoll::new);
    let node_cap = cfg.settings.node_cap();
    if let Err(e) = apply_dtd_defaults(&mut doc, total, ctxt.options, node_cap, poll.as_mut()) {
        return push_fail(ctxt, e, None, true);
    }
    normalize_tokenized_attrs(&mut doc);
    let mut null = rusty_xml_sax::NullSax;
    settle_encoding(&mut doc, ctxt.stream_enc, &mut null);
    // As the one-shot parse does: the push result kept whatever capacity
    // its doubling reached, up to 2.5x its nodes (#70).
    rusty_xml_core::arena::finish(&mut doc);
    // Once more at the end, as the one-shot parse (#109).
    if interrupt.is_some_and(|i| i.is_interrupted()) {
        let e = XmlError::new(XML_ERR_USER_STOP, "Parser interrupted", 0, 0);
        return push_fail(ctxt, e, None, true);
    }
    ctxt.buf = Vec::new();
    ctxt.buf.shrink_to_fit();
    ctxt.last_error = None;
    Ok(Some(doc))
}

/// A parser over a whole buffer, configured exactly as `parse_utf8` does.
/// `hinted`: the caller reserves the node arena itself.
fn fresh_parser<'a>(
    input: &'a [u8],
    options: i32,
    sax: &'a mut dyn SaxHandler,
    cfg: ParseCfg<'a>,
    hinted: bool,
) -> Parser<'a> {
    Parser {
        input,
        src: None,
        pos: 0,
        line: 1,
        col: 1,
        options,
        old10: (options & XML_PARSE_OLD10) != 0,
        depth: 0,
        ns_stack: NsScope::default(),
        sax,
        doc: XmlDoc::with_node_capacity(
            Some("1.0"),
            if (options & XML_PARSE_NO_TREE) != 0 {
                // The document node only, as the one-shot parse (#80).
                1
            } else if hinted {
                4
            } else {
                rusty_xml_core::arena::xml_reserve(input)
                    .min(node_reserve_cap(&cfg.settings))
                    .max(4)
            },
        ),
        stack: Vec::new(),
        char_buf: String::new(),
        char_buf_from_reference: false,
        may_join: false,
        run_cap: run_cap(&cfg.settings),
        no_tree: (options & XML_PARSE_NO_TREE) != 0,
        recover: (options & XML_PARSE_RECOVER) != 0,
        ampl: Ampl::new(cfg.settings.max_amplification),
        ent_depth: 0,
        watch: watches(&cfg),
        counts: counts(&cfg.settings),
        first_gate: first_attr_gate(&cfg.settings),
        interrupt: cfg.settings.interrupt.map(InterruptPoll::new),
        interrupted: false,
        depth_cap: xml_depth_cap(&cfg.settings, options),
        node_cap: cfg.settings.node_cap(),
        attr_cap: cfg.settings.attribute_cap(),
        scan_hint: None,
        scratch_raw: None,
        scratch_sax: None,
        qname_pool: Vec::new(),
        raw_vals: Vec::new(),
        open_pool: Vec::new(),
        started: false,
    }
}

/// Parse the accumulated buffer as one whole document.
fn finish_whole(
    ctxt: &mut XmlPushParserCtxt,
    cfg: ParseCfg<'_>,
) -> Result<Option<XmlDoc>, XmlError> {
    match xml_read_memory_with(
        &ctxt.buf,
        ctxt.url.as_deref(),
        ctxt.encoding.as_deref(),
        ctxt.options,
        &cfg.settings,
    ) {
        Ok(doc) => {
            ctxt.buf = Vec::new();
            ctxt.buf.shrink_to_fit();
            ctxt.last_error = None;
            Ok(Some(doc))
        }
        Err(e) => {
            // finish_whole never sees XML_PARSE_RECOVER fail: a recovering
            // one-shot parse returns its partial tree as Ok.
            ctxt.last_error = Some(e.clone());
            ctxt.stopped = true;
            ctxt.buf = Vec::new();
            Err(e)
        }
    }
}

/// `xmlReadIO` — caller-supplied read callback, no network.
#[doc(alias = "xmlReadIO")]
pub fn xml_read_io<F>(
    mut read: F,
    url: Option<&str>,
    encoding: Option<&str>,
    options: i32,
) -> Result<XmlDoc, XmlError>
where
    F: FnMut(&mut [u8]) -> Result<usize, std::io::Error>,
{
    let mut buf = Vec::new();
    let mut tmp = [0u8; 4096];
    loop {
        let n = read(&mut tmp)
            .map_err(|e| XmlError::new(XML_ERR_DOCUMENT_START, e.to_string(), 0, 0))?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&tmp[..n]);
    }
    xml_read_memory(&buf, url, encoding, options)
}

/// `xmlCtxtReset`.
#[doc(alias = "xmlCtxtReset")]
pub fn xml_ctxt_reset(ctxt: &mut XmlParserCtxt) {
    ctxt.doc = None;
    ctxt.last_error = None;
}

/// The namespace declarations in scope: one frame per open element.
///
/// Lookup walked every frame from the innermost out, so an element whose
/// prefix (or default namespace) was declared far up, or nowhere, cost the
/// whole depth: 200,000 nested elements under `XML_PARSE_HUGE` took 9.8 s,
/// and the HUGE cap is 1,000,000 (#41). Lookup now walks only frames that
/// declare something, and once more than [`NS_WALK`] declarations are in
/// scope it switches to a prefix index, kept until they drop below half.
#[derive(Default)]
struct NsScope {
    /// One entry per element that declares something: its nesting level and
    /// its declarations, innermost last. An element that declares nothing
    /// pushes nothing: a frame per element was 4% of a SAX parse of
    /// namespace-heavy OOXML (#80).
    decls: Vec<(u32, Vec<(Option<String>, String)>)>,
    /// Elements open, the root at 1.
    level: u32,
    /// Declarations in scope.
    count: usize,
    /// Every declaration in scope as a packed prefix key and its position,
    /// innermost last, so a lookup compares one integer per declaration
    /// instead of calling `memcmp` on each prefix: OOXML parts bind 3 to 10
    /// prefixes, most of them one byte long (#80).
    keys: Vec<(PrefixKey, NsLoc)>,
    /// Emptied frames, and the emptied prefix and URI buffers of declarations
    /// that went out of scope, for the next element that declares something.
    /// A PPTX part binds 3 to 14 prefixes, a frame and two Strings each, and
    /// those were half the allocations a reused parse made (#80).
    spare_frames: Vec<Vec<(Option<String>, String)>>,
    spare_strs: Vec<String>,
    /// Prefix (`""` for the default namespace) to the positions of its
    /// declarations in scope, innermost last. Present only while `count` is
    /// large.
    index: Option<std::collections::HashMap<String, Vec<NsLoc>>>,
}

/// A prefix packed for comparison: its first 8 bytes and its length, with
/// `u16::MAX` for the default namespace. Prefixes of up to 8 bytes compare
/// exactly on the key; a longer one is confirmed against the stored prefix.
#[derive(Clone, Copy, PartialEq, Eq)]
struct PrefixKey {
    head: u64,
    len: u16,
}

impl PrefixKey {
    #[inline]
    fn of(prefix: Option<&str>) -> PrefixKey {
        match prefix {
            None => PrefixKey {
                head: 0,
                len: u16::MAX,
            },
            Some(p) => {
                let b = p.as_bytes();
                // Byte by byte: a runtime-length copy into a [u8; 8] was a
                // call to memcpy per lookup, and most prefixes are 1 to 3
                // bytes (#80).
                let mut head = 0u64;
                for (k, &c) in b.iter().take(8).enumerate() {
                    head |= u64::from(c) << (8 * k);
                }
                PrefixKey {
                    head,
                    len: u16::try_from(b.len()).unwrap_or(u16::MAX - 1),
                }
            }
        }
    }
}

/// Where a prefix's namespace was found: one of the two fixed bindings, or a
/// declaration in scope, by position. Plain indices, so an open element keeps
/// it for its end tag, across push chunks too, instead of looking the prefix
/// up again: three lookups per element were 14% of a SAX parse of OOXML
/// (#80). A position stays valid while the element is open, because the
/// declarations around it are popped only after it closes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NsLoc {
    Xml,
    Xmlns,
    At(u32, u32),
}

/// Declarations in scope beyond which lookup uses the prefix index.
const NS_WALK: usize = 32;

/// Buffers a parse grows that the next parse can start from (#80). Capacity
/// only: each is empty between parses.
#[derive(Default)]
struct ParsePools {
    ns: NsScope,
    stack: Vec<NodeId>,
    char_buf: String,
    /// Attribute value buffers, in slot order from the end: the next parse's
    /// first slot pops the buffer the first slot grew.
    raw_vals: Vec<String>,
    /// The raw attribute slots' storage, empty. A slot borrows the input, so
    /// it is kept as `'static` and converted in place, which keeps the
    /// allocation (#80).
    raw: Vec<RawAttr<'static>>,
    sax: Vec<SaxAttr>,
    qname_pool: Vec<CompactString>,
    open: Vec<OpenElem>,
}

impl ParsePools {
    /// Heap bytes the pools hold (#80).
    fn held_bytes(&self) -> usize {
        use std::mem::size_of;
        let opt = |s: &Option<String>| s.as_ref().map_or(0, String::capacity);
        let attrs: usize = self
            .sax
            .iter()
            .map(|a| a.local.capacity() + opt(&a.prefix) + opt(&a.uri) + a.value.capacity())
            .sum();
        let qnames: usize = self
            .qname_pool
            .iter()
            .map(|q| {
                if q.is_heap_allocated() {
                    q.capacity()
                } else {
                    0
                }
            })
            .sum();
        self.ns.held_bytes()
            + self.stack.capacity() * size_of::<NodeId>()
            + self.char_buf.capacity()
            + self.raw_vals.capacity() * size_of::<String>()
            + self.raw_vals.iter().map(String::capacity).sum::<usize>()
            + self.raw.capacity() * size_of::<RawAttr<'static>>()
            + self.sax.capacity() * size_of::<SaxAttr>()
            + attrs
            + self.qname_pool.capacity() * size_of::<CompactString>()
            + qnames
            + self.open.capacity() * size_of::<OpenElem>()
    }
}

impl NsScope {
    /// Heap bytes held with nothing in scope (#80).
    fn held_bytes(&self) -> usize {
        use std::mem::size_of;
        let frames: usize = self.spare_frames.iter().map(Vec::capacity).sum();
        self.decls.capacity() * size_of::<(u32, Vec<(Option<String>, String)>)>()
            + self.keys.capacity() * size_of::<(PrefixKey, NsLoc)>()
            + self.spare_frames.capacity() * size_of::<Vec<(Option<String>, String)>>()
            + frames * size_of::<(Option<String>, String)>()
            + self.spare_strs.capacity() * size_of::<String>()
            + self.spare_strs.iter().map(String::capacity).sum::<usize>()
    }

    /// An empty frame for an element's declarations (#80).
    fn spare_frame(&mut self) -> Vec<(Option<String>, String)> {
        self.spare_frames.pop().unwrap_or_default()
    }

    /// An empty buffer for a declaration's prefix or URI (#80).
    fn spare_str(&mut self) -> String {
        self.spare_strs.pop().unwrap_or_default()
    }

    /// Keep a frame that went out of scope, and its buffers, emptied.
    fn recycle(&mut self, mut frame: Vec<(Option<String>, String)>) {
        for (prefix, mut uri) in frame.drain(..) {
            if let Some(mut p) = prefix {
                p.clear();
                self.spare_strs.push(p);
            }
            uri.clear();
            self.spare_strs.push(uri);
        }
        self.spare_frames.push(frame);
    }

    /// Nothing in scope, capacity kept (#80).
    fn reset(&mut self) {
        while let Some((_, frame)) = self.decls.pop() {
            self.recycle(frame);
        }
        self.keys.clear();
        self.level = 0;
        self.count = 0;
        self.index = None;
    }

    /// An element that declares nothing: a level, and nothing to store.
    #[inline]
    fn enter(&mut self) {
        self.level += 1;
    }

    fn push(&mut self, frame: Vec<(Option<String>, String)>) {
        self.level += 1;
        if !frame.is_empty() {
            let di = self.decls.len() as u32;
            self.count += frame.len();
            for (k, (p, _)) in frame.iter().enumerate() {
                self.keys
                    .push((PrefixKey::of(p.as_deref()), NsLoc::At(di, k as u32)));
            }
            if let Some(ix) = self.index.as_mut() {
                for (k, (p, _)) in frame.iter().enumerate() {
                    ix.entry(p.clone().unwrap_or_default())
                        .or_default()
                        .push(NsLoc::At(di, k as u32));
                }
            }
            self.decls.push((self.level, frame));
        }
        if self.index.is_none() && self.count > NS_WALK {
            let mut ix: std::collections::HashMap<String, Vec<NsLoc>> =
                std::collections::HashMap::new();
            for (di, (_, f)) in self.decls.iter().enumerate() {
                for (k, (p, _)) in f.iter().enumerate() {
                    ix.entry(p.clone().unwrap_or_default())
                        .or_default()
                        .push(NsLoc::At(di as u32, k as u32));
                }
            }
            self.index = Some(ix);
        }
    }

    #[inline]
    fn pop(&mut self) {
        if self.decls.last().is_some_and(|(l, _)| *l == self.level) {
            self.pop_frame();
        }
        self.level = self.level.saturating_sub(1);
    }

    #[cold]
    #[inline(never)]
    fn pop_frame(&mut self) {
        {
            let (_, frame) = self.decls.pop().expect("the caller checked it");
            self.count -= frame.len();
            self.keys.truncate(self.keys.len() - frame.len());
            if let Some(ix) = self.index.as_mut() {
                for (p, _) in &frame {
                    if let Some(v) = ix.get_mut(p.as_deref().unwrap_or("")) {
                        v.pop();
                    }
                }
                if self.count < NS_WALK / 2 {
                    self.index = None;
                }
            }
            self.recycle(frame);
        }
    }

    /// The innermost open element's own declarations.
    fn last(&self) -> &[(Option<String>, String)] {
        match self.decls.last() {
            Some((l, f)) if *l == self.level => f,
            _ => &[],
        }
    }

    /// Where `prefix` is declared in scope (not the fixed `xml` and `xmlns`).
    fn locate(&self, prefix: Option<&str>) -> Option<NsLoc> {
        if let Some(ix) = &self.index {
            return ix.get(prefix.unwrap_or("")).and_then(|v| v.last()).copied();
        }
        let key = PrefixKey::of(prefix);
        for &(k, loc) in self.keys.iter().rev() {
            if k == key && (key.len <= 8 || key.len == u16::MAX || self.prefix_at(loc) == prefix) {
                return Some(loc);
            }
        }
        None
    }

    /// The prefix declared at a position.
    fn prefix_at(&self, loc: NsLoc) -> Option<&str> {
        match loc {
            NsLoc::At(d, k) => self.decls[d as usize].1[k as usize].0.as_deref(),
            NsLoc::Xml => Some("xml"),
            NsLoc::Xmlns => Some("xmlns"),
        }
    }

    /// The namespace at a location [`ns_locate`] returned.
    fn uri(&self, loc: NsLoc) -> &str {
        match loc {
            NsLoc::Xml => XML_NS,
            NsLoc::Xmlns => XMLNS_NS,
            NsLoc::At(d, k) => &self.decls[d as usize].1[k as usize].1,
        }
    }
}

/// Parser state that survives between push chunks.
///
/// Everything the parser needs to carry across a chunk boundary is owned data,
/// which is why streaming is possible at all: the descent lives in `open`, not
/// on the call stack.
struct PushState {
    doc: XmlDoc,
    ns_stack: NsScope,
    stack: Vec<NodeId>,
    open: Vec<OpenElem>,
    char_buf: String,
    char_buf_from_reference: bool,
    may_join: bool,
    line: u32,
    col: u32,
    depth: u32,
    /// Entity amplification so far; the ratio spans the whole document.
    ampl: Ampl,
    /// How far the construct the chunk stopped at was already scanned.
    scan_hint: Option<ScanHint>,
    /// The root's end tag has been consumed. Without this, a later chunk would
    /// re-enter the content loop with an empty stack and parse the document's
    /// trailing whitespace as content, adding a stray text node.
    root_closed: bool,
}

/// An element whose start tag has been consumed and whose end tag has not.
struct OpenElem {
    /// The QName exactly as written, for the end-tag comparison. Owned: a
    /// push parse carries open elements from one chunk's buffer to the next.
    /// Up to 24 bytes it is inline and costs no allocation (#69); a longer
    /// one reuses a buffer from [`Parser::qname_pool`].
    qname: CompactString,
    /// Length of the prefix when the QName splits as `prefix:local`.
    prefix_len: Option<usize>,
    /// Where the element's namespace was found when it opened (#80).
    uri_loc: Option<NsLoc>,
    elem: NodeId,
}

impl OpenElem {
    fn parts(&self) -> (Option<&str>, &str) {
        match self.prefix_len {
            Some(i) => (Some(&self.qname[..i]), &self.qname[i + 1..]),
            None => (None, &self.qname),
        }
    }
}

/// One attribute exactly as it was scanned, before namespaces are resolved.
struct RawAttr<'a> {
    qname: QName<'a>,
    value: String,
    value_off: usize,
}

/// Empty raw attribute storage, re-borrowed for another input. Collected in
/// place, so the allocation is kept; nothing is copied, as nothing is in it.
#[allow(
    clippy::unnecessary_filter_map,
    reason = "filter keeps the item type; the point is a new lifetime"
)]
fn relifetime<'b>(v: Vec<RawAttr<'_>>) -> Vec<RawAttr<'b>> {
    debug_assert!(v.is_empty());
    v.into_iter().filter_map(|_| None).collect()
}

/// A name read in place from the input, with its QName colon found by the
/// same scan.
#[derive(Clone, Copy)]
struct QName<'a> {
    s: &'a str,
    /// Byte index of the first colon.
    colon: Option<usize>,
    /// Exactly one colon, with text on both sides: `prefix:local`.
    split: bool,
}

impl<'a> QName<'a> {
    /// `(prefix, local)`. A colon that does not form a QName is an ordinary
    /// name character, and libxml2 treats the whole name as unprefixed.
    fn parts(&self) -> (Option<&'a str>, &'a str) {
        match self.prefix_len() {
            Some(i) => (Some(&self.s[..i]), &self.s[i + 1..]),
            None => (None, self.s),
        }
    }

    fn prefix_len(&self) -> Option<usize> {
        self.colon.filter(|_| self.split)
    }

    /// A colon that does not form a QName: "Failed to parse QName".
    fn malformed(&self) -> bool {
        self.colon.is_some() && !self.split
    }
}

/// Name-character classes, bit 0 NameStartChar, bit 1 NameChar and bit 2 the
/// colon. ASCII only: every other byte is 0, and takes the decoding path.
/// XML 1.0 5th edition and the older classes (`XML_PARSE_OLD10`) agree on
/// ASCII. One load replaces `xml_is_name_char`'s chain of range tests, which
/// was 7% of a SAX parse (#52).
static ASCII_NAME: [u8; 256] = ascii_name_table();

const fn ascii_name_table() -> [u8; 256] {
    let mut t = [0u8; 256];
    let mut c = 0;
    while c < 128 {
        let b = c as u8;
        let start = b.is_ascii_alphabetic() || b == b'_' || b == b':';
        let name = start || b.is_ascii_digit() || b == b'-' || b == b'.';
        t[c] = (start as u8) | ((name as u8) << 1) | (((b == b':') as u8) << 2);
        c += 1;
    }
    t
}

/// Move the text gathered in `buf` into a node's content. Short text is
/// copied into the inline representation and `buf` keeps its capacity for the
/// next run; long text hands its heap buffer over, as before (#62).
fn take_text(buf: &mut String) -> rusty_xml_tree::CompactString {
    const INLINE: usize = std::mem::size_of::<String>();
    if buf.len() <= INLINE {
        let c = rusty_xml_tree::CompactString::from(buf.as_str());
        buf.clear();
        c
    } else {
        rusty_xml_tree::CompactString::from(std::mem::take(buf))
    }
}

/// A namespace lookup that borrows the URI from the scope stack.
fn ns_lookup<'s>(ns: &'s NsScope, prefix: Option<&str>) -> Option<&'s str> {
    ns_locate(ns, prefix).map(|l| ns.uri(l))
}

/// [`ns_lookup`] that returns where the namespace was found, to be resolved
/// again with [`NsScope::uri`] without a second lookup.
fn ns_locate(ns: &NsScope, prefix: Option<&str>) -> Option<NsLoc> {
    match prefix {
        Some("xml") => Some(NsLoc::Xml),
        Some("xmlns") => Some(NsLoc::Xmlns),
        p => ns.locate(p),
    }
}

struct Parser<'a> {
    input: &'a [u8],
    /// `input` as text when the whole buffer is valid UTF-8, checked once up
    /// front: names and text runs are then sliced, not validated one by one
    /// (#52). `None` for push chunks, which fall back to per-slice checks.
    src: Option<&'a str>,
    pos: usize,
    line: u32,
    col: u32,
    options: i32,
    old10: bool,
    depth: u32,
    ns_stack: NsScope,
    sax: &'a mut dyn SaxHandler,
    doc: XmlDoc,
    stack: Vec<NodeId>,
    char_buf: String,
    // Optional so that putting a pool back is an inline test of an empty
    // slot, not an out-of-line drop of the empty Vec `take` left in it: three
    // of those per element were 2.7% of a SAX parse of OOXML (#80).
    scratch_raw: Option<Vec<RawAttr<'a>>>,
    scratch_sax: Option<Vec<SaxAttr>>,
    /// Spare attribute value buffers, from an earlier parse (#80).
    raw_vals: Vec<String>,
    /// The open-element stack's buffer, between parses (#80).
    open_pool: Vec<OpenElem>,
    /// Heap buffers of closed elements' long QNames, reused by the next
    /// element that opens with one (#69). At most one per nesting level.
    qname_pool: Vec<CompactString>,
    started: bool,
    no_tree: bool,
    recover: bool,
    /// Whether anything now in `char_buf` arrived by way of a character or
    /// entity reference. Referenced text is never ignorable whitespace, and
    /// the text itself cannot say so.
    char_buf_from_reference: bool,
    /// The next text may directly follow a text node: set after anything that
    /// ends one without markup (a reference, a CDATA section read as text).
    /// A hint that saves the ordinary text run looking at its sibling (#118).
    may_join: bool,
    /// The most bytes one run takes before the loop around it comes back to
    /// poll: [`TOKEN_BLOCK`] with an interrupt, no bound without (#117).
    run_cap: usize,
    /// Entity amplification accounting, as libxml2 keeps it.
    ampl: Ampl,
    /// How many entity replacements this parser is nested inside.
    ent_depth: u32,
    /// Poll [`Parser::poll`] at token boundaries: set only when there is an
    /// interrupt or a SAX handler that may stop, so the plain path pays one
    /// predictable branch per token.
    watch: bool,
    interrupt: Option<InterruptPoll<'a>>,
    /// The interrupt fired: fail even under `XML_PARSE_RECOVER`.
    interrupted: bool,
    /// The nesting cap from the settings and `XML_PARSE_HUGE` (#71).
    depth_cap: u32,
    /// See [`counts`].
    counts: bool,
    /// See [`first_attr_gate`].
    first_gate: usize,
    /// [`ParseSettings::max_nodes`], checked with the interrupt.
    node_cap: usize,
    /// [`ParseSettings::max_attributes`].
    attr_cap: usize,
    /// See [`ScanHint`].
    scan_hint: Option<ScanHint>,
}

/// Progress of [`Parser::incomplete_construct`] on the construct a push
/// chunk stopped at, carried to the next chunk, where that construct starts
/// the buffer. Without it each chunk rescanned the construct from its start,
/// so a 2 MB comment cost ten times more in 4 KB chunks than in 64 KB ones
/// (#41); libxml2 keeps `checkIndex` for the same reason.
#[derive(Clone, Copy)]
struct ScanHint {
    /// Bytes from the construct's start already scanned without finding
    /// its end.
    scanned: usize,
    /// Inside a start tag: the open attribute quote at `scanned`.
    quote: Option<u8>,
}

impl<'a> Parser<'a> {
    /// Report a namespace error without failing the parse.
    ///
    /// Namespace violations are not well-formedness errors. C logs them and
    /// carries on, and a caller that cares can read `doc.namespace_errors`.
    fn ns_error(&mut self, msg: &str) {
        self.sax.error(msg);
        self.doc.namespace_errors.push(msg.to_string());
    }

    fn err(&self, code: i32, msg: impl Into<String>) -> XmlError {
        XmlError::new(code, msg, self.line, self.col)
    }

    fn eof(&self) -> bool {
        self.pos >= self.input.len()
    }

    fn peek_byte(&self) -> Option<u8> {
        self.input.get(self.pos).copied()
    }

    fn starts_with(&self, s: &[u8]) -> bool {
        self.input[self.pos..].starts_with(s)
    }

    /// At `/>`: two byte tests. Through `starts_with` it was a call to
    /// memcmp after every attribute and start tag, 1% of a SAX parse of
    /// OOXML (#80); marking `starts_with` inline changed nothing.
    fn at_empty_tag_end(&self) -> bool {
        self.input.get(self.pos) == Some(&b'/') && self.input.get(self.pos + 1) == Some(&b'>')
    }

    fn bump_byte(&mut self) -> Option<u8> {
        let b = self.peek_byte()?;
        self.pos += 1;
        if b == b'\n' {
            self.line += 1;
            self.col = 1;
        } else {
            self.col += 1;
        }
        Some(b)
    }

    /// Next Unicode scalar with XML 1.0 §2.11 EOL: `\r\n` / `\r` → `\n`.
    fn peek_char(&self) -> Result<Option<char>, XmlError> {
        // One bounds-checked load covers the end test and the byte fetch; the
        // previous form did eof(), then re-sliced, then indexed.
        let Some(&b0) = self.input.get(self.pos) else {
            return Ok(None);
        };
        if b0 == b'\r' {
            return Ok(Some('\n'));
        }
        if b0 < 0x80 {
            return Ok(Some(b0 as char));
        }
        let rest = &self.input[self.pos..];
        // A UTF-8 scalar is at most 4 bytes, so the leading one is always complete
        // within the first 4. Validating only those keeps this O(1); validating the
        // whole tail made a parse O(n^2) in the document length.
        let head = &rest[..rest.len().min(4)];
        match std::str::from_utf8(head) {
            Ok(s) => Ok(s.chars().next()),
            // The leading scalar decoded; the error belongs to a later one, which
            // this call is not responsible for reporting.
            Err(e) if e.valid_up_to() > 0 => Ok(std::str::from_utf8(&head[..e.valid_up_to()])
                .ok()
                .and_then(|s| s.chars().next())),
            Err(_) => Err(XmlError::new(
                XML_ERR_INVALID_CHAR,
                "Invalid UTF-8",
                self.line,
                self.col,
            )),
        }
    }

    fn bump_char(&mut self) -> Result<Option<char>, XmlError> {
        // ASCII and CR are handled without a decode and without the second
        // peek_byte the CR test used to cost on every character.
        match self.input.get(self.pos) {
            None => return Ok(None),
            Some(b'\r') => {
                self.pos += 1;
                self.col += 1;
                if self.input.get(self.pos) == Some(&b'\n') {
                    self.pos += 1;
                    self.line += 1;
                    self.col = 1;
                }
                return Ok(Some('\n'));
            }
            Some(&b) if b < 0x80 => {
                self.pos += 1;
                if b == b'\n' {
                    self.line += 1;
                    self.col = 1;
                } else {
                    self.col += 1;
                }
                return Ok(Some(b as char));
            }
            _ => {}
        }
        let c = match self.peek_char()? {
            None => return Ok(None),
            Some(c) => c,
        };
        // Advance the whole scalar at once. The byte-at-a-time loop re-ran a
        // bounds-checked load and a newline test for every continuation byte,
        // none of which can be a newline.
        let n = c.len_utf8();
        self.pos += n;
        if c as u32 == 0x0A {
            self.line += 1;
            self.col = 1;
        } else {
            // The byte-at-a-time loop this replaces advanced col once per byte,
            // so keep col in bytes or error positions shift on non-ASCII lines.
            self.col += n as u32;
        }
        Ok(Some(c))
    }

    /// Consume required whitespace, reporting whether any was there.
    fn require_s(&mut self) -> bool {
        let before = self.pos;
        let _ = self.skip_s();
        self.pos > before
    }

    fn skip_s(&mut self) -> Result<(), XmlError> {
        // Every XML whitespace character is ASCII, so this never needs a decode.
        // The previous form decoded each one twice (peek, then bump).
        while let Some(b) = self.peek_byte() {
            if b >= 0x80 || !crate::chvalid::xml_is_blank(b as u32) {
                break;
            }
            self.bump_byte();
        }
        Ok(())
    }

    fn expect_byte(&mut self, b: u8, code: i32, msg: &str) -> Result<(), XmlError> {
        if self.peek_byte() != Some(b) {
            return Err(self.err(code, msg));
        }
        self.bump_byte();
        Ok(())
    }

    /// Scan a Name in place: its span, the byte index of its first colon,
    /// and whether it has more than one. ASCII runs go through one table
    /// load per byte; anything else takes the decoding path.
    fn scan_name(&mut self) -> Result<(usize, usize, Option<usize>, bool), XmlError> {
        let input = self.input;
        let start = self.pos;
        let max = if (self.options & XML_PARSE_HUGE) != 0 {
            usize::MAX
        } else {
            MAX_NAME
        };
        let mut colon = None;
        let mut many = false;
        match input.get(start) {
            Some(&b) if b < 0x80 => {
                if ASCII_NAME[b as usize] & 1 == 0 {
                    return Err(self.err(XML_ERR_NAME_REQUIRED, "Name expected"));
                }
                if b == b':' {
                    colon = Some(0);
                }
                self.pos += 1;
                self.col += 1;
            }
            _ => {
                let c = self
                    .peek_char()?
                    .ok_or_else(|| self.err(XML_ERR_NAME_REQUIRED, "Name expected"))?;
                if !xml_is_name_start_char(c as u32, self.old10) {
                    return Err(self.err(XML_ERR_NAME_REQUIRED, "Name expected"));
                }
                self.bump_char()?;
            }
        }
        loop {
            let i = self.pos;
            // The ASCII run: a slice walk, so no per-byte bounds check, and
            // the length limit settled once after it rather than tested per
            // byte. Both were 25% of name scanning on OOXML (#80).
            let run = &input[i..];
            // Colons are counted in the walk without a branch; where the
            // first one is, only for a name that has one. Tracking its
            // position inside the walk, or finding the second with
            // `contains` (a call to memchr), cost more than the walk (#80).
            let mut n = 0;
            let mut colons = 0usize;
            for &b in run {
                let class = ASCII_NAME[usize::from(b)];
                if class & 2 == 0 {
                    break;
                }
                colons += usize::from(class >> 2);
                n += 1;
            }
            if colons > 0 {
                if colon.is_some() || colons > 1 {
                    many = true;
                }
                if colon.is_none() {
                    let k = run[..n].iter().position(|&b| b == b':').unwrap_or(0);
                    colon = Some(i + k - start);
                }
            }
            if i + n - start > max {
                // Where the per-byte test used to stop: the first byte past
                // the limit.
                let at = start + max;
                self.col += (at - i) as u32;
                self.pos = at;
                return Err(self.err(XML_ERR_NAME_REQUIRED, "Name too long"));
            }
            let i = i + n;
            self.col += n as u32;
            self.pos = i;
            match input.get(i) {
                Some(&b) if b >= 0x80 => {
                    let Some(c) = self.peek_char()? else { break };
                    if !xml_is_name_char(c as u32, self.old10) {
                        break;
                    }
                    if self.pos - start >= max {
                        return Err(self.err(XML_ERR_NAME_REQUIRED, "Name too long"));
                    }
                    self.bump_char()?;
                }
                _ => break,
            }
        }
        Ok((start, self.pos, colon, many))
    }

    fn parse_name_span(&mut self) -> Result<(usize, usize), XmlError> {
        let (a, b, _, _) = self.scan_name()?;
        Ok((a, b))
    }

    /// The text of `input[a..b]`: sliced from the validated buffer when there
    /// is one, else validated here.
    fn slice_str(&self, a: usize, b: usize) -> Option<&'a str> {
        let input: &'a [u8] = self.input;
        match self.src {
            Some(src) => src.get(a..b),
            None => std::str::from_utf8(&input[a..b]).ok(),
        }
    }

    /// A Name read in place, with its QName split already known.
    fn parse_qname(&mut self) -> Result<QName<'a>, XmlError> {
        let (a, b, colon, many) = self.scan_name()?;
        let s = self
            .slice_str(a, b)
            .ok_or_else(|| self.err(XML_ERR_INVALID_CHAR, "Invalid UTF-8"))?;
        let split = matches!(colon, Some(i) if !many && i > 0 && i + 1 < s.len());
        Ok(QName { s, colon, split })
    }

    /// The owning form, for names that are kept (DTD declarations, PI
    /// targets).
    fn parse_name(&mut self) -> Result<String, XmlError> {
        Ok(self.parse_qname()?.s.to_string())
    }

    fn split_qname(name: &str) -> Result<(Option<&str>, &str), XmlError> {
        let mut parts = name.split(':');
        let a = parts.next().unwrap();
        match parts.next() {
            None => Ok((None, a)),
            Some(b) => {
                // A colon that does not form a QName is not a prefix marker --
                // it is just a colon, and the colon is a perfectly ordinary
                // XML 1.0 name character. `:`, `:x`, `x:` and `a.-:x` are all
                // legal Names; we were rejecting the documents that use them,
                // and the suite has whole tests of exactly that shape.
                //
                // libxml2 does the same: it reports the namespace problem and
                // treats the whole thing as an unprefixed name.
                if parts.next().is_some() || a.is_empty() || b.is_empty() {
                    return Ok((None, name));
                }
                Ok((Some(a), b))
            }
        }
    }

    fn uri_has_scheme(uri: &str) -> bool {
        let bytes = uri.as_bytes();
        if bytes.is_empty() {
            return false;
        }
        if !bytes[0].is_ascii_alphabetic() {
            return false;
        }
        let mut i = 1;
        while i < bytes.len() {
            let b = bytes[i];
            if b == b':' {
                return true;
            }
            if b.is_ascii_alphanumeric() || b == b'+' || b == b'-' || b == b'.' {
                i += 1;
            } else {
                return false;
            }
        }
        false
    }

    fn flush_chars(&mut self, parent: Option<NodeId>) -> Result<(), XmlError> {
        if self.char_buf.is_empty() {
            return Ok(());
        }
        self.flush_run(parent, false)
    }

    /// The pending text, as one `characters` call and in the tree.
    /// `before_reference`: a reference follows it directly.
    fn flush_run(
        &mut self,
        parent: Option<NodeId>,
        before_reference: bool,
    ) -> Result<(), XmlError> {
        if self.char_buf.is_empty() {
            return Ok(());
        }
        if self.char_buf.len() > MAX_TEXT && (self.options & XML_PARSE_HUGE) == 0 {
            return Err(self.err(XML_ERR_INVALID_CHAR, "Text too long"));
        }
        let skip_blank = (self.options & XML_PARSE_NOBLANKS) != 0
            && self
                .char_buf
                .chars()
                .all(|c| crate::chvalid::xml_is_blank(c as u32));
        if !skip_blank {
            self.sax.characters(&self.char_buf);
        }
        if let Some(p) = parent.filter(|_| !self.no_tree) {
            if self.may_join || skip_blank {
                let keep = !skip_blank || before_reference || self.char_buf_from_reference;
                self.join_text(p, keep)?;
            } else {
                // Moved, not copied: the buffer is cleared immediately after,
                // so the clone was a pure allocation plus memcpy per text node.
                let text = take_text(&mut self.char_buf);
                self.new_text(p, text);
            }
        }
        self.char_buf.clear();
        self.char_buf_from_reference = false;
        Ok(())
    }

    /// A text node of its own, at the end of `parent`.
    #[inline(always)]
    fn new_text(&mut self, parent: NodeId, text: rusty_xml_tree::CompactString) {
        let t = self.doc.alloc_unnamed(NodeKind::Text);
        self.doc.node_mut(t).content = text;
        self.doc.xml_add_child(parent, t);
        if self.char_buf_from_reference {
            self.doc.reference_text.insert(t);
        }
    }

    /// `char_buf` into the tree where it may follow a text node, which it then
    /// extends: adjacent character data is one node, as `xmlSAX2Text` has it,
    /// and the text limit is on the whole of it (#118).
    ///
    /// Without `keep` it is a blank run that `XML_PARSE_NOBLANKS` drops as
    /// indentation, unless it turns out to extend other text. Blanks that came
    /// by a reference or stand before one are kept: `&amp; &amp;` is `& &`.
    #[cold]
    #[inline(never)]
    fn join_text(&mut self, parent: NodeId, keep: bool) -> Result<(), XmlError> {
        self.may_join = false;
        let last = self
            .doc
            .last_child(parent)
            .filter(|&l| self.doc.kind(l) == NodeKind::Text);
        let Some(last) = last else {
            if keep {
                let text = take_text(&mut self.char_buf);
                self.new_text(parent, text);
            }
            return Ok(());
        };
        let len = self.doc.node(last).content.len() + self.char_buf.len();
        if len > MAX_TEXT && (self.options & XML_PARSE_HUGE) == 0 {
            return Err(self.err(XML_ERR_INVALID_CHAR, "Text too long"));
        }
        self.doc.node_mut(last).content.push_str(&self.char_buf);
        if self.char_buf_from_reference {
            self.doc.reference_text.insert(last);
        }
        Ok(())
    }

    /// The position at which a loop inside one token polls next; never without
    /// an interrupt.
    #[inline]
    fn next_poll(&self) -> usize {
        self.pos.saturating_add(self.run_cap)
    }

    /// Take the characters at the cursor into `out`, up to `stop` (an ASCII
    /// byte) or the end of input. Plain ASCII is taken a run at once; a line
    /// end, a control or a non-ASCII character is read on its own and checked,
    /// `bad` being the error for one XML does not allow. A `stop` inside a run is
    /// taken with it unless `second`, its next byte in the closer, follows. Polls at `next`,
    /// which it moves on.
    fn take_chars(
        &mut self,
        stop: u8,
        second: u8,
        next: &mut usize,
        bad: &str,
        out: &mut String,
    ) -> Result<(), XmlError> {
        while let Some(&b) = self.input.get(self.pos) {
            // First, so that a body of nothing but `stop` bytes polls too.
            if self.pos >= *next {
                self.poll_now()?;
                *next = self.next_poll();
            }
            if b == stop {
                break;
            }
            if b == 0x09 || (0x20..0x80).contains(&b) {
                let start = self.pos;
                let input = &self.input[..self.input.len().min(*next)];
                let mut i = start + 1;
                while i < input.len() {
                    let b = input[i];
                    if b == stop {
                        // Alone, it is a character like any other.
                        if input.get(i + 1).is_none_or(|&c| c == second) {
                            break;
                        }
                    } else if !(b == 0x09 || (0x20..0x80).contains(&b)) {
                        break;
                    }
                    i += 1;
                }
                // Every byte in the run is ASCII and a legal XML character.
                if let Some(run) = self.slice_str(start, i) {
                    if out.is_empty() {
                        // Most bodies are one run, so this is the exact size.
                        out.reserve_exact(i - start);
                    }
                    out.push_str(run);
                    self.col += (i - start) as u32;
                    self.pos = i;
                    continue;
                }
            }
            let Some(c) = self.bump_char()? else { break };
            if !xml_is_char(c as u32) {
                return Err(self.err(XML_ERR_INVALID_CHAR, bad));
            }
            out.push(c);
        }
        Ok(())
    }

    /// The `stop` byte of [`Parser::take_chars`], where it closes nothing.
    fn take_stop(&mut self, out: &mut String) {
        if let Some(b) = self.bump_byte() {
            out.push(char::from(b));
        }
    }

    fn parse_comment(&mut self, parent: Option<NodeId>) -> Result<(), XmlError> {
        // called after seeing "<!--"
        let mut body = String::new();
        let mut next = self.next_poll();
        loop {
            self.take_chars(b'-', b'-', &mut next, "Invalid character", &mut body)?;
            if self.starts_with(b"-->") {
                self.pos += 3;
                self.col += 3;
                break;
            }
            if self.eof() {
                return Err(self.err(XML_ERR_COMMENT_NOT_FINISHED, "Comment not finished"));
            }
            if self.starts_with(b"--") {
                return Err(self.err(XML_ERR_HYPHEN_IN_COMMENT, "Double hyphen in comment"));
            }
            self.take_stop(&mut body);
        }
        self.sax.comment(&body);
        if let Some(p) = parent.filter(|_| !self.no_tree) {
            let n = self.doc.alloc_unnamed(NodeKind::Comment);
            self.doc.node_mut(n).content = body.into();
            self.doc.xml_add_child(p, n);
        }
        Ok(())
    }

    fn parse_pi(&mut self, parent: Option<NodeId>, xml_decl_ok: bool) -> Result<bool, XmlError> {
        // called after seeing "<?"
        let target = self.parse_name()?;
        if target.eq_ignore_ascii_case("xml") {
            if xml_decl_ok {
                return self.parse_xml_decl_rest().map(|_| true);
            }
            return Err(self.err(XML_ERR_RESERVED_XML_NAME, "Reserved PI target xml"));
        }
        // Namespaces in XML reserves the colon for QNames, so a PI target
        // should be an NCName -- but C reports this and carries on, and
        // rejecting a document libxml2 accepts is a worse trade than the three
        // conformance cases it would win.
        if target.contains(':') {
            let msg = format!("colons are forbidden from PI names '{target}'");
            self.ns_error(&msg);
        }
        let data = if matches!(self.peek_byte(), Some(b) if b < 0x80 && crate::chvalid::xml_is_blank(b as u32))
        {
            self.skip_s()?;
            let mut d = String::new();
            let mut next = self.next_poll();
            loop {
                // The character rule applies inside a PI too. A form feed in
                // one was accepted; C stops at it.
                self.take_chars(b'?', b'>', &mut next, "Invalid character in PI", &mut d)?;
                if self.starts_with(b"?>") {
                    self.pos += 2;
                    self.col += 2;
                    break;
                }
                if self.eof() {
                    return Err(self.err(XML_ERR_PI_NOT_FINISHED, "PI not finished"));
                }
                self.take_stop(&mut d);
            }
            Some(d)
        } else {
            if !self.starts_with(b"?>") {
                return Err(self.err(XML_ERR_PI_NOT_FINISHED, "PI not finished"));
            }
            self.pos += 2;
            self.col += 2;
            None
        };
        self.sax.processing_instruction(&target, data.as_deref());
        if let Some(p) = parent.filter(|_| !self.no_tree) {
            let n = self.doc.alloc(NodeKind::Pi, target);
            self.doc.node_mut(n).content = data.unwrap_or_default().into();
            self.doc.xml_add_child(p, n);
        }
        Ok(false)
    }

    fn parse_xml_decl_rest(&mut self) -> Result<(), XmlError> {
        self.skip_s()?;
        // version
        if !self.starts_with(b"version") {
            return Err(self.err(
                XML_ERR_XMLDECL_NOT_FINISHED,
                "XML declaration version required",
            ));
        }
        self.pos += 7;
        self.col += 7;
        self.skip_s()?;
        self.expect_byte(b'=', XML_ERR_EQUAL_REQUIRED, "'=' required")?;
        self.skip_s()?;
        let ver = self.parse_quoted_ascii()?;
        // VersionNum ::= '1.' [0-9]+ in 1.0 5th ed; libxml2 accepts the older
        // [a-zA-Z0-9_.:-]+ form. Either way `1.0?` is not one.
        if ver.is_empty()
            || !ver
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | ':' | '-'))
        {
            return Err(self.err(XML_ERR_XMLDECL_NOT_FINISHED, "Invalid XML version value"));
        }
        if self.doc.version != *ver {
            self.doc.version = ver.into_owned();
        }
        // S is required between the version info and whatever follows it;
        // `version="1.0"encoding="UTF-8"` was accepted.
        let had_s = self.require_s();
        if self.starts_with(b"encoding") {
            if !had_s {
                return Err(self.err(XML_ERR_SPACE_REQUIRED, "Blank needed here"));
            }
            self.pos += 8;
            self.col += 8;
            self.skip_s()?;
            self.expect_byte(b'=', XML_ERR_EQUAL_REQUIRED, "'=' required")?;
            self.skip_s()?;
            let enc = self.parse_quoted_ascii()?;
            // EncName ::= [A-Za-z] ([A-Za-z0-9._] | '-')*
            // Any string at all was accepted, including "_UTF-8" and "".
            let mut cs = enc.chars();
            let ok = cs.next().is_some_and(|c| c.is_ascii_alphabetic())
                && cs.all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'));
            if !ok {
                return Err(self.err(XML_ERR_ENCODING_NAME, "Invalid XML encoding name"));
            }
            self.doc.encoding = Some(enc.into_owned());
            self.skip_s()?;
        }
        if self.starts_with(b"standalone") {
            if !had_s {
                return Err(self.err(XML_ERR_SPACE_REQUIRED, "Blank needed here"));
            }
            self.pos += 10;
            self.col += 10;
            self.skip_s()?;
            self.expect_byte(b'=', XML_ERR_EQUAL_REQUIRED, "'=' required")?;
            self.skip_s()?;
            let st = self.parse_quoted_ascii()?;
            self.doc.standalone = match &*st {
                "yes" => Some(true),
                "no" => Some(false),
                _ => {
                    return Err(
                        self.err(XML_ERR_XMLDECL_NOT_FINISHED, "standalone must be yes or no")
                    )
                }
            };
            self.skip_s()?;
        }
        if !self.starts_with(b"?>") {
            return Err(self.err(XML_ERR_XMLDECL_NOT_FINISHED, "XML declaration not finished"));
        }
        self.pos += 2;
        self.col += 2;
        Ok(())
    }

    /// [`Self::parse_quoted`], borrowing the input when the literal is
    /// printable ASCII, as an XML declaration's values are: copying the
    /// version, encoding and standalone values was three allocations per parse
    /// (#80). Anything else takes the general path.
    fn parse_quoted_ascii(&mut self) -> Result<std::borrow::Cow<'a, str>, XmlError> {
        let input = self.input;
        if let Some(&q) = input.get(self.pos) {
            if q == b'"' || q == b'\'' {
                let start = self.pos + 1;
                let mut i = start;
                while i < input.len() && input[i] != q && (0x20..0x7f).contains(&input[i]) {
                    i += 1;
                }
                if input.get(i) == Some(&q) {
                    if let Ok(v) = std::str::from_utf8(&input[start..i]) {
                        // Printable ASCII: one column per byte, no line break.
                        self.col += (i + 1 - self.pos) as u32;
                        self.pos = i + 1;
                        return Ok(std::borrow::Cow::Borrowed(v));
                    }
                }
            }
        }
        self.parse_quoted().map(std::borrow::Cow::Owned)
    }

    fn parse_quoted(&mut self) -> Result<String, XmlError> {
        let q = self
            .peek_byte()
            .ok_or_else(|| self.err(XML_ERR_LITERAL_NOT_FINISHED, "Quote expected"))?;
        if q != b'\'' && q != b'"' {
            return Err(self.err(XML_ERR_LITERAL_NOT_FINISHED, "Quote expected"));
        }
        self.bump_byte();
        let mut s = String::new();
        loop {
            let c = self
                .bump_char()?
                .ok_or_else(|| self.err(XML_ERR_LITERAL_NOT_FINISHED, "Unterminated literal"))?;
            if c as u8 == q && c.is_ascii() {
                break;
            }
            // The shared literal reader: ATTLIST defaults, entity values,
            // system and public identifiers, and the XML declaration all come
            // through here, and none of them validated. A control byte in an
            // ATTLIST default was injected into every element that took the
            // default and written back as U+FFFD; C says "invalid character in
            // entity value" and stops.
            if !xml_is_char(c as u32) {
                return Err(self.err(XML_ERR_INVALID_CHAR, "invalid character in literal"));
            }
            s.push(c);
        }
        Ok(s)
    }

    fn parse_cdata(&mut self, parent: Option<NodeId>) -> Result<(), XmlError> {
        // after "<![CDATA["
        let mut body = String::new();
        let mut next = self.next_poll();
        loop {
            // CDATA is unparsed, not unchecked: the character rule still
            // applies inside it.
            self.take_chars(
                b']',
                b']',
                &mut next,
                "invalid character in CDATA",
                &mut body,
            )?;
            if self.starts_with(b"]]>") {
                self.pos += 3;
                self.col += 3;
                break;
            }
            if self.eof() {
                return Err(self.err(XML_ERR_CDATA_NOT_FINISHED, "CDATA not finished"));
            }
            self.take_stop(&mut body);
        }
        if (self.options & XML_PARSE_NOCDATA) != 0 {
            self.sax.characters(&body);
            if let Some(p) = parent.filter(|_| !self.no_tree) {
                // Text like any other, so it joins the text around it.
                self.char_buf = body;
                self.join_text(p, true)?;
                self.char_buf.clear();
                self.may_join = true;
            }
        } else {
            self.sax.cdata_block(&body);
            if let Some(p) = parent.filter(|_| !self.no_tree) {
                let t = self.doc.alloc_unnamed(NodeKind::CData);
                self.doc.node_mut(t).content = body.into();
                self.doc.xml_add_child(p, t);
            }
        }
        Ok(())
    }

    /// Poll the SAX handler's stop request and the interrupt. Only called when
    /// `watch` is set, so the plain path never pays for it.
    #[cold]
    #[inline(never)]
    fn poll(&mut self) -> Result<(), XmlError> {
        if self.sax.stop_requested() {
            return Err(self.err(XML_ERR_USER_STOP, "Parser stopped"));
        }
        if !self.counts {
            return Ok(());
        }
        if self.doc.len() > self.node_cap {
            return Err(self.err(XML_ERR_RESOURCE_LIMIT, too_many_nodes(self.node_cap)));
        }
        if let Some(p) = self.interrupt.as_mut() {
            if p.tick().is_err() {
                self.interrupted = true;
                return Err(self.err(XML_ERR_USER_STOP, "Parser interrupted"));
            }
        }
        Ok(())
    }

    /// Poll the interrupt whatever the tick count: inside a tag, where one
    /// token can be the whole input (#109).
    #[cold]
    #[inline(never)]
    fn poll_now(&mut self) -> Result<(), XmlError> {
        if self.interrupt.as_ref().is_some_and(|p| p.check().is_err()) {
            self.interrupted = true;
            return Err(self.err(XML_ERR_USER_STOP, "Parser interrupted"));
        }
        Ok(())
    }

    /// `n` attributes of this tag are read and there is another.
    #[cold]
    #[inline(never)]
    fn attr_gate(&mut self, n: usize) -> Result<usize, XmlError> {
        if n >= self.attr_cap {
            return Err(self.err(XML_ERR_RESOURCE_LIMIT, too_many_attributes(self.attr_cap)));
        }
        if !self.no_tree && self.doc.len().saturating_add(n) > self.node_cap {
            return Err(self.err(XML_ERR_RESOURCE_LIMIT, too_many_nodes(self.node_cap)));
        }
        self.poll_now()?;
        Ok(if self.counts {
            self.attr_cap.min(n + ATTR_POLL)
        } else {
            self.attr_cap
        })
    }

    fn ampl_error(&self) -> XmlError {
        self.err(
            XML_ERR_RESOURCE_LIMIT,
            "Maximum entity amplification factor exceeded, see xmlCtxtSetMaxAmplification.",
        )
    }

    /// libxml2's `xmlParserEntityCheck` for a reference to the declared
    /// entity `name` in content or in an attribute value: add the entity's
    /// expanded size and the fixed cost to the running total, and fail once
    /// the total passes 1,000,000 bytes and exceeds `maxAmpl` times the input
    /// consumed so far.
    ///
    /// The old budget charged only references found INSIDE a replacement, so
    /// one large entity referenced many times at top level cost nothing:
    /// 300 KB of input expanded to 100 MB (#32).
    fn charge_entity(&mut self, name: &str) -> Result<(), XmlError> {
        if self.ampl.off {
            return Ok(());
        }
        let mut stack = Vec::new();
        let size = self.entity_size(name, &mut stack)?;
        let a = &mut self.ampl;
        a.expanded = a
            .expanded
            .saturating_add(size)
            .saturating_add(XML_ENT_FIXED_COST);
        let consumed = a.consumed_base.saturating_add(self.pos as u64);
        if a.expanded > XML_PARSER_ALLOWED_EXPANSION
            && (a.expanded == u64::MAX || a.expanded / u64::from(a.max_ampl) > consumed)
        {
            return Err(self.ampl_error());
        }
        Ok(())
    }

    /// libxml2's `ent->expandedSize`: the entity's length plus, for each
    /// entity reference in its replacement text, that entity's expanded size
    /// and the fixed cost. Computed once per entity and cached, so it costs
    /// nothing like the expansion it bounds.
    ///
    /// While summing, it applies libxml2's check inside the entity: nested
    /// expansion past 1,000,000 bytes that exceeds `maxAmpl` times the
    /// entity text read so far fails, which is what refuses billion laughs
    /// before anything is expanded. A reference loop fails with
    /// `XML_ERR_ENTITY_LOOP`, as in libxml2.
    fn entity_size(&mut self, name: &str, stack: &mut Vec<String>) -> Result<u64, XmlError> {
        if let Some(&n) = self.ampl.sizes.get(name) {
            return Ok(n);
        }
        let Some(raw) = self
            .doc
            .dtd
            .as_ref()
            .and_then(|d| d.entities.get(name))
            .cloned()
        else {
            return Ok(0);
        };
        if stack.len() as u32 >= MAX_ENTITY_DEPTH {
            // The expansion itself reports the nesting error.
            return Ok(raw.len() as u64);
        }
        stack.push(name.to_string());
        let max_ampl = u64::from(self.ampl.max_ampl);
        let mut nested: u64 = 0;
        let b = raw.as_bytes();
        let mut i = 0usize;
        while i < b.len() {
            // Markup the re-parse treats as literal holds no reference.
            let skip_to: Option<&[u8]> = if b[i..].starts_with(b"<![CDATA[") {
                Some(b"]]>")
            } else if b[i..].starts_with(b"<!--") {
                Some(b"-->")
            } else if b[i..].starts_with(b"<?") {
                Some(b"?>")
            } else {
                None
            };
            if let Some(end) = skip_to {
                i = match b[i + 2..].windows(end.len()).position(|w| w == end) {
                    Some(k) => i + 2 + k + end.len(),
                    None => b.len(),
                };
                continue;
            }
            if b[i] != b'&' {
                i += 1;
                continue;
            }
            let Some(semi) = b[i..].iter().position(|&c| c == b';').map(|k| i + k) else {
                break;
            };
            let inner = &raw[i + 1..semi];
            i = semi + 1;
            if inner.starts_with('#') || matches!(inner, "lt" | "gt" | "amp" | "apos" | "quot") {
                continue;
            }
            if stack.iter().any(|s| s == inner) {
                stack.pop();
                return Err(self.err(XML_ERR_ENTITY_LOOP, "Detected an entity reference loop"));
            }
            let declared = self
                .doc
                .dtd
                .as_ref()
                .is_some_and(|d| d.entities.contains_key(inner));
            if !declared {
                continue;
            }
            let inner = inner.to_string();
            let n = self.entity_size(&inner, stack)?;
            nested = nested.saturating_add(n).saturating_add(XML_ENT_FIXED_COST);
            if nested > XML_PARSER_ALLOWED_EXPANSION
                && (nested == u64::MAX || nested / max_ampl > i as u64)
            {
                stack.pop();
                return Err(self.ampl_error());
            }
        }
        stack.pop();
        let size = (raw.len() as u64).saturating_add(nested);
        self.ampl.sizes.insert(name.to_string(), size);
        Ok(size)
    }

    /// A character reference at `&#`: its character, checked against XML's
    /// `Char` production. The digits are read in place and valued by the
    /// shared [`rusty_xml_core::charref::value`] (#70, #71); content and attribute
    /// values push the char directly, so a reference costs no allocation.
    fn parse_char_ref(&mut self) -> Result<char, XmlError> {
        self.expect_byte(b'&', XML_ERR_ENTITYREF_NO_NAME, "& expected")?;
        self.bump_byte(); // '#'
                          // CharRef ::= '&#' [0-9]+ ';' | '&#x' [0-9a-fA-F]+ ';'
                          // The marker is lowercase only; `&#X58;` is not a character
                          // reference, and we were accepting it.
        let hex = self.peek_byte() == Some(b'x');
        if hex {
            self.bump_byte();
        } else if self.peek_byte() == Some(b'X') {
            return Err(self.err(
                XML_ERR_INVALID_DEC_CHARREF,
                "CharRef: invalid decimal value",
            ));
        }
        // One pass over the digits, which hold no newline: the shared scan
        // (#71) values them and says where they end.
        let input: &'a [u8] = self.input;
        let (n, val) = rusty_xml_core::charref::scan(&input[self.pos..], if hex { 16 } else { 10 });
        if n == 0 {
            return Err(self.err(
                if hex {
                    XML_ERR_INVALID_HEX_CHARREF
                } else {
                    XML_ERR_INVALID_DEC_CHARREF
                },
                "Invalid character reference",
            ));
        }
        self.pos += n;
        self.col += n as u32;
        self.expect_byte(b';', XML_ERR_ENTITYREF_SEMICOL_MISSING, "';' required")?;
        let val = val.map_err(|_| {
            if hex {
                self.err(XML_ERR_INVALID_HEX_CHARREF, "Invalid hex charref")
            } else {
                self.err(XML_ERR_INVALID_DEC_CHARREF, "Invalid decimal charref")
            }
        })?;
        // `xml_is_char` excludes the surrogates, so the value is a char.
        match char::from_u32(val).filter(|_| xml_is_char(val)) {
            Some(c) => Ok(c),
            None => Err(self.err(XML_ERR_INVALID_CHARREF, "Invalid character reference")),
        }
    }

    fn parse_reference(&mut self) -> Result<String, XmlError> {
        if self.input.get(self.pos + 1) == Some(&b'#') {
            return self.parse_char_ref().map(String::from);
        }
        self.expect_byte(b'&', XML_ERR_ENTITYREF_NO_NAME, "& expected")?;
        let name = self.parse_name()?;
        self.expect_byte(b';', XML_ERR_ENTITYREF_SEMICOL_MISSING, "';' required")?;
        match name.as_str() {
            "lt" => Ok("<".into()),
            "gt" => Ok(">".into()),
            "amp" => Ok("&".into()),
            "apos" => Ok("'".into()),
            "quot" => Ok("\"".into()),
            _ => {
                let raw = self
                    .doc
                    .dtd
                    .as_ref()
                    .and_then(|d| d.entities.get(&name))
                    .cloned();
                if let Some(raw) = raw {
                    // Charged before anything is expanded: the cached size
                    // says what the expansion will produce.
                    self.charge_entity(&name)?;
                    // The replacement was returned VERBATIM, so a nested
                    // reference landed in the tree as literal text and came
                    // back out escaped: `&b;&b;` became `&amp;b;&amp;b;`.
                    return self.expand_entity(&name, &raw, 0);
                }
                // XML 1.0 4.1: when the subset used a parameter entity
                // reference the declarations may be incomplete, so an
                // unresolvable entity is a VALIDITY error rather than a
                // well-formedness one. Killing the parse there refused
                // documents libxml2 reads, and the reference is recorded so
                // the validator can still report it.
                let subset_incomplete = self
                    .doc
                    .dtd
                    .as_ref()
                    .is_some_and(|d| d.has_parameter_entity_refs);
                if self.recover || subset_incomplete {
                    self.sax.error(&format!("Entity '{name}' not defined"));
                    self.doc.undeclared_entity_refs.push(name.clone());
                    return Ok(format!("&{name};"));
                }
                Err(self.err(
                    XML_ERR_UNDECLARED_ENTITY,
                    format!("Entity '{name}' not defined"),
                ))
            }
        }
    }

    /// The declared replacement text of the reference at the cursor, as
    /// STORED -- character references already expanded, entity references
    /// still written out.
    ///
    /// That distinction is the whole point. A character reference in an entity
    /// value is expanded when the declaration is read, so `<!ENTITY e
    /// "&#60;foo/>">` really does hold a '<' and really is markup. `&lt;` is
    /// bypassed and stays written out, so `<!ENTITY e "&lt;AB&gt;">` holds no
    /// markup at all and must come out as the three characters `<AB>`.
    /// Deciding on the fully expanded text cannot tell those apart.
    fn reference_raw_value(&self) -> Option<String> {
        let rest = self.input.get((self.pos + 1).min(self.input.len())..)?;
        let end = rest.iter().position(|b| *b == b';')?;
        let name = std::str::from_utf8(&rest[..end]).ok()?;
        self.doc.dtd.as_ref()?.entities.get(name).cloned()
    }

    /// One of the five predefined references at the cursor: its text and the
    /// length it was written in. A declaration of the name in the DTD changes
    /// nothing, as in libxml2; read from there, the `<!ENTITY lt "&#38;#60;">`
    /// the specification recommends made `a="&lt;"` an error.
    fn predefined_reference(&self) -> Option<(&'static str, usize)> {
        let rest = self.input.get(self.pos + 1..)?;
        Some(match rest.first()? {
            b'a' if rest.starts_with(b"amp;") => ("&", 5),
            b'a' if rest.starts_with(b"apos;") => ("'", 6),
            b'l' if rest.starts_with(b"lt;") => ("<", 4),
            b'g' if rest.starts_with(b"gt;") => (">", 4),
            b'q' if rest.starts_with(b"quot;") => ("\"", 6),
            _ => return None,
        })
    }

    /// Step over `&name;` without expanding it, charging the expansion the
    /// re-parse will produce.
    fn consume_reference(&mut self) -> Result<(), XmlError> {
        self.expect_byte(b'&', XML_ERR_ENTITYREF_NO_NAME, "& expected")?;
        let name = self.parse_name()?;
        self.expect_byte(b';', XML_ERR_ENTITYREF_SEMICOL_MISSING, "';' required")?;
        self.charge_entity(&name)
    }

    /// Parse an entity's replacement text as content and graft the result in.
    ///
    /// The replacement is parsed in isolation, wrapped in a synthetic root, so
    /// its well-formedness is checked as the "Well-Formed Parsed Entity"
    /// constraint requires -- a bare `&` or `<` arriving by way of a character
    /// reference in the declaration is an error, not text.
    ///
    /// A prefix declared on the REFERENCING element is not in scope for an
    /// isolated parse, so an undefined-prefix failure falls back to the old
    /// text behaviour rather than rejecting a document libxml2 accepts.
    fn splice_entity(&mut self, repl: &str, parent: NodeId) -> Result<(), XmlError> {
        // The reference was charged for its whole expansion, nested
        // entities included, before this was called; the sub-parser does not
        // charge again. Nesting is bounded here, because a replacement that
        // references itself would otherwise re-parse without end.
        if self.ent_depth >= MAX_ENTITY_DEPTH {
            return Err(self.err(XML_ERR_ENTITY_LOOP, "Detected an entity reference loop"));
        }
        let wrapped = format!("<rusty-xml-entity>{repl}</rusty-xml-entity>");
        let mut null = rusty_xml_sax::NullSax;
        let mut sub = Parser {
            input: wrapped.as_bytes(),
            src: Some(wrapped.as_str()),
            pos: 0,
            line: self.line,
            col: self.col,
            options: self.options,
            old10: self.old10,
            depth: self.depth + 1,
            ns_stack: NsScope::default(),
            sax: &mut null,
            doc: XmlDoc::with_node_capacity(Some("1.0"), 8),
            stack: Vec::new(),
            char_buf: String::new(),
            char_buf_from_reference: false,
            may_join: false,
            run_cap: usize::MAX,
            scratch_raw: None,
            scratch_sax: None,
            qname_pool: Vec::new(),
            raw_vals: Vec::new(),
            open_pool: Vec::new(),
            started: false,
            no_tree: false,
            recover: self.recover,
            ampl: Ampl::sub(),
            ent_depth: self.ent_depth + 1,
            watch: self.node_cap != usize::MAX,
            counts: self.node_cap != usize::MAX,
            first_gate: if self.node_cap != usize::MAX {
                ATTR_POLL.min(self.attr_cap)
            } else {
                self.attr_cap
            },
            interrupt: None,
            interrupted: false,
            depth_cap: self.depth_cap,
            // What the tree can still take; its nodes are copied into it.
            node_cap: self.node_cap.saturating_sub(self.doc.len()).max(1),
            attr_cap: self.attr_cap,
            scan_hint: None,
        };
        // Lent, not cloned: copying the whole DTD for every reference made
        // 100,000 references to `<!ENTITY s "<b/>">` under a 500 KB subset
        // take 6.5 s. The sub-parse reads the DTD and never changes it.
        sub.doc.dtd = self.doc.dtd.take();
        let r = sub.parse_document();
        self.doc.dtd = sub.doc.dtd.take();
        match r {
            Ok(()) => {
                let mut sub = sub.doc;
                if let Some(root) = sub.xml_doc_get_root_element() {
                    // Text the replacement starts with continues the text
                    // before the reference, as the text after it continues
                    // what it ends with.
                    if let Some(t) = sub.first_child(root) {
                        if sub.kind(t) == NodeKind::Text {
                            self.char_buf.push_str(&sub.node(t).content);
                            self.char_buf_from_reference = sub.reference_text.contains(&t);
                            sub.xml_unlink_node(t);
                            self.join_text(parent, true)?;
                            self.char_buf.clear();
                            self.char_buf_from_reference = false;
                        }
                    }
                    self.doc.xml_copy_children_from(&sub, root, parent);
                }
                self.may_join = true;
                Ok(())
            }
            Err(e) if e.code == XML_NS_ERR_UNDEFINED_NAMESPACE => {
                self.char_buf.push_str(repl);
                self.may_join = true;
                self.flush_chars(Some(parent))?;
                self.may_join = true;
                Ok(())
            }
            Err(e) => Err(e),
        }
    }

    /// Expand an entity's replacement text, resolving references inside it.
    ///
    /// Bounded twice, because recursion here IS the billion-laughs vector: by
    /// nesting depth, and by the amplification check the caller made with
    /// [`Parser::charge_entity`] before calling this.
    fn expand_entity(&mut self, name: &str, raw: &str, depth: u32) -> Result<String, XmlError> {
        if depth > MAX_ENTITY_DEPTH {
            return Err(self.err(
                XML_ERR_UNDECLARED_ENTITY,
                format!("Entity '{name}' nested too deeply"),
            ));
        }
        let b = raw.as_bytes();
        let mut out = String::with_capacity(raw.len());
        let mut i = 0usize;
        while i < b.len() {
            if b[i] != b'&' {
                let start = i;
                while i < b.len() && b[i] != b'&' {
                    i += 1;
                }
                out.push_str(&raw[start..i]);
                continue;
            }
            let Some(semi) = raw[i..].find(';').map(|k| i + k) else {
                out.push('&');
                i += 1;
                continue;
            };
            let inner: &str = &raw[i + 1..semi];
            if let Some(rest) = inner.strip_prefix('#') {
                let (radix, digits) = match rest.strip_prefix('x') {
                    Some(h) => (16u32, h),
                    None => (10u32, rest),
                };
                // The `Char` check the reference would get written in the
                // document: without it `<!ENTITY e "&#38;#0;">` put U+0000
                // into attribute values and no-tree content (#70). The
                // shared value parse also refuses a sign or an uppercase
                // `X`, which `from_str_radix` and the old marker test let
                // through; libxml2 refuses both.
                match rusty_xml_core::charref::value(digits.as_bytes(), radix)
                    .ok()
                    .filter(|&v| xml_is_char(v))
                    .and_then(char::from_u32)
                {
                    Some(c) => out.push(c),
                    None => {
                        return Err(self.err(
                            XML_ERR_INVALID_CHAR,
                            format!("Invalid character reference in entity '{name}'"),
                        ))
                    }
                }
                i = semi + 1;
                continue;
            }
            let replacement: Option<String> = match inner {
                "lt" => Some("<".into()),
                "gt" => Some(">".into()),
                "amp" => Some("&".into()),
                "apos" => Some("'".into()),
                "quot" => Some('"'.to_string()),
                other => {
                    let nested = self
                        .doc
                        .dtd
                        .as_ref()
                        .and_then(|d| d.entities.get(other))
                        .cloned();
                    match nested {
                        Some(r) => Some(self.expand_entity(other, &r, depth + 1)?),
                        None => None,
                    }
                }
            };
            match replacement {
                // The reference that started this expansion was charged for
                // all of it, nested references included.
                Some(r) => out.push_str(&r),
                None if self.recover => out.push_str(&raw[i..=semi]),
                None => {
                    return Err(self.err(
                        XML_ERR_UNDECLARED_ENTITY,
                        format!("Entity '{inner}' not defined"),
                    ))
                }
            }
            i = semi + 1;
        }
        Ok(out)
    }

    /// Parse an attribute value into `val` (cleared first), returning the
    /// offset of its first character. The caller lends a pooled buffer.
    fn parse_att_value_into(&mut self, val: &mut String) -> Result<usize, XmlError> {
        let q = self
            .peek_byte()
            .ok_or_else(|| self.err(XML_ERR_ATTRIBUTE_WITHOUT_VALUE, "Attribute value expected"))?;
        if q != b'\'' && q != b'"' {
            return Err(self.err(XML_ERR_ATTRIBUTE_WITHOUT_VALUE, "Attribute value expected"));
        }
        self.bump_byte();
        let start = self.pos;
        val.clear();
        let mut next = self.next_poll();
        loop {
            if self.pos >= next {
                self.poll_now()?;
                next = self.next_poll();
            }
            // Same run trick as character data: most attribute values are plain
            // ASCII with no reference and no whitespace needing normalisation.
            {
                let rs = self.pos;
                let mut i = rs;
                loop {
                    let input = &self.input[..next.min(self.input.len())];
                    while i < input.len() {
                        let b = input[i];
                        if b == q || b == b'<' || b == b'&' || !(0x20..0x80).contains(&b) {
                            break;
                        }
                        i += 1;
                    }
                    if i < next || i == self.input.len() {
                        break;
                    }
                    // Polled while it is read, then copied once.
                    self.poll_now()?;
                    next = i.saturating_add(self.run_cap);
                }
                if i > rs {
                    if let Some(run) = self.slice_str(rs, i) {
                        // Almost every value is a single run, so this is the
                        // exact size and the String never grows.
                        if val.is_empty() {
                            val.reserve_exact(i - rs);
                        }
                        val.push_str(run);
                        self.col += (i - rs) as u32;
                        self.pos = i;
                        continue;
                    }
                }
            }
            if self.peek_byte() == Some(q) {
                self.bump_byte();
                break;
            }
            if self.eof() {
                return Err(self.err(XML_ERR_LITERAL_NOT_FINISHED, "Unterminated attribute"));
            }
            if self.peek_byte() == Some(b'<') {
                return Err(self.err(XML_ERR_LT_IN_ATTRIBUTE, "'<' in attribute value"));
            }
            if self.peek_byte() == Some(b'&') {
                // A character reference is never an entity: none of the
                // entity checks below apply, and the char goes straight in.
                if self.input.get(self.pos + 1) == Some(&b'#') {
                    let c = self.parse_char_ref()?;
                    val.push(c);
                    continue;
                }
                if let Some((text, len)) = self.predefined_reference() {
                    val.push_str(text);
                    self.pos += len;
                    self.col += len as u32;
                    continue;
                }
                let raw = self.reference_raw_value();
                let repl = self.parse_reference()?;
                // "No < in Attribute Values": the constraint is about the
                // replacement TEXT, not just what is written in the document,
                // so an entity carrying one is caught here and nowhere else.
                // The EXPANDED text, not just the stored one: `<!ENTITY a
                // "&b;">` where b holds a '<' carries it in just the same way,
                // and only the expansion shows that.
                // Only for a DECLARED entity: `&lt;` is the sanctioned way
                // to put a '<' in an attribute value, and rejecting that broke
                // a valid document.
                if raw.is_some() && (raw.as_deref().unwrap().contains('<') || repl.contains('<')) {
                    return Err(self.err(
                        XML_ERR_LT_IN_ATTRIBUTE,
                        "'<' in entity is not allowed in attribute values",
                    ));
                }
                // `<!ENTITY e "&#38;">` stores a bare ampersand, and a bare
                // ampersand is no more legal in an attribute value than in
                // content -- it has to begin a reference.
                if raw.as_deref().is_some_and(has_bare_ampersand) {
                    return Err(self.err(
                        XML_ERR_ENTITYREF_NO_NAME,
                        "entity reference in attribute value is not well formed",
                    ));
                }
                val.push_str(&repl);
                continue;
            }
            let c = self.bump_char()?.unwrap();
            // Character data is validated; attribute values were not, so a
            // stray C0 control byte sailed straight through and the writer
            // quietly substituted U+FFFD for it on the way out -- a silently
            // corrupted value where C reports "invalid character in attribute
            // value". Found by the round-trip check: escaping it on the first
            // save and not the second made serialization non-idempotent.
            if !xml_is_char(c as u32) {
                return Err(self.err(XML_ERR_INVALID_CHAR, "invalid character in attribute value"));
            }
            // AttValue: physical whitespace → space
            if c == '\n' || c == '\t' {
                val.push(' ');
            } else {
                val.push(c);
            }
        }
        Ok(start)
    }

    fn skip_doctype(&mut self) -> Result<(), XmlError> {
        // after "<!DOCTYPE"
        self.skip_s()?;
        let name = self.parse_name()?;
        self.skip_s()?;
        let mut public_id = None;
        let mut system_id = None;
        if self.starts_with(b"SYSTEM") {
            self.pos += 6;
            self.col += 6;
            if !self.require_s() {
                return Err(self.err(XML_ERR_SPACE_REQUIRED, "Space required after 'SYSTEM'"));
            }
            if !matches!(self.peek_byte(), Some(b'"') | Some(b'\'')) {
                return Err(self.err(
                    XML_ERR_LITERAL_NOT_FINISHED,
                    "SystemLiteral \" or ' expected",
                ));
            }
            system_id = Some(self.parse_quoted()?);
        } else if self.starts_with(b"PUBLIC") {
            self.pos += 6;
            self.col += 6;
            if !self.require_s() {
                return Err(self.err(XML_ERR_SPACE_REQUIRED, "Space required after 'PUBLIC'"));
            }
            let pid = self.parse_quoted()?;
            // PubidLiteral is a restricted character set, not free text.
            if let Some(bad) = pid.chars().find(|c| !crate::dtd::is_pubid_char(*c)) {
                return Err(self.err(
                    XML_ERR_INVALID_CHAR,
                    format!("Invalid character 0x{:X} in public identifier", bad as u32),
                ));
            }
            public_id = Some(pid);
            // ExternalID ::= 'PUBLIC' S PubidLiteral S SystemLiteral -- the
            // space between the two literals is required, and `"a""b"` was
            // taken happily.
            if !self.require_s() {
                return Err(self.err(
                    XML_ERR_SPACE_REQUIRED,
                    "Space required after the Public Identifier",
                ));
            }
            if !matches!(self.peek_byte(), Some(b'"') | Some(b'\'')) {
                return Err(self.err(
                    XML_ERR_LITERAL_NOT_FINISHED,
                    "SystemLiteral \" or ' expected",
                ));
            }
            system_id = Some(self.parse_quoted()?);
        }
        self.skip_s()?;
        let mut int_subset = None;
        if self.peek_byte() == Some(b'[') {
            self.bump_byte();
            let start = self.pos;
            let mut depth = 1i32;
            let mut in_quote: Option<u8> = None;
            let mut next = self.next_poll();
            while depth > 0 {
                if self.pos >= next {
                    self.poll_now()?;
                    next = self.next_poll();
                }
                // A comment's contents are not markup, and an apostrophe in
                // one is not a quote. `<!--NOTE: XML doesn't specify...-->`
                // opened a quote that never closed, so the scan swallowed the
                // rest of the document and reported "Unterminated DOCTYPE" at
                // the last line.
                if in_quote.is_none() && self.starts_with(b"<!--") {
                    let at = (self.pos, self.line, self.col);
                    while !self.starts_with(b"-->") {
                        if self.bump_byte().is_none() {
                            // Reported where the comment starts.
                            (self.pos, self.line, self.col) = at;
                            return Err(
                                self.err(XML_ERR_COMMENT_NOT_FINISHED, "Comment not finished")
                            );
                        }
                        if self.pos >= next {
                            self.poll_now()?;
                            next = self.next_poll();
                        }
                    }
                    self.pos += 3;
                    self.col += 3;
                    continue;
                }
                let b = self
                    .bump_byte()
                    .ok_or_else(|| self.err(XML_ERR_DOCUMENT_END, "Unterminated DOCTYPE"))?;
                if let Some(q) = in_quote {
                    if b == q {
                        in_quote = None;
                    }
                    continue;
                }
                match b {
                    b'\'' | b'"' => in_quote = Some(b),
                    b'[' => depth += 1,
                    b']' => depth -= 1,
                    _ => {}
                }
            }
            // exclude the closing ']'
            int_subset = Some(
                String::from_utf8_lossy(&self.input[start..self.pos.saturating_sub(1)])
                    .into_owned(),
            );
        }
        self.skip_s()?;
        self.expect_byte(b'>', XML_ERR_GT_REQUIRED, "'>' required")?;
        let mut dtd = if let Some(ref subset) = int_subset {
            // unwrap_or_default() here discarded EVERY internal-subset
            // error: a malformed DTD silently became an empty one, so the
            // entities and ATTLIST defaults it declared just vanished and the
            // failure surfaced later as a bogus "entity not defined". Recovery
            // mode still tolerates it, because that is what recovery is for.
            match crate::dtd::parse_dtd_subset_ampl(
                subset,
                self.old10,
                self.ampl.max_ampl,
                self.interrupt.as_ref().map(|p| p.interrupt()),
            ) {
                Ok(d) => d,
                Err(_) if self.recover => rusty_xml_tree::XmlDtd::default(),
                Err(e) => return Err(e),
            }
        } else {
            rusty_xml_tree::XmlDtd::default()
        };
        let subset_ns_errors = std::mem::take(&mut dtd.namespace_errors);
        self.doc.namespace_errors.extend(subset_ns_errors);
        self.sax
            .internal_subset(&name, public_id.as_deref(), system_id.as_deref());
        dtd.name = Some(name);
        dtd.public_id = public_id;
        dtd.system_id = system_id;
        dtd.int_subset = int_subset;
        self.doc.dtd = Some(dtd);
        Ok(())
    }

    /// Parse a start tag and everything that belongs to it: attributes,
    /// namespace frame, the SAX start event and the element node.
    ///
    /// Returns the open element, or `None` if it was `<x/>` and is already
    /// closed. Split out of `parse_element` so the content loop can be driven
    /// by an explicit stack instead of by recursion.
    fn open_element(&mut self, parent: NodeId) -> Result<Option<OpenElem>, XmlError> {
        self.depth += 1;
        if self.depth > self.depth_cap {
            return Err(self.err(XML_ERR_INTERNAL_ERROR, "Excessive element nesting"));
        }
        self.expect_byte(b'<', XML_ERR_LT_REQUIRED, "'<' required")?;
        // Read in place: the name borrows the input and its colon was found
        // by the scan itself (#52). Copying every name into a String and then
        // splitting and checking it with two more scans cost ~410 Ir a name.
        let qn = self.parse_qname()?;
        if qn.malformed() {
            let msg = format!("Failed to parse QName '{}'", qn.s);
            self.ns_error(&msg);
        }
        // `<xmlns:foo/>`: xmlns is reserved and is not an element prefix.
        if qn.s.starts_with("xmlns:") {
            self.ns_error("Elements must not have the prefix xmlns");
        }
        let (prefix, local) = qn.parts();

        // A pool reused across elements, entries past `n_raw` included: each
        // keeps its value buffer, so a value is parsed into capacity an
        // earlier attribute left behind instead of a fresh String (#52).
        let mut raw_attrs: Vec<RawAttr<'a>> = self.scratch_raw.take().unwrap_or_default();
        let mut n_raw = 0usize;
        // One tag can be the whole input, so its attributes are polled too
        // (#109) and capped (#110).
        let mut gate = self.first_gate;
        loop {
            let before_ws = self.pos;
            self.skip_s()?;
            let had_ws = self.pos > before_ws;
            if self.at_empty_tag_end() || self.peek_byte() == Some(b'>') {
                break;
            }
            // `att1="a"att2="b"` was accepted; the grammar requires S
            // between attributes, and C calls it an attributes construct
            // error.
            if !had_ws {
                return Err(self.err(XML_ERR_SPACE_REQUIRED, "attributes construct error"));
            }
            if n_raw == gate {
                gate = self.attr_gate(n_raw)?;
            }
            let an = self.parse_qname()?;
            self.skip_s()?;
            self.expect_byte(b'=', XML_ERR_EQUAL_REQUIRED, "'=' required")?;
            self.skip_s()?;
            if n_raw == raw_attrs.len() {
                raw_attrs.push(RawAttr {
                    qname: an,
                    value: self.raw_vals.pop().unwrap_or_default(),
                    value_off: 0,
                });
            }
            let value_off = self.parse_att_value_into(&mut raw_attrs[n_raw].value)?;
            if an.malformed() {
                let msg = format!("Failed to parse QName '{}'", an.s);
                self.ns_error(&msg);
            }
            raw_attrs[n_raw].qname = an;
            raw_attrs[n_raw].value_off = value_off;
            n_raw += 1;
        }
        let empty = if self.at_empty_tag_end() {
            self.pos += 2;
            self.col += 2;
            true
        } else {
            self.expect_byte(b'>', XML_ERR_GT_REQUIRED, "'>' required")?;
            false
        };

        let mut ns_frame: Option<Vec<(Option<String>, String)>> = None;
        // A namespace declaration is an attribute, and if the DTD declares it
        // as a tokenized type its value is normalized before it means
        // anything. Namespace declarations never reach the attribute chain, so
        // the post-parse normalization pass could not see them -- and two
        // prefixes could bind to URIs that are equal only after normalization
        // without ever being noticed as equal.
        let elem_qname = qn.s;
        // Into `out`, an empty buffer from the scope's pool (#80).
        let normalize_ns = |p: &Parser, name: &str, value: &str, out: &mut String| {
            let tokenized = p.doc.dtd.as_ref().is_some_and(|d| {
                d.attributes
                    .get(&(elem_qname.to_string(), name.to_string()))
                    .is_some_and(|a| a.att_type != "CDATA")
            });
            if tokenized {
                for t in value.split(' ').filter(|t| !t.is_empty()) {
                    if !out.is_empty() {
                        out.push(' ');
                    }
                    out.push_str(t);
                }
            } else {
                out.push_str(value);
            }
        };
        for a in &raw_attrs[..n_raw] {
            let (ap, al) = a.qname.parts();
            if ap.is_none() && al == "xmlns" {
                if !a.value.is_empty() && !Self::uri_has_scheme(&a.value) {
                    let msg = format!("xmlns: URI {} is not absolute\n", a.value);
                    self.sax.warning(&msg);
                }
                // The reserved namespaces may not be bound as the DEFAULT
                // either. Only the prefixed form was being checked.
                if a.value == XML_NS {
                    self.ns_error("xml namespace URI cannot be the default namespace");
                } else if a.value == XMLNS_NS {
                    self.ns_error("xmlns namespace URI cannot be the default namespace");
                }
                let mut v = self.ns_stack.spare_str();
                normalize_ns(self, a.qname.s, &a.value, &mut v);
                ns_frame
                    .get_or_insert_with(|| self.ns_stack.spare_frame())
                    .push((None, v));
            } else if ap == Some("xmlns") {
                if !a.value.is_empty()
                    && !Self::uri_has_scheme(&a.value)
                    && (self.options & XML_PARSE_PEDANTIC) != 0
                {
                    let msg = format!("xmlns:{}: URI {} is not absolute\n", al, a.value);
                    self.sax.warning(&msg);
                }
                // Namespaces in XML 1.0 reserves `xml` and `xmlns` and
                // forbids undeclaring a prefix. None of it is a
                // WELL-FORMEDNESS error: libxml2 parses the document and logs
                // a namespace error, and its own conformance harness scores
                // these tests by requiring exactly that -- the parse must
                // succeed AND an error must have been reported. Returning Err
                // here refused documents C reads, and failed the tests it was
                // meant to pass.
                if al == "xml" {
                    if a.value != XML_NS {
                        self.ns_error("xml namespace prefix mapped to wrong URI");
                    }
                } else if a.value == XML_NS {
                    self.ns_error("xml namespace URI mapped to wrong prefix");
                }
                if al == "xmlns" {
                    self.ns_error("redefinition of the xmlns prefix is forbidden");
                }
                if a.value == XMLNS_NS {
                    self.ns_error("reuse of the xmlns namespace name is forbidden");
                }
                // Prefix undeclaring (`xmlns:p=""`) is XML 1.1 only.
                if a.value.is_empty() {
                    self.ns_error("Empty XML namespace is not allowed");
                }
                let mut v = self.ns_stack.spare_str();
                normalize_ns(self, a.qname.s, &a.value, &mut v);
                let mut p = self.ns_stack.spare_str();
                p.push_str(al);
                ns_frame
                    .get_or_insert_with(|| self.ns_stack.spare_frame())
                    .push((Some(p), v));
            }
        }
        // The frame is pushed, not copied; the stack owns it and both later
        // readers borrow it back from there.
        match ns_frame {
            None => self.ns_stack.enter(),
            Some(f) => self.ns_stack.push(f),
        }

        // Located once: the check below, the start event, the element node
        // and the end tag all use it (#80).
        let elem_loc = ns_locate(&self.ns_stack, prefix);
        if prefix.is_some() && elem_loc.is_none() {
            // Scraped markup is full of prefixes nobody declared, and an
            // undeclared prefix is a namespace error, not a well-formedness
            // one. libxml2 reports it and carries on -- exits zero -- so
            // refusing the document made us reject input C accepts, which is a
            // worse trade than any number of conformance cases. It also cost a
            // valid case outright: `<A.-:x/>` is a legal Name whose colon is
            // not a prefix at all.
            let msg = format!(
                "Namespace prefix {} is not defined",
                prefix.unwrap_or_default()
            );
            self.ns_error(&msg);
        }

        // Both sets are built at the first attribute past `ATTR_SCAN_MAX`, so
        // an ordinary element never seeds a hasher: keyed hashes of the QNames
        // and of the expanded names accepted so far (#71: one `WideSeen` for
        // both parsers).
        let mut seen_keys: Option<WideSeen> = None;
        let mut seen_qnames: Option<WideSeen> = None;
        // Pooled like `raw_attrs`: the handler sees `sax_attrs[..n_sax]`, and
        // the entries keep their buffers for the next element (#52).
        let mut sax_attrs: Vec<SaxAttr> = self.scratch_sax.take().unwrap_or_default();
        let mut n_sax = 0usize;
        for raw in &mut raw_attrs[..n_raw] {
            let (ap, al) = raw.qname.parts();
            let is_ns = match ap {
                None => al == "xmlns",
                Some(p) => p == "xmlns",
            };
            if is_ns {
                continue;
            }
            let value_off = raw.value_off;
            // Borrowed from the scope stack and copied into the URI buffer
            // the pooled slot already has: an owned lookup allocated a copy
            // per prefixed attribute (#69).
            let uri = if ap.is_some() {
                match ns_lookup(&self.ns_stack, ap) {
                    Some(u) => {
                        let mut b = sax_attrs
                            .get_mut(n_sax)
                            .and_then(|s| s.uri.take())
                            .unwrap_or_default();
                        b.clear();
                        b.push_str(u);
                        Some(b)
                    }
                    None => {
                        // Non-fatal, like the element case and like C: an
                        // unbound prefix is a namespace error, and rejecting
                        // refused documents libxml2 reads.
                        let msg = format!(
                            "Namespace prefix {} for {} on ... is not defined",
                            ap.unwrap_or_default(),
                            al
                        );
                        self.ns_error(&msg);
                        None
                    }
                }
            } else {
                None
            };
            let accepted = &sax_attrs[..n_sax];
            // The attributes already accepted ARE the "seen" set -- a separate
            // vector of copies was allocated per element to hold the same thing.
            // Linear over the accepted attributes is fine for the handful a real
            // element carries, but it is O(n^2): an element with 100,000
            // attributes took 12 s. Past `ATTR_SCAN_MAX` both checks use a set.
            // Two kinds of duplicate, and they are not the same error.
            // The same QName twice is a well-formedness violation and fatal.
            // Two DIFFERENT prefixes bound to one URI, with the same local
            // name, only collide after namespace expansion -- that is a
            // namespace error, which C reports and carries on from. Treating
            // both as fatal refused documents libxml2 reads.
            if n_sax < ATTR_SCAN_MAX {
                if accepted
                    .iter()
                    .any(|s| s.prefix.as_deref() == ap && s.local == al)
                {
                    return Err(self.err(XML_ERR_ATTRIBUTE_REDEFINED, "Attribute redefined"));
                }
                if uri.is_some()
                    && accepted
                        .iter()
                        .any(|s| s.uri.as_deref() == uri.as_deref() && s.local == al)
                {
                    self.ns_error("Attribute redefined after namespace expansion");
                }
            } else {
                // The caps were checked as the tag was read.
                if n_sax % ATTR_POLL == 0 {
                    self.poll_now()?;
                }
                let seen = seen_qnames.get_or_insert_with(|| {
                    let mut set = WideSeen::with_capacity(n_raw);
                    for (i, a) in accepted.iter().enumerate() {
                        set.add((a.prefix.as_deref(), a.local.as_str()), i);
                    }
                    set
                });
                if seen.repeats((ap, al), n_sax, |i| {
                    accepted[i].prefix.as_deref() == ap && accepted[i].local == al
                }) {
                    return Err(self.err(XML_ERR_ATTRIBUTE_REDEFINED, "Attribute redefined"));
                }
                let seen_keys = seen_keys.get_or_insert_with(|| {
                    let mut set = WideSeen::with_capacity(n_raw);
                    for (i, a) in accepted.iter().enumerate() {
                        set.add((a.uri.as_deref(), a.local.as_str()), i);
                    }
                    set
                });
                // This duplicate is not fatal, so one tag can hold any number
                // of them; each is confirmed at one position (#112).
                if uri.is_some()
                    && seen_keys.repeats((uri.as_deref(), al), n_sax, |i| {
                        accepted[i].uri == uri && accepted[i].local == al
                    })
                {
                    self.ns_error("Attribute redefined after namespace expansion");
                }
            }
            if n_sax == sax_attrs.len() {
                sax_attrs.push(SaxAttr {
                    local: String::new(),
                    prefix: None,
                    uri: None,
                    value: String::new(),
                    value_input_off: None,
                });
            }
            let s = &mut sax_attrs[n_sax];
            s.local.clear();
            s.local.push_str(al);
            match ap {
                Some(p) => {
                    let b = s.prefix.get_or_insert_with(String::new);
                    b.clear();
                    b.push_str(p);
                }
                None => s.prefix = None,
            }
            s.uri = uri;
            // Swapped, not copied: the value moves to the SAX attribute and
            // the raw entry inherits that attribute's old buffer.
            std::mem::swap(&mut s.value, &mut raw.value);
            s.value_input_off = Some(value_off);
            n_sax += 1;
        }

        let frame: &[(Option<String>, String)] = self.ns_stack.last();
        // Borrowed from the scope stack: an owned copy of the URI was one
        // allocation per element (#52).
        let elem_uri = elem_loc.map(|l| self.ns_stack.uri(l));
        self.sax
            .start_element_ns(local, prefix, elem_uri, frame, &sax_attrs[..n_sax], 0);

        // With XML_PARSE_NO_TREE there is no element node at all: a SAX parse
        // of N elements allocated, linked and kept N of them (#52). Content
        // that would attach to it is dropped by the same flag, so the parent
        // stands in for the id.
        let elem = if self.no_tree {
            parent
        } else {
            let elem = self.doc.alloc(NodeKind::Element, local);
            self.doc.set_prefix(elem, prefix);
            self.doc
                .set_ns_uri(elem, elem_loc.map(|l| self.ns_stack.uri(l)));
            for i in 0..self.ns_stack.last().len() {
                let (p, u) = {
                    let f = self.ns_stack.last();
                    (f[i].0.clone(), f[i].1.clone())
                };
                self.doc.push_ns_def(elem, p, u);
            }
            for a in &mut sax_attrs[..n_sax] {
                let aid = self.doc.add_attr_owned(
                    elem,
                    std::mem::take(&mut a.local),
                    a.prefix.take(),
                    std::mem::take(&mut a.value),
                );
                self.doc.set_ns_uri(aid, a.uri.as_deref());
            }
            self.doc.xml_add_child(parent, elem);
            elem
        };

        self.scratch_raw = Some(raw_attrs);
        self.scratch_sax = Some(sax_attrs);

        if empty {
            let uri = if self.no_tree {
                elem_loc.map(|l| self.ns_stack.uri(l))
            } else {
                self.doc.ns_uri(elem)
            };
            self.sax.end_element_ns(local, prefix, uri);
            self.ns_stack.pop();
            self.depth -= 1;
            return Ok(None);
        }

        self.stack.push(elem);
        let qname = self.pooled_qname(qn.s);
        Ok(Some(OpenElem {
            qname,
            uri_loc: elem_loc,
            prefix_len: qn.prefix_len(),
            elem,
        }))
    }

    /// An owned copy of an open element's QName: inline when it fits, else
    /// in a recycled heap buffer, so a parse allocates at most one buffer
    /// per nesting level for long names (#69).
    fn pooled_qname(&mut self, s: &str) -> CompactString {
        if s.len() > std::mem::size_of::<String>() {
            if let Some(mut b) = self.qname_pool.pop() {
                b.clear();
                b.push_str(s);
                return b;
            }
        }
        CompactString::from(s)
    }

    /// Return a closed element's QName buffer to the pool if it is on the heap.
    fn recycle_qname(&mut self, o: OpenElem) {
        if o.qname.is_heap_allocated() {
            self.qname_pool.push(o.qname);
        }
    }

    /// Consume the end tag of an open element and emit its SAX end event.
    ///
    /// `local` and `prefix` are re-derived from the stored QName rather than
    /// carried across the call: `split_qname` borrows, so this allocates
    /// nothing.
    fn close_element(&mut self, open: &OpenElem) -> Result<(), XmlError> {
        let (prefix, local) = open.parts();
        if !self.starts_with(b"</") {
            return Err(self.err(
                XML_ERR_TAG_NOT_FINISHED,
                format!("Premature end of data in tag {local}"),
            ));
        }
        self.pos += 2;
        self.col += 2;
        let (ea, eb) = self.parse_name_span()?;
        self.skip_s()?;
        self.expect_byte(b'>', XML_ERR_GT_REQUIRED, "'>' required")?;
        if &self.input[ea..eb] != open.qname.as_bytes() {
            let end_name = String::from_utf8_lossy(&self.input[ea..eb]).into_owned();
            let qname = &open.qname;
            return Err(self.err(
                XML_ERR_TAG_NAME_MISMATCH,
                format!("Opening and ending tag mismatch: {qname} and {end_name}"),
            ));
        }
        let uri = if self.no_tree {
            open.uri_loc.map(|l| self.ns_stack.uri(l))
        } else {
            self.doc.ns_uri(open.elem)
        };
        self.sax.end_element_ns(local, prefix, uri);
        self.ns_stack.pop();
        self.stack.pop();
        self.depth -= 1;
        Ok(())
    }

    /// Parse one complete element. Calls into the iterative content loop, so
    /// this is the only frame a document of any depth costs.
    fn parse_element(&mut self, parent: NodeId) -> Result<(), XmlError> {
        let Some(open) = self.open_element(parent)? else {
            return Ok(());
        };
        self.parse_content(open.elem)?;
        let r = self.close_element(&open);
        self.recycle_qname(open);
        r
    }

    /// Parse the content of `parent` and of every element nested inside it.
    ///
    /// This used to recurse into `parse_element`, which recursed back here, so
    /// document nesting consumed the call stack -- about 1.4 KB per level in
    /// release and 22 KB in debug, and a stack overflow aborts the process
    /// rather than returning an error. The element context was already heap
    /// state (`stack`, `ns_stack`); only the call frames were not. Now the
    /// descent is an explicit stack and the depth of a document costs no stack
    /// at all.
    fn parse_content(&mut self, parent: NodeId) -> Result<(), XmlError> {
        let mut open: Vec<OpenElem> = std::mem::take(&mut self.open_pool);
        let r = self.parse_content_inner(parent, &mut open, false, false);
        open.clear();
        self.open_pool = open;
        r.map(drop)
    }

    /// The buffers this parse grew, emptied, for the next one (#80).
    fn take_pools(&mut self) -> ParsePools {
        let mut ns = std::mem::take(&mut self.ns_stack);
        ns.reset();
        let mut stack = std::mem::take(&mut self.stack);
        stack.clear();
        let mut char_buf = std::mem::take(&mut self.char_buf);
        char_buf.clear();
        let mut raw_vals = std::mem::take(&mut self.raw_vals);
        let mut slots = self.scratch_raw.take().unwrap_or_default();
        // Last slot first, so the first slot's buffer is popped first and
        // each slot gets back the buffer it grew: in reverse, the first
        // slot's long namespace URIs reallocated a short buffer (#80).
        raw_vals.extend(slots.drain(..).rev().map(|r| r.value));
        let mut open = std::mem::take(&mut self.open_pool);
        open.clear();
        ParsePools {
            ns,
            stack,
            char_buf,
            raw_vals,
            raw: relifetime(slots),
            sax: self.scratch_sax.take().unwrap_or_default(),
            qname_pool: std::mem::take(&mut self.qname_pool),
            open,
        }
    }

    fn parse_document(&mut self) -> Result<(), XmlError> {
        self.parse_prolog()?;
        self.parse_element(NodeId::DOCUMENT)?;
        self.parse_epilog()
    }

    /// Rebuild a parser over a fresh buffer from saved state.
    fn resume(
        input: &'a [u8],
        options: i32,
        sax: &'a mut dyn SaxHandler,
        st: PushState,
        consumed: usize,
        cfg: ParseCfg<'a>,
    ) -> Self {
        let mut ampl = st.ampl;
        ampl.consumed_base = consumed as u64;
        ampl.max_ampl = cfg.settings.max_amplification.max(1);
        let _ = st.root_closed;
        Parser {
            input,
            src: None,
            pos: 0,
            line: st.line,
            col: st.col,
            options,
            old10: (options & XML_PARSE_OLD10) != 0,
            depth: st.depth,
            ns_stack: st.ns_stack,
            sax,
            doc: st.doc,
            stack: st.stack,
            char_buf: st.char_buf,
            char_buf_from_reference: st.char_buf_from_reference,
            may_join: st.may_join,
            run_cap: run_cap(&cfg.settings),
            no_tree: (options & XML_PARSE_NO_TREE) != 0,
            recover: (options & XML_PARSE_RECOVER) != 0,
            ampl,
            ent_depth: 0,
            watch: watches(&cfg),
            counts: counts(&cfg.settings),
            first_gate: first_attr_gate(&cfg.settings),
            interrupt: cfg.settings.interrupt.map(InterruptPoll::new),
            interrupted: false,
            depth_cap: xml_depth_cap(&cfg.settings, options),
            node_cap: cfg.settings.node_cap(),
            attr_cap: cfg.settings.attribute_cap(),
            scan_hint: st.scan_hint,
            scratch_raw: None,
            scratch_sax: None,
            qname_pool: Vec::new(),
            raw_vals: Vec::new(),
            open_pool: Vec::new(),
            started: true,
        }
    }

    fn suspend(self, open: Vec<OpenElem>, root_closed: bool) -> PushState {
        PushState {
            ampl: self.ampl,
            scan_hint: self.scan_hint,
            root_closed,
            doc: self.doc,
            ns_stack: self.ns_stack,
            stack: self.stack,
            open,
            char_buf: self.char_buf,
            char_buf_from_reference: self.char_buf_from_reference,
            may_join: self.may_join,
            line: self.line,
            col: self.col,
            depth: self.depth,
        }
    }

    /// True when the remaining bytes are a proper prefix of a construct and we
    /// cannot tell what it is without more input.
    ///
    /// Only consulted while streaming. Character data is never "incomplete":
    /// the run scanner stops at `<`, `&` and `]`, and pending text is kept in
    /// `char_buf` rather than flushed, so more of it can simply be appended.
    fn incomplete_construct(&mut self) -> bool {
        // A hint describes the construct at the start of a resumed buffer.
        let hint = if self.pos == 0 {
            self.scan_hint.take()
        } else {
            None
        };
        let r = &self.input[self.pos..];
        /// Is `n` in `h[from..]`? `from` steps back so a terminator split
        /// across the previous scan's end is still found.
        fn has_from(h: &[u8], n: &[u8], min: usize, scanned: usize) -> bool {
            let from = min.max(scanned.saturating_sub(n.len() - 1));
            h.len() >= from + n.len() && h[from..].windows(n.len()).any(|w| w == n)
        }
        // A tag ends at the first '>' that is not inside an attribute value.
        // Err carries the quote state at the end of the input.
        fn tag_complete(r: &[u8], from: usize, mut quote: Option<u8>) -> Result<(), Option<u8>> {
            for &b in &r[from..] {
                match quote {
                    Some(q) if b == q => quote = None,
                    Some(_) => {}
                    None => match b {
                        b'"' | 0x27 => quote = Some(b),
                        b'>' => return Ok(()),
                        _ => {}
                    },
                }
            }
            Err(quote)
        }
        let scanned = hint.map_or(0, |h| h.scanned);
        let (incomplete, quote) = match r.first() {
            Some(b'<') => {
                if r.len() < 2 {
                    (true, None)
                } else if r.starts_with(b"<!--") {
                    (!has_from(r, b"-->", 4, scanned), None)
                } else if r.starts_with(b"<![CDATA[") {
                    (!has_from(r, b"]]>", 9, scanned), None)
                } else if r.starts_with(b"<?") {
                    (!has_from(r, b"?>", 2, scanned), None)
                } else if r[1] == b'!' && r.len() < 9 {
                    // `<!` could still become a comment, CDATA or a doctype.
                    (true, None)
                } else {
                    let (from, q) = match hint {
                        Some(h) if h.scanned >= 1 => (h.scanned, h.quote),
                        _ => (1, None),
                    };
                    match tag_complete(r, from.min(r.len()), q) {
                        Ok(()) => (false, None),
                        Err(q) => (true, q),
                    }
                }
            }
            Some(b'&') => (!has_from(r, b";", 0, scanned), None),
            // `]` might yet become `]]>`.
            Some(b']') => (r.len() < 3, None),
            // XML 1.0 2.11 folds CRLF to a single LF. A trailing CR gives no
            // way to know whether the LF follows, and guessing turned every
            // CRLF that landed on a chunk boundary into two newlines.
            Some(0x0D) => (r.len() < 2, None),
            // A multi-byte character split across chunks: the lead byte says
            // how many continuation bytes belong to it, and without them the
            // scalar cannot be decoded.
            Some(&b0) => {
                let need = if b0 < 0x80 {
                    1
                } else if b0 >> 5 == 0b110 {
                    2
                } else if b0 >> 4 == 0b1110 {
                    3
                } else if b0 >> 3 == 0b11110 {
                    4
                } else {
                    1
                };
                (r.len() < need, None)
            }
            None => (false, None),
        };
        if incomplete {
            self.scan_hint = Some(ScanHint {
                scanned: r.len(),
                quote,
            });
        }
        incomplete
    }

    /// The content loop, with the open-element stack supplied by the caller so
    /// it can survive between chunks.
    ///
    /// With `stop_at_eof`, running out of input is not an error: parsing stops
    /// at the last SAFE BOUNDARY -- the top of the loop, where we sit between
    /// content items rather than half way through a tag -- and returns that
    /// position. Pending character data stays in `char_buf` rather than being
    /// flushed, so a text run split across two chunks still produces one event
    /// and the push parser matches a whole-document parse exactly.
    fn parse_content_inner(
        &mut self,
        parent: NodeId,
        open: &mut Vec<OpenElem>,
        stop_at_eof: bool,
        stop_when_empty: bool,
    ) -> Result<usize, XmlError> {
        // The element the caller asked us to fill. When the innermost element
        // closes and nothing else is open, content belongs to THIS again --
        // falling back to the mutable `parent` would name the element that had
        // just been closed.
        let outer = parent;
        let mut parent = open.last().map(|f| f.elem).unwrap_or(parent);
        loop {
            if self.watch {
                self.poll()?;
            }
            let safe = self.pos;
            if self.eof() {
                if stop_at_eof {
                    return Ok(safe);
                }
                self.flush_chars(Some(parent))?;
                if let Some(o) = open.last() {
                    let (_, local) = Self::split_qname(&o.qname).unwrap_or((None, &o.qname));
                    return Err(self.err(
                        XML_ERR_TAG_NOT_FINISHED,
                        format!("Premature end of data in tag {local}"),
                    ));
                }
                return Ok(safe);
            }
            // Without the whole of a construct in hand we cannot tell what it
            // is, so stop here and wait for more input.
            if stop_at_eof && self.incomplete_construct() {
                return Ok(safe);
            }
            if self.starts_with(b"</") {
                self.flush_chars(Some(parent))?;
                // Our own end tag closes the innermost open element; when
                // nothing is open it belongs to the caller.
                match open.pop() {
                    Some(o) => {
                        let r = self.close_element(&o);
                        self.recycle_qname(o);
                        r?;
                        // Streaming starts with the root already open, so an
                        // empty stack means the root just closed and the
                        // epilogue is the driver's job.
                        if stop_when_empty && open.is_empty() {
                            return Ok(self.pos);
                        }
                        parent = open.last().map(|f| f.elem).unwrap_or(outer);
                        continue;
                    }
                    None => return Ok(safe),
                }
            }
            if self.starts_with(b"<!--") {
                self.flush_chars(Some(parent))?;
                self.pos += 4;
                self.col += 4;
                self.parse_comment(Some(parent))?;
                continue;
            }
            if self.starts_with(b"<![CDATA[") {
                self.flush_chars(Some(parent))?;
                self.pos += 9;
                self.col += 9;
                self.parse_cdata(Some(parent))?;
                continue;
            }
            if self.starts_with(b"<?") {
                self.flush_chars(Some(parent))?;
                self.pos += 2;
                self.col += 2;
                self.parse_pi(Some(parent), false)?;
                continue;
            }
            let lead = self.peek_byte();
            if lead == Some(b'<') {
                self.flush_chars(Some(parent))?;
                if let Some(o) = self.open_element(parent)? {
                    parent = o.elem;
                    open.push(o);
                }
                continue;
            }
            if lead == Some(b'&') {
                // A CHARACTER reference is character data by definition -- it
                // cannot introduce markup -- so it belongs in the run it sits
                // in, not in a text node of its own.
                //
                // Flushing around it split `&#65; &#66;` into three nodes, and
                // the middle one was whitespace-only, so XML_PARSE_NOBLANKS
                // deleted it: `A B` came back as `AB`. Losing a space between
                // two character references is silent text corruption. It also
                // costs a node and an allocation per reference.
                //
                // A named reference ends the run, so a handler gets its text
                // in a `characters` call of its own, and its replacement can
                // contain markup. In the tree the text joins what is around
                // it all the same (#118).
                let is_charref = self.input.get(self.pos + 1) == Some(&b'#');
                if is_charref {
                    let c = self.parse_char_ref()?;
                    self.char_buf.push(c);
                    self.char_buf_from_reference = true;
                } else if let Some((text, len)) = self.predefined_reference() {
                    self.flush_run(Some(parent), true)?;
                    if !self.no_tree {
                        self.doc.elements_with_entity_refs.insert(parent);
                    }
                    self.pos += len;
                    self.col += len as u32;
                    self.char_buf.push_str(text);
                    self.may_join = true;
                    self.flush_chars(Some(parent))?;
                    self.may_join = true;
                } else {
                    self.flush_run(Some(parent), true)?;
                    let raw = self.reference_raw_value();
                    // When the replacement is going to be re-parsed anyway,
                    // expanding it first is both wasted work and wrong: the
                    // expander does not know about CDATA, so `<!ENTITY e
                    // "<![CDATA[&foo;]]>">` had it chasing an entity that the
                    // section makes literal text.
                    let will_splice = raw
                        .as_deref()
                        .is_some_and(|r| r.contains('<') || r.contains('&'))
                        && !self.no_tree;
                    let repl = if will_splice {
                        self.consume_reference()?;
                        String::new()
                    } else {
                        self.parse_reference()?
                    };
                    // Replacement text containing markup has to become NODES.
                    // It was inserted as text and escaped on the way out, so
                    // `<!ENTITY e "<b>x</b>">` put the literal string
                    // `&lt;b&gt;x&lt;/b&gt;` in the tree: structure lost, and
                    // DTD validation saw character data where an element was
                    // declared.
                    // Only a DTD-declared entity whose STORED text holds
                    // markup is re-parsed. The predefined five produce literal
                    // characters, and splicing those as markup broke every
                    // document that so much as mentions `&lt;`.
                    // '&' as well as '<': `<!ENTITY e "&#38;">` stores a bare
                    // ampersand, and a bare ampersand in content is an error,
                    // not text. Re-parsing the replacement is what says so.
                    // The element contained a reference, whatever it expanded
                    // to -- including nothing, which leaves no node to see.
                    if !self.no_tree {
                        self.doc.elements_with_entity_refs.insert(parent);
                    }
                    if will_splice {
                        self.splice_entity(raw.as_deref().unwrap(), parent)?;
                    } else {
                        // NOT marked as referenced text. An entity whose value
                        // IS whitespace contributes ignorable whitespace --
                        // `<!ENTITY space " ">` and `<!ENTITY space "&#32;">`
                        // are both valid in element-only content, because the
                        // reference is replaced by its content. It is a
                        // character reference standing in the DOCUMENT that is
                        // character data, and that case is marked where it is
                        // read, or by the sub-parse when an entity's
                        // replacement text contains one literally.
                        self.char_buf.push_str(&repl);
                        self.may_join = true;
                        // Blank or not, it came by a reference.
                        self.flush_run(Some(parent), true)?;
                        self.may_join = true;
                    }
                }
                continue;
            }
            if self.starts_with(b"]]>") {
                return Err(self.err(XML_ERR_MISPLACED_CDATA_END, "Misplaced CDATA end"));
            }
            // Character data is the bulk of most documents and is almost all
            // ordinary ASCII. Take it in one run: one bounds test and one
            // push_str instead of a decode, two peeks and a push per character.
            // A non-ASCII character starts no run.
            if self.input.get(self.pos).is_some_and(|b| *b < 0x80) {
                let start = self.pos;
                let mut i = start;
                let mut end = self.input.len().min(start.saturating_add(self.run_cap));
                loop {
                    let input = &self.input[..end];
                    while i < input.len() {
                        let b = input[i];
                        let plain = b == 0x09 || (0x20..0x80).contains(&b);
                        if !plain || b == b'<' || b == b'&' || b == b']' {
                            break;
                        }
                        i += 1;
                    }
                    if i < end || end == self.input.len() {
                        break;
                    }
                    // Polled while it is read, then copied once.
                    self.poll_now()?;
                    end = self.input.len().min(end.saturating_add(self.run_cap));
                }
                if i > start {
                    // A line takes its end along. Not a very long one: the
                    // polls at the top count turns, not bytes.
                    let line_end = i - start < 4096 && self.input.get(i) == Some(&b'\n');
                    // Every byte in the run is ASCII and a legal XML character.
                    if let Some(run) = self.slice_str(start, i + usize::from(line_end)) {
                        self.char_buf.push_str(run);
                        self.pos = start + run.len();
                        if line_end {
                            self.line += 1;
                            self.col = 1;
                        } else {
                            self.col += run.len() as u32;
                        }
                        continue;
                    }
                }
            }
            let c = self.bump_char()?.unwrap();
            if !xml_is_char(c as u32) {
                return Err(self.err(XML_ERR_INVALID_CHAR, "Invalid character"));
            }
            self.char_buf.push(c);
        }
    }

    fn parse_misc(&mut self, parent: NodeId) -> Result<(), XmlError> {
        loop {
            if self.watch {
                self.poll()?;
            }
            self.skip_s()?;
            if self.starts_with(b"<!--") {
                self.pos += 4;
                self.col += 4;
                self.parse_comment(Some(parent))?;
                continue;
            }
            if self.starts_with(b"<?") {
                self.pos += 2;
                self.col += 2;
                self.parse_pi(Some(parent), false)?;
                continue;
            }
            break;
        }
        Ok(())
    }

    /// Everything before the root element's start tag: BOM, XML declaration,
    /// misc, doctype. Split out so the push parser can reach the root without
    /// committing to parse the whole document in one go.
    fn parse_prolog(&mut self) -> Result<(), XmlError> {
        if self.starts_with(&[0xef, 0xbb, 0xbf]) {
            self.pos += 3;
        }
        self.sax.set_document_locator();
        self.sax.start_document();
        self.started = true;

        // XMLDecl must be at the start (after BOM). `<?xml-stylesheet` is a PI.
        if self.starts_with(b"<?xml") {
            let save_pos = self.pos;
            let save_col = self.col;
            let save_line = self.line;
            self.pos += 5;
            self.col += 5;
            match self.peek_byte() {
                Some(b) if b < 0x80 && crate::chvalid::xml_is_blank(b as u32) => {
                    self.parse_xml_decl_rest()?;
                }
                _ => {
                    self.pos = save_pos;
                    self.col = save_col;
                    self.line = save_line;
                    self.pos += 2;
                    self.col += 2;
                    self.parse_pi(Some(NodeId::DOCUMENT), false)?;
                }
            }
        }

        self.parse_misc(NodeId::DOCUMENT)?;
        if self.starts_with(b"<!DOCTYPE") {
            self.pos += 9;
            self.col += 9;
            // Polled while its end is looked for, and then per declaration:
            // one literal in it is read in one pass.
            self.skip_doctype()?;
            self.parse_misc(NodeId::DOCUMENT)?;
        }

        if self.peek_byte() != Some(b'<') {
            return Err(self.err(XML_ERR_DOCUMENT_EMPTY, "Document is empty"));
        }
        Ok(())
    }

    /// Everything after the root element: trailing misc, then end-of-document.
    fn parse_epilog(&mut self) -> Result<(), XmlError> {
        self.parse_misc(NodeId::DOCUMENT)?;
        self.skip_s()?;
        if !self.eof() {
            return Err(self.err(
                XML_ERR_EXTRA_CONTENT,
                "Extra content at the end of the document",
            ));
        }
        // A handler that asked to stop on the root's end tag still stopped
        // the parse, as xmlStopParser does from any callback.
        if self.watch && self.sax.stop_requested() {
            return Err(self.err(XML_ERR_USER_STOP, "Parser stopped"));
        }
        self.sax.end_document();
        Ok(())
    }
}

fn parse_doc(
    buffer: &[u8],
    url: Option<&str>,
    encoding: Option<&str>,
    options: i32,
    sax: &mut dyn SaxHandler,
    cfg: ParseCfg<'_>,
) -> Result<XmlDoc, XmlError> {
    with_thread_pools(|pools| parse_doc_pooled(buffer, url, encoding, options, sax, cfg, pools))
}

thread_local! {
    /// What the last one-shot parse on this thread grew, so the next
    /// [`xml_read_memory`] or [`xml_sax_parse_memory`] starts from it as an
    /// [`XmlSaxParser`] does (#80). Taken for the length of a parse: a handler
    /// that parses again from inside a callback gets empty buffers, not these.
    static THREAD_POOLS: std::cell::Cell<Option<ParsePools>> =
        const { std::cell::Cell::new(None) };
}

/// The most a thread keeps between one-shot parses (#80). The 202 XML parts
/// of four PPTX files leave 12 KiB; a document with a long text run or
/// attribute value leaves more, and its buffers are freed as before.
const THREAD_POOL_MAX_BYTES: usize = 64 * 1024;

/// Run a one-shot parse on this thread's pools. Starting each parse from
/// empty buffers was 26 of the 43 allocations a fresh SAX parse of a PPTX
/// part made (#80).
fn with_thread_pools<R>(parse: impl FnOnce(&mut ParsePools) -> R) -> R {
    let mut pools = THREAD_POOLS
        .try_with(std::cell::Cell::take)
        .ok()
        .flatten()
        .unwrap_or_default();
    let result = parse(&mut pools);
    if pools.held_bytes() <= THREAD_POOL_MAX_BYTES {
        // Fails only while the thread is exiting; the pools are dropped then.
        let _ = THREAD_POOLS.try_with(|c| c.set(Some(pools)));
    }
    result
}

/// [`parse_doc`] starting from, and leaving behind, `pools` (#80).
fn parse_doc_pooled(
    buffer: &[u8],
    _url: Option<&str>,
    encoding: Option<&str>,
    options: i32,
    sax: &mut dyn SaxHandler,
    cfg: ParseCfg<'_>,
    pools: &mut ParsePools,
) -> Result<XmlDoc, XmlError> {
    if cfg.settings.interrupt.is_some_and(|i| i.is_interrupted()) {
        return Err(rusty_xml_core::interrupted_error());
    }
    // The shared byte entry (#71); a transcoding pass polls the interrupt in
    // blocks (#70).
    let from = EncFrom::of(buffer, encoding, options);
    let (converted, enc_name) = rusty_xml_core::decode_input(
        buffer,
        encoding,
        from.sniffs_declaration(options),
        cfg.settings.interrupt,
    )?;
    parse_utf8(&converted, (from, enc_name), options, sax, cfg, pools)
}

/// How a document's decoder was chosen, which decides the encoding it reports
/// (libxml2's `xmlGetActualEncoding`, #84).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EncFrom {
    /// The caller's `encoding` argument named one we decode.
    Override,
    /// A BOM, or UTF-16 or UCS-4 initial bytes.
    Detected,
    /// `XML_PARSE_IGNORE_ENC`, nothing detected: UTF-8.
    Ignored,
    /// The declaration's `encoding`, or UTF-8 without one.
    Declaration,
}

impl EncFrom {
    fn of(buffer: &[u8], encoding: Option<&str>, options: i32) -> EncFrom {
        if rusty_xml_core::encoding_override(encoding).is_some() {
            EncFrom::Override
        } else if rusty_xml_core::xml_detect_char_encoding(buffer)
            != rusty_xml_core::XmlCharEncoding::None
            && !buffer.starts_with(b"<?xm")
        {
            EncFrom::Detected
        } else if (options & XML_PARSE_IGNORE_ENC) != 0 {
            EncFrom::Ignored
        } else {
            EncFrom::Declaration
        }
    }

    /// Whether the declaration's `encoding` may choose the decoder: never
    /// after an override or under `XML_PARSE_IGNORE_ENC`.
    fn sniffs_declaration(self, options: i32) -> bool {
        match self {
            EncFrom::Declaration => true,
            EncFrom::Detected => (options & XML_PARSE_IGNORE_ENC) == 0,
            EncFrom::Override | EncFrom::Ignored => false,
        }
    }
}

/// The encoding a finished document reports, given how its decoder was
/// chosen and that decoder's name. One rule for the one-shot and the
/// streaming push parse (#84).
fn settle_encoding(
    doc: &mut XmlDoc,
    (from, used): (EncFrom, Option<&str>),
    sax: &mut dyn SaxHandler,
) {
    match from {
        // The decoder's name, "UTF-8" for a UTF-8 override, whatever the
        // declaration said.
        EncFrom::Override => doc.encoding = used.map(str::to_string),
        // libxml2 reports none: the declaration was not used.
        EncFrom::Ignored => doc.encoding = None,
        EncFrom::Detected | EncFrom::Declaration => match (&doc.encoding, used) {
            (None, Some(n)) => {
                if !n.eq_ignore_ascii_case("UTF-8") && !n.eq_ignore_ascii_case("US-ASCII") {
                    doc.encoding = Some(n.to_string());
                }
            }
            (Some(declared), Some(detected)) => {
                // A byte-order mark is evidence and a declaration is a
                // claim; when they disagree the document is broken, and we
                // were saying nothing at all. C reports it and carries on,
                // so we report it and carry on -- a UTF-16 file declaring
                // utf-8 is exactly the kind of thing that bites the next
                // program along.
                if !encodings_agree(declared, detected) {
                    let msg =
                        format!("Encoding '{declared}' doesn't match auto-detected '{detected}'");
                    sax.error(&msg);
                    doc.warnings.push(msg);
                }
            }
            _ => {}
        },
    }
}

fn parse_utf8(
    buffer: &[u8],
    enc: (EncFrom, Option<&str>),
    options: i32,
    sax: &mut dyn SaxHandler,
    cfg: ParseCfg<'_>,
    pools: &mut ParsePools,
) -> Result<XmlDoc, XmlError> {
    let options = options | XML_PARSE_NONET | XML_PARSE_NO_XXE;
    let ParsePools {
        ns,
        stack,
        char_buf,
        raw_vals,
        raw,
        sax: sax_pool,
        qname_pool,
        open,
    } = std::mem::take(pools);
    let mut p = Parser {
        input: buffer,
        src: std::str::from_utf8(buffer).ok(),
        pos: 0,
        line: 1,
        col: 1,
        options,
        old10: (options & XML_PARSE_OLD10) != 0,
        depth: 0,
        ns_stack: ns,
        sax,
        // Reserving a full arena is the dominant cost of a no-tree parse --
        // pre-allocating a tree only to leave it empty.
        doc: XmlDoc::with_node_capacity(
            Some("1.0"),
            if (options & XML_PARSE_NO_TREE) != 0 {
                // No element node is created in this mode (#52), so there is
                // nothing to reserve for: `len / 32` committed up to 32 MiB for
                // a document that would never use it. The document node only,
                // so the end of the parse has nothing to shrink (#80).
                1
            } else {
                rusty_xml_core::arena::xml_reserve(buffer)
                    .min(node_reserve_cap(&cfg.settings))
                    .max(4)
            },
        ),
        stack,
        char_buf,
        char_buf_from_reference: false,
        may_join: false,
        run_cap: run_cap(&cfg.settings),
        no_tree: (options & XML_PARSE_NO_TREE) != 0,
        recover: (options & XML_PARSE_RECOVER) != 0,
        ampl: Ampl::new(cfg.settings.max_amplification),
        ent_depth: 0,
        watch: watches(&cfg),
        counts: counts(&cfg.settings),
        first_gate: first_attr_gate(&cfg.settings),
        interrupt: cfg.settings.interrupt.map(InterruptPoll::new),
        interrupted: false,
        depth_cap: xml_depth_cap(&cfg.settings, options),
        node_cap: cfg.settings.node_cap(),
        attr_cap: cfg.settings.attribute_cap(),
        scan_hint: None,
        scratch_raw: Some(relifetime(raw)),
        scratch_sax: Some(sax_pool),
        qname_pool,
        raw_vals,
        open_pool: open,
        started: false,
    };
    let result = p.parse_document();
    *pools = p.take_pools();
    match result {
        Ok(()) => {
            apply_dtd_defaults(
                &mut p.doc,
                buffer.len(),
                options,
                p.node_cap,
                p.interrupt.as_mut(),
            )?;
            normalize_tokenized_attrs(&mut p.doc);
            settle_encoding(&mut p.doc, enc, p.sax);
            // The arena was reserved from the markup; give back what it overshot.
            rusty_xml_core::arena::finish(&mut p.doc);
            // Once more at the end: a document of fewer tokens than one poll
            // interval was only ever checked on entry, and a cancel during
            // the last ones returned `Ok` (#109).
            p.poll_now()?;
            Ok(p.doc)
        }
        Err(e) => {
            if p.started {
                p.sax.end_document();
            }
            if (options & XML_PARSE_RECOVER) != 0 && !p.interrupted {
                // Hand back everything parsed before the failure. One bad byte
                // in a large document used to cost the caller all of it. The
                // error goes on the tree too, or a caller of the read
                // functions could not tell a truncated tree from a whole one
                // (#46).
                p.sax.error(&e.message);
                record_fatal(&mut p.doc, &e);
                if let Some(slot) = cfg.recovered {
                    slot.set(Some(e));
                }
                return Ok(p.doc);
            }
            Err(e)
        }
    }
}

fn apply_dtd_defaults(
    doc: &mut XmlDoc,
    input_len: usize,
    options: i32,
    node_cap: usize,
    mut poll: Option<&mut InterruptPoll<'_>>,
) -> Result<(), XmlError> {
    // Completing attributes from ATTLIST defaults is opt-in, as it is in C:
    // libxml2 does it for XML_PARSE_DTDATTR (xmllint --dtdattr) and not
    // otherwise -- not even for --valid. We did it unconditionally, so every
    // document with an ATTLIST default came back with attributes libxml2 would
    // not have added, which is a visible difference in the serialized output.
    if (options & XML_PARSE_DTDATTR) == 0 {
        return Ok(());
    }
    // The common cases -- no DTD, or a DTD carrying no ATTLIST default -- cost
    // nothing now. Testing before the clone matters: cloning the DTD copies
    // every entity and declaration in it.
    match &doc.dtd {
        None => return Ok(()),
        Some(d) => {
            if !d.attributes.values().any(|a| a.default_value.is_some()) {
                return Ok(());
            }
        }
    }
    // Defaulted attributes are an amplification vector: 13 KB with 200 ATTLIST
    // defaults expanded to 402,002 nodes (~74 MB) before this bound existed.
    // libxml2 caps entity amplification for the same reason. The budget is
    // generous enough that a real DTD never reaches it.
    // Sized from measurement, not taste: a real DTD-heavy document runs about
    // 0.18 defaulted attributes per input byte, while the amplification cases
    // run 12-30 per byte -- two orders of magnitude apart. One per input byte
    // sits in the gap, with a floor so small documents are never penalised and
    // a ceiling so a huge one cannot walk past it.
    let mut budget = input_len.clamp(65_536, 5_000_000);
    let dtd = match doc.dtd.clone() {
        Some(d) => d,
        None => return Ok(()),
    };
    // Group the defaults by element name once. The previous form rescanned
    // every declaration for every element in the document, and allocated the
    // element's name each time round.
    let mut by_elem: std::collections::HashMap<&str, Vec<(&str, &str)>> =
        std::collections::HashMap::new();
    for ((elem, aname), ad) in &dtd.attributes {
        if let Some(v) = &ad.default_value {
            by_elem
                .entry(elem.as_str())
                .or_default()
                .push((aname.as_str(), v.as_str()));
        }
    }
    // dtd.attributes is a HashMap with a randomly seeded hasher, so without
    // this the defaulted attributes serialised in a DIFFERENT ORDER ON EVERY
    // RUN of the same binary. Any signature or digest over the saved tree --
    // C14N included -- has to be reproducible.
    for list in by_elem.values_mut() {
        list.sort_unstable_by(|a, b| a.0.cmp(b.0));
    }
    let n = doc.len();
    for i in 0..n {
        let id = NodeId(i as u32);
        if doc.kind(id) != NodeKind::Element {
            continue;
        }
        // A walk over every element, after the parse loop but inside an
        // interruptible call: ticked like the loop it follows (#70).
        if let Some(p) = poll.as_deref_mut() {
            p.tick().map_err(|_| rusty_xml_core::interrupted_error())?;
        }
        let Some(list) = by_elem.get(doc.name(id)) else {
            continue;
        };
        // `xml_get_prop` and `xml_set_prop` walk the attributes, once each per
        // default: a list past `ATTR_SCAN_MAX` looks the element's own names
        // up in a set and appends instead (#112).
        let wide: Option<std::collections::HashSet<String>> =
            (list.len() > ATTR_SCAN_MAX).then(|| {
                doc.attrs(id)
                    .filter(|&a| doc.prefix(a).is_none())
                    .map(|a| doc.name(a).to_string())
                    .collect()
            });
        for (aname, v) in list.iter() {
            let missing = match &wide {
                None => doc.xml_get_prop(id, aname).is_none(),
                Some(own) => !own.contains(*aname),
            };
            if missing {
                if budget == 0 {
                    return Err(XmlError::new(
                        XML_ERR_INTERNAL_ERROR,
                        "Maximum attribute-default amplification exceeded",
                        0,
                        0,
                    ));
                }
                budget -= 1;
                if doc.len() >= node_cap {
                    return Err(XmlError::new(
                        XML_ERR_RESOURCE_LIMIT,
                        too_many_nodes(node_cap),
                        0,
                        0,
                    ));
                }
                doc.add_attr(id, aname, None, v);
            }
        }
    }
    Ok(())
}

/// Does this text hold an ampersand that does not begin a reference?
///
/// Entity replacement text is inserted into an attribute value verbatim, so a
/// bare ampersand in it is exactly as illegal there as it is in content.
fn has_bare_ampersand(s: &str) -> bool {
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c != '&' {
            continue;
        }
        if it.peek() == Some(&'#') {
            it.next();
            let hex = it.peek() == Some(&'x');
            if hex {
                it.next();
            }
            let mut any = false;
            while let Some(&d) = it.peek() {
                if (hex && d.is_ascii_hexdigit()) || (!hex && d.is_ascii_digit()) {
                    any = true;
                    it.next();
                } else {
                    break;
                }
            }
            if !any || it.next() != Some(';') {
                return true;
            }
            continue;
        }
        let mut any = false;
        while let Some(&d) = it.peek() {
            if crate::chvalid::xml_is_name_char(d as u32, false) {
                any = true;
                it.next();
            } else {
                break;
            }
        }
        if !any || it.next() != Some(';') {
            return true;
        }
    }
    false
}

/// Attribute-value normalization for the tokenized types (XML 1.0 3.3.3).
///
/// A value whose declared type is anything but CDATA has its leading and
/// trailing space discarded and its internal runs collapsed to one space each.
/// We did none of it, so `id="  x  y  "` stayed `  x  y  ` where C reports
/// `x y` -- a different value for the same document, on any document with a
/// DTD that declares a non-CDATA attribute.
///
/// Not gated on XML_PARSE_DTDATTR: this is normalization, not defaulting, and
/// libxml2 does it whether or not you ask for defaults.
fn normalize_tokenized_attrs(doc: &mut XmlDoc) {
    let Some(dtd) = doc.dtd.as_ref() else { return };
    // Element QName to the QNames of its attributes declared other than CDATA.
    let mut tokenized: std::collections::HashMap<&str, std::collections::HashSet<&str>> =
        Default::default();
    for ((e, a), d) in &dtd.attributes {
        if d.att_type != "CDATA" {
            tokenized.entry(e.as_str()).or_default().insert(a.as_str());
        }
    }
    // The common case is a DTD with no tokenized attribute at all.
    if tokenized.is_empty() {
        return;
    }

    let mut edits: Vec<(NodeId, String)> = Vec::new();
    let mut prefixed = String::new();
    let mut attr_qname = String::new();
    doc.walk(
        NodeId::DOCUMENT,
        |x| {
            if doc.kind(x) != NodeKind::Element {
                return Walk::Skip;
            }
            let Some(first) = doc.first_attr(x) else {
                return Walk::Descend;
            };
            let elem = match doc.prefix(x) {
                None => doc.name(x),
                Some(p) => {
                    prefixed.clear();
                    prefixed.push_str(p);
                    prefixed.push(':');
                    prefixed.push_str(doc.name(x));
                    &prefixed
                }
            };
            let Some(names) = tokenized.get(elem) else {
                return Walk::Descend;
            };
            let mut a = Some(first);
            while let Some(at) = a {
                let v = doc.content(at);
                // Space-separated, not whitespace-separated. XML 1.0
                // 3.3.3 turns LITERAL tab/newline into a space during
                // normalization, but a character reference contributes
                // its character unchanged -- so a referenced tab is
                // still a tab here and belongs to the token around it.
                // Splitting on it merged two tokens out of one.
                if (v.starts_with(' ') || v.ends_with(' ') || v.contains("  "))
                    && names.contains(match doc.prefix(at) {
                        None => doc.name(at),
                        Some(p) => {
                            attr_qname.clear();
                            attr_qname.push_str(p);
                            attr_qname.push(':');
                            attr_qname.push_str(doc.name(at));
                            &attr_qname
                        }
                    })
                {
                    let norm = v
                        .split(' ')
                        .filter(|t| !t.is_empty())
                        .collect::<Vec<_>>()
                        .join(" ");
                    edits.push((at, norm));
                }
                a = doc.next_sibling(at);
            }
            Walk::Descend
        },
        |_| {},
    );
    for (at, v) in edits {
        doc.node_mut(at).content = v.into();
    }
}

/// Do a declared encoding and an auto-detected one describe the same thing?
///
/// Only the family matters: a byte-order mark can say UTF-16BE where the
/// declaration says UTF-16, and those agree. UTF-8 against UTF-16 does not.
fn encodings_agree(declared: &str, detected: &str) -> bool {
    fn family(n: &str) -> &'static str {
        // Compared ASCII case-insensitively: an uppercased copy of each name
        // was two allocations per parse that declares an encoding (#80).
        let starts = |p: &str| {
            n.as_bytes()
                .get(..p.len())
                .is_some_and(|h| h.eq_ignore_ascii_case(p.as_bytes()))
        };
        if starts("UTF-16") || starts("UTF16") {
            "16"
        } else if starts("UTF-32") || starts("UTF32") {
            "32"
        } else if starts("UTF-8") || starts("UTF8") || n.eq_ignore_ascii_case("US-ASCII") {
            "8"
        } else {
            "other"
        }
    }
    let (d, a) = (family(declared), family(detected));
    d == a || d == "other" || a == "other"
}

#[cfg(test)]
mod name_table_tests {
    use super::{ascii_name_table, ASCII_NAME};
    use crate::chvalid::{xml_is_name_char, xml_is_name_start_char};

    #[test]
    fn ascii_table_matches_the_character_classes_in_both_editions() {
        assert_eq!(ASCII_NAME, ascii_name_table());
        for c in 0u32..128 {
            for old10 in [false, true] {
                assert_eq!(
                    ASCII_NAME[c as usize] & 1 != 0,
                    xml_is_name_start_char(c, old10),
                    "start {c:#x} old10 {old10}"
                );
                assert_eq!(
                    ASCII_NAME[c as usize] & 2 != 0,
                    xml_is_name_char(c, old10),
                    "name {c:#x} old10 {old10}"
                );
            }
        }
    }
}

#[cfg(test)]
mod chvalid_tests {
    use crate::xml_is_char;
    use std::path::PathBuf;

    #[test]
    fn xml_is_char_matches_c_bmp_dump() {
        let mut p = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        p.pop();
        p.pop();
        p.push("corpora");
        p.push("xmlIsChar-bmp.bin");
        if !p.exists() {
            return;
        }
        let dump = std::fs::read(&p).expect("corpora/xmlIsChar-bmp.bin");
        assert_eq!(dump.len(), 65536);
        for i in 0u32..=0xffff {
            let want = dump[i as usize] != 0;
            let got = xml_is_char(i);
            assert_eq!(got, want, "xml_is_char({i:#x}) = {got}, C dump = {want}");
        }
    }
}
