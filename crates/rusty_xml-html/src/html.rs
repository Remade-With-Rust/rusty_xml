//! HTML parser: libxml2 2.15 `HTMLparser.c` with default options (not
//! `HTML_PARSE_HTML5`), tokenizer and tree construction both.
//!
//! The tree is built the way libxml2 builds it: a stack of open elements on
//! which `html`, `head` and `body` are ordinary entries, `htmlCheckImplied`
//! inserting them, `htmlAutoClose` popping whatever the `htmlStartClose` table
//! says a new start tag ends, and `htmlAutoCloseOnClose` letting an end tag
//! close only elements of lower `htmlEndPriority`. Raw-text elements (`script`,
//! `style`, `title`, `textarea`, ...) take their content in libxml2's data
//! modes, and character references follow its legacy-name and attribute rules.
//!
//! Element names are interned to a small [`Tag`](crate::html_tags::Tag) when
//! read, so the per-tag table questions are a load and a bit test rather than
//! libxml2's `bsearch` + `strcmp`.
//!
//! Every formulation here was chosen on deterministic instruction counts
//! (callgrind Ir, parse only, two corpora: 25 stress fragments x20 and 197
//! real pages from three HTML generators). The numbers are in
//! `docs/html-ir-campaign.md`; the losing arms are recorded beside each choice.

use std::borrow::Cow;

use rusty_xml_tree::{Interrupt, InterruptPoll, NodeId, NodeKind, ParseSettings, XmlDoc};

use crate::html_entities::{decode_html, Nul};
use crate::html_scan::{self as scan, Never};
use crate::html_tags::{self as tags, Tag, BODY, HEAD, HTML, P, UNKNOWN};
use rusty_xml_core::attr_dup::{WideSeen, ATTR_SCAN_MAX};
use rusty_xml_core::XmlError;
use rusty_xml_sax::{SaxAttr, SaxHandler, StopGate};

/// libxml2 `htmlParserOption` bits we honour.
pub const HTML_PARSE_NOIMPLIED: i32 = 1 << 13;
pub const HTML_PARSE_NONET: i32 = 1 << 11;
/// libxml2's `HTML_PARSE_IGNORE_ENC`, the same bit as `XML_PARSE_IGNORE_ENC`:
/// ignore a `<meta>` charset and read the bytes with the fallback (#84).
pub const HTML_PARSE_IGNORE_ENC: i32 = rusty_xml_core::XML_PARSE_IGNORE_ENC;

/// libxml2's HTML nesting cap (`nodePush`): an element that would sit
/// deeper is refused and the parse stops there (#48).
pub const HTML_MAX_DEPTH_DEFAULT: u32 = 256;
/// The cap under `XML_PARSE_HUGE` (libxml2's `HTML_PARSE_HUGE`, the same bit).
pub const HTML_MAX_DEPTH_HUGE: u32 = 2048;

/// The HTML nesting cap in stack entries: [`HTML_MAX_DEPTH_DEFAULT`], or
/// [`HTML_MAX_DEPTH_HUGE`] under `XML_PARSE_HUGE`, unless the settings set one.
fn html_depth_cap(settings: &ParseSettings<'_>, options: i32) -> usize {
    settings.depth_cap(
        HTML_MAX_DEPTH_DEFAULT as usize,
        HTML_MAX_DEPTH_HUGE as usize,
        (options & rusty_xml_core::XML_PARSE_HUGE) != 0,
    )
}

/// `htmlInsertMode`.
const INSERT_INITIAL: u8 = 1;
const INSERT_IN_HEAD: u8 = 3;
const INSERT_IN_BODY: u8 = 10;

/// libxml2's two script-escape states, past `DATA_SCRIPT`.
pub(crate) const DATA_SCRIPT_ESC1: u8 = 5;
pub(crate) const DATA_SCRIPT_ESC2: u8 = 6;

/// libxml2 truncates names to `HTML_PARSER_BUFFER_SIZE` bytes.
const MAX_NAME: usize = 100;

/// A name holding an uppercase letter or a NUL: ASCII lowercased, NUL to
/// U+FFFD. Out of line on purpose. Inlined, it made every call of
/// `Parser::name` dearer, including the ones that borrow the name as it
/// stands, and whether the compiler inlined it changed with unrelated edits.
#[inline(never)]
fn fold_name(s: &str) -> String {
    let mut s = s.to_ascii_lowercase();
    if s.contains('\0') {
        s = s.replace('\0', "\u{fffd}");
    }
    s
}

/// What a byte means inside a name: it ends one, it ends an attribute's name,
/// or the name has to be folded.
const NAME_END: u8 = 1;
const NAME_END_ATTR: u8 = 2;
const NAME_FOLD: u8 = 4;

static NAME_CLASS: [u8; 256] = {
    let mut t = [0; 256];
    let mut c = 0;
    while c < 256 {
        t[c] = match c as u8 {
            b'/' | b'>' | b' ' | b'\t' | b'\n' | 0x0c | b'\r' => NAME_END | NAME_END_ATTR,
            b'=' => NAME_END_ATTR,
            0 | b'A'..=b'Z' => NAME_FOLD,
            _ => 0,
        };
        c += 1;
    }
    t
};

/// `IS_WS_HTML`.
#[inline]
pub(crate) fn is_ws(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | 0x0c | b'\r')
}

/// `htmlIsBooleanAttr`: written without a value, these take their own name.
/// Always inlined: with two callers the compiler left it out of line, which
/// cost the ordinary tag 0.05% parse Ir on real pages.
#[inline(always)]
fn is_boolean_attr(name: &str) -> bool {
    matches!(
        name,
        "checked"
            | "compact"
            | "declare"
            | "defer"
            | "disabled"
            | "ismap"
            | "multiple"
            | "nohref"
            | "noresize"
            | "noshade"
            | "nowrap"
            | "readonly"
            | "selected"
    )
}

/// `htmlReadMemory`.
#[doc(alias = "htmlReadMemory")]
pub fn html_read_memory(
    buffer: &[u8],
    url: Option<&str>,
    encoding: Option<&str>,
    options: i32,
) -> Result<XmlDoc, XmlError> {
    html_read(buffer, url, encoding, options, &ParseSettings::new())
}

/// Parse HTML, delivering SAX events to `sax`: `xml_sax_parse_memory` for
/// HTML (libxml2's `htmlNewSAXParserCtxt` with a handler of its own, #111).
///
/// The events are the tree's, in the order it is built: an implied `html`,
/// `head` or `body` and an element closed by another's start tag get start and
/// end events like any other. Script, style and other raw text arrive through
/// [`SaxHandler::cdata_block`], the doctype through
/// [`SaxHandler::internal_subset`] (an empty name when it has none). One run of text can arrive in several
/// [`SaxHandler::characters`] calls.
///
/// With `XML_PARSE_NO_TREE` no tree is built: the parser holds the open
/// elements only, and the returned [`XmlDoc`] has the doctype and the warnings
/// but no nodes. Without it the tree comes too, as from [`html_read_memory`].
///
/// An attribute written without a value has `value_input_off: None`; every
/// other attribute has `Some`. Its `value` is what the tree holds: empty, or
/// the attribute's own name for a boolean one (`checked`). The offset is into
/// the decoded text, after newlines are normalized.
///
/// The handler can stop the parse with [`SaxHandler::stop_requested`], as for
/// XML.
///
/// ```
/// use rusty_xml_html::html_sax_parse_memory;
/// use rusty_xml_sax::{SaxAttr, SaxHandler};
///
/// struct Links(Vec<String>);
/// impl SaxHandler for Links {
///     fn start_element_ns(&mut self, name: &str, _: Option<&str>, _: Option<&str>,
///                         _: &[(Option<String>, String)], attrs: &[SaxAttr], _: i32) {
///         if name == "a" {
///             self.0.extend(attrs.iter().filter(|a| a.local == "href").map(|a| a.value.clone()));
///         }
///     }
/// }
///
/// let mut links = Links(Vec::new());
/// let page = b"<p><a href=one>1</a> <a href='two'>2</a>";
/// html_sax_parse_memory(page, None, rusty_xml_core::XML_PARSE_NO_TREE, &mut links).unwrap();
/// assert_eq!(links.0, ["one", "two"]);
/// ```
pub fn html_sax_parse_memory(
    buffer: &[u8],
    encoding: Option<&str>,
    options: i32,
    sax: &mut dyn SaxHandler,
) -> Result<XmlDoc, XmlError> {
    html_sax_parse_memory_with(buffer, encoding, options, sax, &ParseSettings::new())
}

/// [`html_sax_parse_memory`] with [`ParseSettings`], used as
/// [`html_read_memory_with`] uses them. Without a tree there are no nodes to
/// count, so `max_nodes` is not used under `XML_PARSE_NO_TREE`.
pub fn html_sax_parse_memory_with(
    buffer: &[u8],
    encoding: Option<&str>,
    options: i32,
    sax: &mut dyn SaxHandler,
    settings: &ParseSettings<'_>,
) -> Result<XmlDoc, XmlError> {
    let tree = (options & rusty_xml_core::XML_PARSE_NO_TREE) == 0;
    html_read_into(
        buffer,
        encoding,
        options,
        settings,
        Events(StopGate::new(sax)),
        tree,
    )
}

/// [`html_read_memory`] with [`ParseSettings`]: the nesting cap and an
/// optional interrupt. HTML has no entities, so `max_amplification` is not
/// used.
///
/// The nesting cap counts `html` and `body`:
/// - `max_depth` 0 (the default): libxml2's, [`HTML_MAX_DEPTH_DEFAULT`] (256),
///   or [`HTML_MAX_DEPTH_HUGE`] (2048) when the options carry `XML_PARSE_HUGE`.
/// - A positive value: that cap.
/// - A negative value (`-1`): no cap.
///
/// An element that would sit deeper than the cap is dropped and the parse
/// stops, keeping the tree built so far, as libxml2 does. The error
/// (`XML_ERR_RESOURCE_LIMIT`, 114, libxml2's "Excessive depth in document"
/// message) is recorded in [`XmlDoc::warnings`].
///
/// With an interrupt, the parse polls it about every 16 KiB of input, inside
/// a long attribute list too, and once more at the end. It fails with
/// `XML_ERR_USER_STOP` (111) once it fires; not interrupted, it returns
/// exactly what [`html_read_memory`] returns.
///
/// ```
/// use rusty_xml_html::{html_read_memory_with, ParseSettings};
///
/// let deep = format!("{}x", "<div>".repeat(300));
/// // libxml2's cap: 254 divs under html and body, then the parse stops.
/// let doc = html_read_memory_with(deep.as_bytes(), None, None, 0, &ParseSettings::new()).unwrap();
/// assert!(doc.warnings[0].contains("Excessive depth in document: 256"));
/// // No cap.
/// let all = ParseSettings::new().with_max_depth(-1);
/// let doc = html_read_memory_with(deep.as_bytes(), None, None, 0, &all).unwrap();
/// assert!(doc.warnings.is_empty());
/// ```
pub fn html_read_memory_with(
    buffer: &[u8],
    url: Option<&str>,
    encoding: Option<&str>,
    options: i32,
    settings: &ParseSettings<'_>,
) -> Result<XmlDoc, XmlError> {
    html_read(buffer, url, encoding, options, settings)
}

fn html_read(
    buffer: &[u8],
    url: Option<&str>,
    encoding: Option<&str>,
    options: i32,
    settings: &ParseSettings<'_>,
) -> Result<XmlDoc, XmlError> {
    let _ = url;
    html_read_into(buffer, encoding, options, settings, Quiet, true)
}

/// Where a parse sends events. The parser is compiled once per sink, so the
/// tree-only parse has no trace of them.
trait Sink {
    const ON: bool;
    fn sax(&mut self) -> &mut dyn SaxHandler;
}

/// The tree alone.
struct Quiet;

impl Sink for Quiet {
    const ON: bool = false;
    fn sax(&mut self) -> &mut dyn SaxHandler {
        unreachable!("only called when ON")
    }
}

/// The caller's handler, which can stop the parse.
struct Events<'h>(StopGate<'h>);

impl Sink for Events<'_> {
    const ON: bool = true;
    fn sax(&mut self) -> &mut dyn SaxHandler {
        // The gate's own lifetime is shorter than `'h`; that is all the
        // parser needs.
        &mut self.0
    }
}

/// The parse behind every entry. `tree`: build it (always so without events).
fn html_read_into<S: Sink>(
    buffer: &[u8],
    encoding: Option<&str>,
    options: i32,
    settings: &ParseSettings<'_>,
    sink: S,
    tree: bool,
) -> Result<XmlDoc, XmlError> {
    let interrupt = settings.interrupt;
    if interrupt.is_some_and(|i| i.is_interrupted()) {
        return Err(interrupted());
    }
    // A BOM, the `encoding` argument or a leading `<?xm` decide the encoding
    // up front. Otherwise libxml2 decides as it parses: a `<meta>` charset, or
    // a guess at the first non-ASCII byte (`html_encoding`, #27).
    let undeclared = encoding.is_none()
        && rusty_xml_core::xml_detect_char_encoding(buffer)
            == rusty_xml_core::XmlCharEncoding::None
        && !buffer.starts_with(&[0x1f, 0x8b]);
    // Borrowed and validated once. Copying the input and re-validating it
    // lossily cost +6.5% / +21.9% parse Ir (fragments / pages).
    let text = if undeclared {
        crate::html_encoding::decode(buffer, (options & HTML_PARSE_IGNORE_ENC) != 0, interrupt)?
    } else {
        // The shared byte entry (#71), polling a transcoding pass in blocks.
        // An XML declaration's `encoding` is never read: libxml2's HTML
        // parser takes a leading `<?xm` as UTF-8 (#84).
        let (bytes, _) = rusty_xml_core::decode_input(buffer, encoding, false, interrupt)?;
        utf8_cow(bytes, interrupt)?
    };
    let (mut has_cr, mut has_nul, mut lt) = (false, false, 0);
    for (i, block) in text.as_bytes().chunks(SCAN_BLOCK).enumerate() {
        if i > 0 && interrupt.is_some_and(|i| i.is_interrupted()) {
            return Err(interrupted());
        }
        let (cr, nul, n) = scan_cr_nul(block);
        has_cr |= cr;
        has_nul |= nul;
        lt += n;
    }
    let text = if has_cr {
        Cow::Owned(normalize_newlines(&text, interrupt)?)
    } else {
        text
    };
    html_parse_str(&text, options, has_nul, settings, lt, sink, tree)
}

fn interrupted() -> XmlError {
    rusty_xml_core::interrupted_error()
}

/// Input bytes of the scan in front of the parser between two polls. It runs
/// at memory speed, so the block is larger than one inside a token (#117).
const SCAN_BLOCK: usize = 256 * 1024;

/// Does the input contain a CR, a NUL, and how many `<`? Fixed 64-byte blocks
/// with no exit inside, so the compare-and-or loop vectorizes. It replaced a
/// memchr gate for CR plus a NUL memchr in every text run and attribute value:
/// those cost +2.0% / +6.0% parse Ir, because memchr pays per byte value and
/// per call. Without a NUL in the input, no run needs a NUL policy at all.
///
/// The `<` count sizes the node arena (#49). It rides the same loads for
/// 0.22 Ir per byte; a separate counting pass cost +13.4% pages parse Ir.
fn scan_cr_nul(b: &[u8]) -> (bool, bool, usize) {
    let (mut cr, mut nul) = (0u8, 0u8);
    let mut lt = 0usize;
    let mut blocks = b.chunks_exact(64);
    for blk in &mut blocks {
        let (mut c, mut z, mut l) = (0u8, 0u8, 0u8);
        for &x in blk {
            c |= u8::from(x == b'\r');
            z |= u8::from(x == 0);
            l += u8::from(x == b'<');
        }
        cr |= c;
        nul |= z;
        lt += usize::from(l);
    }
    for &x in blocks.remainder() {
        cr |= u8::from(x == b'\r');
        nul |= u8::from(x == 0);
        lt += usize::from(x == b'<');
    }
    (cr != 0, nul != 0, lt)
}

/// `htmlReadDoc`.
#[doc(alias = "htmlReadDoc")]
pub fn html_read_doc(
    cur: &str,
    url: Option<&str>,
    encoding: Option<&str>,
    options: i32,
) -> Result<XmlDoc, XmlError> {
    html_read_memory(cur.as_bytes(), url, encoding, options)
}

/// `htmlReadFile`.
#[doc(alias = "htmlReadFile")]
pub fn html_read_file(
    filename: &str,
    encoding: Option<&str>,
    options: i32,
) -> Result<XmlDoc, XmlError> {
    let b = std::fs::read(filename).map_err(|e| XmlError::new(4, e.to_string(), 0, 0))?;
    html_read_memory(&b, Some(filename), encoding, options)
}

/// Validate once, borrowing when the bytes are already UTF-8. The fast
/// validator only falls back to the lossy one when there is something to fix.
fn utf8_cow<'b>(
    bytes: Cow<'b, [u8]>,
    interrupt: Option<&dyn Interrupt>,
) -> Result<Cow<'b, str>, XmlError> {
    Ok(match bytes {
        Cow::Borrowed(b) => match std::str::from_utf8(b) {
            Ok(s) => Cow::Borrowed(s),
            Err(_) => Cow::Owned(rusty_xml_core::utf8_lossy(b, interrupt)?),
        },
        Cow::Owned(v) => match String::from_utf8(v) {
            Ok(s) => Cow::Owned(s),
            Err(e) => Cow::Owned(rusty_xml_core::utf8_lossy(e.as_bytes(), interrupt)?),
        },
    })
}

/// CRLF and lone CR to LF. libxml2 does this in every tokenizer state that
/// keeps text (character data, attribute values, comments, raw text); inside a
/// name a CR is whitespace either way. One pass up front is therefore the same
/// result. Called only when the input has a CR.
///
/// A block at a time, polling `interrupt` in between (#117). Line ends that
/// follow each other are converted without a new search for each.
fn normalize_newlines(s: &str, interrupt: Option<&dyn Interrupt>) -> Result<String, XmlError> {
    let b = s.as_bytes();
    let mut out = String::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if i > 0 && interrupt.is_some_and(|i| i.is_interrupted()) {
            return Err(interrupted());
        }
        let mut to = scan::block_end::<InterruptPoll<'_>>(s, i);
        // Not between the two bytes of a CRLF.
        if b[to - 1] == b'\r' && b.get(to) == Some(&b'\n') {
            to += 1;
        }
        while let Some(k) = s[i..to].find('\r') {
            out.push_str(&s[i..i + k]);
            i += k;
            while i < to && b[i] == b'\r' {
                out.push('\n');
                i += if b.get(i + 1) == Some(&b'\n') { 2 } else { 1 };
            }
        }
        out.push_str(&s[i..to]);
        i = to;
    }
    Ok(out)
}

fn html_parse_str<S: Sink>(
    text: &str,
    options: i32,
    has_nul: bool,
    settings: &ParseSettings<'_>,
    lt: usize,
    sink: S,
    tree: bool,
) -> Result<XmlDoc, XmlError> {
    let interrupt = settings.interrupt;
    let max_depth = html_depth_cap(settings, options);
    let node_cap = if tree {
        settings.node_cap()
    } else {
        usize::MAX
    };
    // Sized from the markup, two nodes per `<` (#49): an element, its
    // attributes and the text after it, against end tags that make none.
    // Real pages run 1.3-2.3 nodes per `<` while their bytes per node vary
    // 26x (scripts, inline SVG), so this reserves about 1.2x what a page
    // uses where one node per 10 bytes reserved 2-3x on documentation and
    // up to 25x on script-heavy pages, committed up front, and the shrink
    // below then copied the tree out of it: parse Ir -0.5% / -1.7%. Never
    // more than one node per 2 bytes, the densest markup gets (`<i>x<i>x`,
    // `<a b c>`), so input made of `<` reserves no more than a real tree of
    // its size could fill; capping at the old guess instead cost the dense
    // fragments +5.4%. The slack is released once the tree is built (#22).
    // 17/8 rather than 2 (#62): at 2, 428 of 1,017 real pages just overflowed
    // the reserve and doubled the arena, copying it; at 2.125 274 do, and a
    // page that just overflowed peaks at 2.4 MiB of commit instead of 5.7.
    let mut doc = XmlDoc::with_node_capacity(
        Some("1.0"),
        if tree {
            // Under a node cap, the cap and room for the token that passes it.
            rusty_xml_core::arena::reserve(text.len(), lt, 17, 8)
                .min(node_cap.saturating_add(256))
                .max(4)
        } else {
            4
        },
    );
    doc.encoding = Some("HTML".into());
    // Mark it as an HTML document so the serializer can tell: C emits the
    // doctype where XML would emit a declaration.
    doc.node_mut(NodeId::DOCUMENT).kind = NodeKind::HtmlDocument;
    let mut p = Parser {
        sink,
        tree,
        free: Vec::new(),
        value_offs: Vec::new(),
        sax_attrs: Vec::new(),
        n_sax: 0,
        user_stop: false,
        node_cap,
        max_attributes: settings.attribute_cap(),
        attr_room: settings.attribute_cap().min(node_cap),
        src: text,
        b: text.as_bytes(),
        pos: 0,
        doc,
        stack: Vec::new(),
        insert: INSERT_INITIAL,
        depth: 0,
        mode: 0,
        noimplied: (options & HTML_PARSE_NOIMPLIED) != 0,
        attrs: Vec::new(),
        has_nul,
        interrupt: interrupt.map(InterruptPoll::new),
        limit: 0,
        stopped: false,
        deep: None,
        max_depth,
        deep_at: DEEP.min(max_depth.saturating_add(1)),
        halted: false,
    };
    p.limit = p.next_limit();
    if S::ON {
        p.sink.sax().set_document_locator();
        p.sink.sax().start_document();
        p.after_event();
    }
    p.document();
    if p.doc.len() > p.node_cap && !p.halted {
        p.halt_nodes();
    }
    if S::ON {
        if !p.stopped {
            p.truncate_open(0);
        }
        // Stopped or not, as for XML (libxml2's `disableSAX = 2`).
        p.sink.sax().end_document();
        if p.user_stop && !p.stopped {
            return Err(XmlError::new(
                rusty_xml_core::XML_ERR_USER_STOP,
                "Parser stopped",
                0,
                0,
            ));
        }
    }
    if p.stopped {
        return Err(interrupted());
    }
    if S::ON && !tree {
        // The arena held the open elements; hand back a document without them.
        let mut doc = XmlDoc::with_node_capacity(Some("1.0"), 1);
        doc.node_mut(NodeId::DOCUMENT).kind = NodeKind::HtmlDocument;
        doc.encoding = p.doc.encoding.take();
        doc.dtd = p.doc.dtd.take();
        doc.warnings = std::mem::take(&mut p.doc.warnings);
        p.doc = doc;
    }
    rusty_xml_core::arena::finish(&mut p.doc);
    // Once more at the end: an interrupt that fired during the last token
    // used to be missed, and the call returned `Ok` (#109).
    if interrupt.is_some_and(|i| i.is_interrupted()) {
        return Err(interrupted());
    }
    Ok(p.doc)
}

#[derive(Clone, Copy)]
struct Open {
    node: NodeId,
    tag: Tag,
}

/// Input bytes parsed between two polls of an interruptible parse.
const POLL_BYTES: usize = 16 * 1024;

/// Attributes of one wide tag added to the tree between two polls (#109).
const ATTR_POLL: usize = 4096;

/// Stack depth at which the open-element stack gets an index.
///
/// libxml2 caps HTML nesting at 256 (2048 with `XML_PARSE_HUGE`), so its
/// linear scans of the stack stay cheap. This parser keeps that cap by
/// default (#48) but lets a caller raise or remove it, and with no cap the
/// same scans made an end tag that matches nothing, or a stray `<body>`, cost
/// the whole depth: 80,000 unmatched end tags under 80,000 open elements took
/// 3.8 s (#41). Below this depth the scans are faster than any index.
const DEEP: usize = 256;

/// End priorities in use (`tags::end_priority`), one slot each.
const PRI_SLOTS: [u8; 8] = [100, 150, 160, 170, 180, 190, 200, 220];

fn pri_slot(p: u8) -> usize {
    PRI_SLOTS.iter().position(|&x| x == p).unwrap_or(0)
}

/// Where each tag, unknown name and end priority sits on a deep stack: the
/// positions of its open elements, the top one last.
struct DeepIndex {
    by_tag: Vec<Vec<u32>>,
    by_name: std::collections::HashMap<String, Vec<u32>>,
    by_pri: [Vec<u32>; 8],
}

impl DeepIndex {
    fn build(stack: &[Open], doc: &XmlDoc) -> Self {
        let mut d = DeepIndex {
            by_tag: vec![Vec::new(); tags::NT],
            by_name: std::collections::HashMap::new(),
            by_pri: Default::default(),
        };
        for (i, o) in stack.iter().enumerate() {
            d.push(i, *o, doc);
        }
        d
    }

    fn push(&mut self, i: usize, o: Open, doc: &XmlDoc) {
        let i = i as u32;
        if o.tag == UNKNOWN {
            self.by_name
                .entry(doc.name(o.node).to_string())
                .or_default()
                .push(i);
        } else {
            self.by_tag[o.tag as usize].push(i);
        }
        self.by_pri[pri_slot(tags::end_priority(o.tag))].push(i);
    }

    fn pop(&mut self, o: Open, doc: &XmlDoc) {
        if o.tag == UNKNOWN {
            if let Some(v) = self.by_name.get_mut(doc.name(o.node)) {
                v.pop();
            }
        } else {
            self.by_tag[o.tag as usize].pop();
        }
        self.by_pri[pri_slot(tags::end_priority(o.tag))].pop();
    }

    fn top_of(&self, tag: Tag, name: &str) -> Option<usize> {
        let v = if tag == UNKNOWN {
            self.by_name.get(name)?
        } else {
            &self.by_tag[tag as usize]
        };
        v.last().map(|&i| i as usize)
    }

    fn has(&self, tag: Tag) -> bool {
        !self.by_tag[tag as usize].is_empty()
    }

    /// Is there an element above `at` whose end priority exceeds `pri`?
    fn higher_above(&self, at: usize, pri: u8) -> bool {
        PRI_SLOTS
            .iter()
            .zip(&self.by_pri)
            .any(|(&p, v)| p > pri && v.last().is_some_and(|&i| i as usize > at))
    }
}

struct Parser<'a, S: Sink> {
    sink: S,
    /// Build the tree; read through [`Parser::builds`], constant without
    /// events.
    tree: bool,
    /// Without a tree: element nodes whose elements closed, for the next ones.
    /// The open elements still need a name each.
    free: Vec<NodeId>,
    /// With events: where each of `attrs`' values starts, `None` for one
    /// written without a value.
    value_offs: Vec<Option<usize>>,
    /// The attributes of the start event; `[..n_sax]` are this tag's, the rest
    /// keep their buffers (#52).
    sax_attrs: Vec<SaxAttr>,
    n_sax: usize,
    /// The handler asked to stop.
    user_stop: bool,
    /// [`ParseSettings::max_nodes`]; `usize::MAX` for none.
    node_cap: usize,
    /// [`ParseSettings::max_attributes`]; `usize::MAX` for none.
    max_attributes: usize,
    /// The most attributes the next tag may have: `max_attributes`, or what
    /// `node_cap` had left at the last poll.
    attr_room: usize,
    src: &'a str,
    b: &'a [u8],
    pos: usize,
    doc: XmlDoc,
    /// libxml2's name stack and SAX2's node stack, which move together.
    stack: Vec<Open>,
    /// `ctxt->html`.
    insert: u8,
    /// Misplaced html/head/body start tags whose end tags are to be ignored.
    depth: u32,
    /// `ctxt->endCheckState`: the data mode the next character data is in.
    mode: u8,
    noimplied: bool,
    /// Reused across start tags.
    attrs: Vec<(Cow<'a, str>, Option<Cow<'a, str>>)>,
    /// The input has a NUL somewhere; without one, no run needs scanning.
    has_nul: bool,
    /// Polled through the same [`InterruptPoll`] as the XML parser (#71), but
    /// on a cadence of input bytes, not ticks: a tick counter on every token
    /// cost +3% parse Ir (#47), where a position bound costs nothing.
    interrupt: Option<InterruptPoll<'a>>,
    /// Where the content loop stops to poll the interrupt: the end of the
    /// input without one, so the plain parse pays nothing per token and the
    /// loop is compiled once for both paths.
    limit: usize,
    /// The interrupt fired.
    stopped: bool,
    /// Present only while the stack is deep; see [`DEEP`].
    deep: Option<Box<DeepIndex>>,
    /// The nesting cap in stack entries; `usize::MAX` for none (#48).
    max_depth: usize,
    /// Stack length at which a push takes the cold path: [`DEEP`] for the
    /// index, lower for a cap below it, 0 once halted. One compare against a
    /// field keeps the cap off the common path.
    deep_at: usize,
    /// The cap was hit: libxml2's `xmlHaltParser`. Nothing more is added.
    halted: bool,
}

/// Run a scan of one token with the parser's interrupt: the plain one without
/// (#117). `Err` once the interrupt has fired, which the caller answers with
/// [`Parser::stop_in_token`].
macro_rules! polled {
    ($self:ident, |$p:ident| $scan:expr) => {
        match &$self.interrupt {
            None => {
                let $p = &Never;
                $scan
            }
            Some($p) => $scan,
        }
    };
}

impl<'a, S: Sink> Parser<'a, S> {
    #[inline(always)]
    fn builds(&self) -> bool {
        !S::ON || self.tree
    }

    /// After a callback: a handler that asked to stop ends the content loop
    /// at the next token, and the gate keeps every event from it until then.
    fn after_event(&mut self) {
        if self.sink.sax().stop_requested() {
            self.user_stop = true;
            self.limit = 0;
        }
    }

    /// Where the content loop next stops to poll. A byte of markup makes at
    /// most one node per two bytes, so under a node cap the distance is what
    /// the cap has left: the loop cannot pass the cap unseen by more than one
    /// token, and nothing is checked per token (#110).
    fn next_limit(&self) -> usize {
        let mut step = usize::MAX;
        if self.interrupt.is_some() {
            step = POLL_BYTES;
        }
        if self.node_cap != usize::MAX {
            step = step.min(self.node_cap.saturating_sub(self.doc.len()).max(1));
        }
        self.pos.saturating_add(step).min(self.b.len())
    }

    /// The NUL policy for a run: none to apply when the input has no NUL.
    #[inline]
    fn nul(&self, want: Nul) -> Nul {
        if self.has_nul {
            want
        } else {
            Nul::Keep
        }
    }

    #[inline]
    fn peek(&self, k: usize) -> Option<u8> {
        self.b.get(self.pos + k).copied()
    }

    #[inline]
    fn skip_blanks(&mut self) {
        while self.pos < self.b.len() && is_ws(self.b[self.pos]) {
            self.pos += 1;
        }
    }

    fn is_doctype(&self) -> bool {
        self.b
            .get(self.pos + 2..self.pos + 9)
            .is_some_and(|k| k.eq_ignore_ascii_case(b"DOCTYPE"))
    }

    // ---- document and content (htmlParseDocument, htmlParseContent) ----

    /// Poll the interrupt and move `limit` on by [`POLL_BYTES`]; true once
    /// it has fired.
    #[cold]
    #[inline(never)]
    fn poll(&mut self) -> bool {
        // Once it has fired it stays fired, whatever a later poll would say.
        if self.halted || self.stopped || self.user_stop {
            return true;
        }
        if self.node_cap != usize::MAX {
            if self.doc.len() > self.node_cap {
                self.halt_nodes();
                return true;
            }
            self.attr_room = self.max_attributes.min(self.node_cap - self.doc.len());
        }
        if let Some(p) = &self.interrupt {
            if p.check().is_err() {
                self.stop_in_token();
                return true;
            }
        }
        self.limit = self.next_limit();
        false
    }

    /// The interrupt fired, perhaps part way through a token, which is
    /// dropped: nothing more is added and no event is sent for it.
    #[cold]
    #[inline(never)]
    fn stop_in_token(&mut self) {
        self.stopped = true;
        self.halted = true;
        self.deep_at = 0;
        self.limit = 0;
    }

    fn document(&mut self) {
        self.skip_blanks();
        while self.peek(0) == Some(b'<') {
            if self.pos >= self.limit && self.poll() {
                return;
            }
            match self.peek(1) {
                Some(b'!') => {
                    if self.b[self.pos..].starts_with(b"<!--") {
                        self.pos += 4;
                        self.comment(false);
                    } else if self.is_doctype() {
                        self.doctype(true);
                    } else {
                        self.pos += 2;
                        self.comment(true);
                    }
                }
                Some(b'?') => {
                    self.pos += 1;
                    self.comment(true);
                }
                _ => break,
            }
            self.skip_blanks();
        }
        self.content();
    }

    fn content(&mut self) {
        loop {
            self.content_until_limit();
            if self.pos >= self.b.len() || self.poll() {
                return;
            }
        }
    }

    #[inline(always)]
    fn content_until_limit(&mut self) {
        while self.pos < self.limit {
            if self.mode != 0 || self.b[self.pos] != b'<' {
                self.char_data();
                continue;
            }
            match self.peek(1) {
                Some(b'/') => self.end_tag(),
                Some(b'!') => {
                    if self.is_doctype() {
                        self.doctype(false);
                    } else if self.b[self.pos..].starts_with(b"<!--") {
                        self.pos += 4;
                        self.comment(false);
                    } else {
                        self.pos += 2;
                        self.comment(true);
                    }
                }
                Some(b'?') => {
                    self.pos += 1;
                    self.comment(true);
                }
                Some(c) if c.is_ascii_alphabetic() => self.element(),
                _ => {
                    self.pos += 1;
                    self.start_char_data();
                    self.append_unless_halted(Cow::Borrowed("<"));
                }
            }
        }
    }

    // ---- the stack (htmlnamePush, htmlAutoClose, htmlCheckImplied) ----

    fn top(&self) -> Option<Open> {
        self.stack.last().copied()
    }

    fn top_tag(&self) -> Option<Tag> {
        self.stack.last().map(|o| o.tag)
    }

    /// Create an element under the current node (the document if none) and
    /// make it current.
    #[inline]
    fn open(&mut self, name: &str, tag: Tag) -> NodeId {
        let el = if self.builds() {
            let el = self.doc.xml_new_node(None, name);
            let parent = self.top().map_or(NodeId::DOCUMENT, |o| o.node);
            self.doc.xml_add_child(parent, el);
            el
        } else if let Some(el) = self.free.pop() {
            self.doc.node_mut(el).name = name.into();
            el
        } else {
            self.doc.alloc(NodeKind::Element, name)
        };
        if tag == HEAD && self.insert < INSERT_IN_HEAD {
            self.insert = INSERT_IN_HEAD;
        }
        if tag == BODY && self.insert < INSERT_IN_BODY {
            self.insert = INSERT_IN_BODY;
        }
        self.push_open(Open { node: el, tag });
        el
    }

    #[inline]
    fn push_open(&mut self, o: Open) {
        self.stack.push(o);
        // One compare on the common path: the index and the cap both start
        // at or past `deep_at`, so a shallower stack can skip every arm.
        if self.stack.len() >= self.deep_at {
            self.push_deep(o);
        }
    }

    #[cold]
    #[inline(never)]
    fn push_deep(&mut self, o: Open) {
        if self.halted || self.stack.len() > self.max_depth {
            return self.refuse_open(o);
        }
        if self.stack.len() < DEEP {
            return;
        }
        if let Some(d) = self.deep.as_mut() {
            d.push(self.stack.len() - 1, o, &self.doc);
        } else {
            self.deep = Some(Box::new(DeepIndex::build(&self.stack, &self.doc)));
        }
    }

    /// libxml2's `nodePush` past `maxDepth`: the element is unlinked and
    /// freed, the error is raised once, and the parser halts. The element was
    /// never indexed, so it leaves the stack directly.
    #[cold]
    #[inline(never)]
    fn refuse_open(&mut self, o: Open) {
        self.stack.pop();
        self.doc.xml_unlink_node(o.node);
        if self.halted {
            return;
        }
        self.halt(format!(
            "Excessive depth in document: {}, use XML_PARSE_HUGE option",
            self.stack.len()
        ));
    }

    /// Past [`ParseSettings::max_nodes`].
    #[cold]
    #[inline(never)]
    fn halt_nodes(&mut self) {
        self.halt(rusty_xml_core::too_many_nodes(self.node_cap));
    }

    /// libxml2's `xmlHaltParser` at a resource limit: nothing more is added,
    /// and the error goes on the tree built so far.
    #[cold]
    #[inline(never)]
    fn halt(&mut self, message: String) {
        self.halted = true;
        self.deep_at = 0;
        self.limit = 0;
        let before = &self.b[..self.pos];
        let line = 1 + before.iter().filter(|&&c| c == b'\n').count();
        let col = self.pos
            - before
                .iter()
                .rposition(|&c| c == b'\n')
                .map_or(0, |i| i + 1)
            + 1;
        let e = XmlError::new(
            rusty_xml_core::XML_ERR_RESOURCE_LIMIT,
            message,
            u32::try_from(line).unwrap_or(u32::MAX),
            u32::try_from(col).unwrap_or(u32::MAX),
        );
        rusty_xml_core::record_fatal(&mut self.doc, &e);
        if S::ON {
            self.sink.sax().error(&e.message);
            self.after_event();
        }
    }

    #[inline]
    fn pop_open(&mut self) {
        if let Some(o) = self.stack.pop() {
            if self.deep.is_some() {
                self.pop_deep(o);
            }
            if S::ON {
                self.sink
                    .sax()
                    .end_element_ns(self.doc.name(o.node), None, None);
                if !self.tree {
                    self.free.push(o.node);
                }
                self.after_event();
            }
        }
    }

    #[cold]
    #[inline(never)]
    fn pop_deep(&mut self, o: Open) {
        if let Some(d) = self.deep.as_mut() {
            d.pop(o, &self.doc);
            // Hysteresis: hovering around DEEP does not rebuild per tag.
            if self.stack.len() < DEEP / 2 {
                self.deep = None;
            }
        }
    }

    fn truncate_open(&mut self, at: usize) {
        if self.deep.is_none() && !S::ON {
            self.stack.truncate(at);
            return;
        }
        while self.stack.len() > at {
            self.pop_open();
        }
    }

    /// Is an element with this (known) tag open?
    fn is_open(&self, tag: Tag) -> bool {
        match &self.deep {
            Some(d) => d.has(tag),
            None => self.stack.iter().any(|o| o.tag == tag),
        }
    }

    fn open_implied(&mut self, tag: Tag) {
        self.open(tags::tag_name(tag), tag);
        if S::ON {
            self.n_sax = 0;
            self.start_event(tags::tag_name(tag));
        }
    }

    /// The start event of the element just opened, unless a cap refused it.
    fn start_event(&mut self, name: &str) {
        if self.halted {
            return;
        }
        self.sink
            .sax()
            .start_element_ns(name, None, None, &[], &self.sax_attrs[..self.n_sax], 0);
        self.after_event();
    }

    /// `htmlAutoClose`. One bit test per open element popped. libxml2's own
    /// shape -- `bsearch` over (old, new) name pairs, a linear `strcmp` scan
    /// for end priority, `bsearch` for the element row -- measured +23.1% /
    /// +15.1% parse Ir against these tables.
    fn auto_close(&mut self, new: Tag) {
        while let Some(o) = self.top() {
            if !tags::start_closes(new, o.tag) {
                break;
            }
            self.pop_open();
        }
    }

    /// `htmlCheckImplied`.
    fn check_implied(&mut self, new: Tag) {
        if self.noimplied || new == HTML {
            return;
        }
        if self.stack.is_empty() {
            self.open_implied(HTML);
        }
        if new == BODY || new == HEAD {
            return;
        }
        if self.stack.len() <= 1 && tags::is_headish(new) {
            if self.insert >= INSERT_IN_HEAD {
                return;
            }
            self.open_implied(HEAD);
        } else if !tags::is_frameish(new) {
            if self.insert >= INSERT_IN_BODY {
                return;
            }
            if self.is_open(BODY) || self.is_open(HEAD) {
                return;
            }
            self.open_implied(BODY);
        }
    }

    /// `htmlStartCharData`: what non-blank text implies.
    fn start_char_data(&mut self) {
        if self.noimplied {
            return;
        }
        if self.top_tag() == Some(HEAD) {
            self.auto_close(P);
        }
        self.check_implied(P);
    }

    // ---- text ----

    /// `xmlSAX2Characters` / `xmlSAX2CDataBlock`: append to the current node,
    /// merging with a preceding node of the same kind. Dropped with no node.
    fn append(&mut self, s: Cow<'_, str>, kind: NodeKind) {
        if s.is_empty() {
            return;
        }
        let Some(top) = self.top() else { return };
        if S::ON {
            if kind == NodeKind::CData {
                self.sink.sax().cdata_block(&s);
            } else {
                self.sink.sax().characters(&s);
            }
            self.after_event();
            if !self.tree {
                return;
            }
        }
        if let Some(last) = self.doc.last_child(top.node) {
            if self.doc.kind(last) == kind {
                self.doc.node_mut(last).content.push_str(&s);
                return;
            }
        }
        // A decoded run reserves its raw length; give that back where the tree keeps it.
        let mut s = s;
        if let Cow::Owned(o) = &mut s {
            if o.capacity() >= 64 && o.len() <= o.capacity() / 2 {
                o.shrink_to_fit();
            }
        }
        let n = self.doc.alloc(kind, String::new());
        self.doc.node_mut(n).content = rusty_xml_tree::CompactString::from(s);
        self.doc.xml_add_child(top.node, n);
    }

    /// Text after `start_char_data`, whose implied element may have hit the
    /// nesting cap: a halted parser adds nothing (#48).
    fn append_unless_halted(&mut self, s: Cow<'_, str>) {
        if !self.halted {
            self.append(s, NodeKind::Text);
        }
    }

    /// `htmlCharDataSAXCallback` for ordinary text and RCDATA: leading blanks
    /// directly in html/head stay there; anything else implies a body.
    fn text(&mut self, s: Cow<'_, str>) {
        let top = self.top_tag();
        if top.is_none() || top == Some(HTML) || top == Some(HEAD) {
            let ws = s.bytes().take_while(|&c| is_ws(c)).count();
            if ws == s.len() {
                self.append(s, NodeKind::Text);
                return;
            }
            let rest = if ws > 0 {
                match s {
                    Cow::Borrowed(s) => {
                        let (blank, rest) = s.split_at(ws);
                        self.append(Cow::Borrowed(blank), NodeKind::Text);
                        Cow::Borrowed(rest)
                    }
                    Cow::Owned(mut blank) => {
                        let rest = blank.split_off(ws);
                        self.append(Cow::Borrowed(&blank), NodeKind::Text);
                        Cow::Owned(rest)
                    }
                }
            } else {
                s
            };
            self.start_char_data();
            self.append_unless_halted(rest);
            return;
        }
        self.append(s, NodeKind::Text);
    }

    /// `htmlParseCharData`.
    fn char_data(&mut self) {
        let start = self.pos;
        match self.mode {
            0 => {
                let Ok(end) = polled!(self, |p| scan::find(self.src, start, '<', p)) else {
                    return self.stop_in_token();
                };
                let end = end.unwrap_or(self.b.len());
                self.pos = end;
                let raw = &self.src[start..end];
                let nul = self.nul(Nul::Strip);
                let Ok(t) = polled!(self, |p| decode_html(raw, false, nul, p)) else {
                    return self.stop_in_token();
                };
                self.text(t);
            }
            tags::DATA_PLAINTEXT => {
                self.pos = self.b.len();
                let raw = &self.src[start..];
                let Ok(t) = polled!(self, |p| scan::decode_none(raw, self.has_nul, p)) else {
                    return self.stop_in_token();
                };
                self.append(t, NodeKind::CData);
            }
            mode => {
                let name = self.top_tag().map_or("", tags::tag_name).as_bytes();
                let found = polled!(self, |p| scan::scan_raw(self.src, start, name, mode, p));
                let Ok((end, complete)) = found else {
                    return self.stop_in_token();
                };
                self.pos = end;
                if complete {
                    self.mode = 0;
                }
                let raw = &self.src[start..end];
                if mode == tags::DATA_RCDATA {
                    let nul = self.nul(Nul::Replace);
                    let Ok(t) = polled!(self, |p| decode_html(raw, false, nul, p)) else {
                        return self.stop_in_token();
                    };
                    self.text(t);
                } else {
                    let Ok(t) = polled!(self, |p| scan::decode_none(raw, self.has_nul, p)) else {
                        return self.stop_in_token();
                    };
                    self.append(t, NodeKind::CData);
                }
            }
        }
    }

    // ---- markup ----

    /// `htmlParseHTMLName`: the first byte unconditionally, then up to `/`,
    /// `>`, blank (or `=` for an attribute). ASCII lowercased, NUL to U+FFFD.
    fn name(&mut self, attr: bool) -> Cow<'a, str> {
        let b = self.b;
        let start = self.pos;
        if start >= b.len() {
            return Cow::Borrowed("");
        }
        let mut i = start + 1;
        let end = if attr { NAME_END_ATTR } else { NAME_END };
        let mut classes = NAME_CLASS[usize::from(b[start])];
        while i < b.len() {
            let class = NAME_CLASS[usize::from(b[i])];
            if class & end != 0 {
                break;
            }
            classes |= class;
            i += 1;
        }
        let fold = classes & NAME_FOLD != 0;
        // The first byte may begin a multi-byte character; step to its end so
        // the slice stays on a boundary.
        while i < b.len() && !self.src.is_char_boundary(i) {
            i += 1;
        }
        self.pos = i;
        let mut end = i;
        if end - start > MAX_NAME {
            end = start + MAX_NAME;
            while !self.src.is_char_boundary(end) {
                end -= 1;
            }
        }
        let s = &self.src[start..end];
        if !fold {
            return Cow::Borrowed(s);
        }
        Cow::Owned(fold_name(s))
    }

    /// `htmlParseAttValue`'s extent: quoted to the matching quote, else to a
    /// blank or `>`.
    fn att_value_raw(&mut self) -> &'a str {
        let start = self.pos;
        match self.peek(0) {
            Some(q @ (b'"' | b'\'')) => {
                let from = start + 1;
                let Ok(end) = polled!(self, |p| scan::find(self.src, from, q as char, p)) else {
                    self.stop_in_token();
                    return &self.src[start..start];
                };
                let stop = end.unwrap_or(self.b.len());
                self.pos = end.map_or(stop, |e| e + 1);
                &self.src[from..stop]
            }
            _ => {
                let Ok(end) = polled!(self, |p| scan::unquoted_end(self.b, start, p)) else {
                    self.stop_in_token();
                    return &self.src[start..start];
                };
                self.pos = end;
                &self.src[start..end]
            }
        }
    }

    /// The attribute list of a start or end tag, up to `>`, `/>` or EOF.
    /// End tags parse and discard theirs.
    #[inline(always)]
    fn attributes(&mut self, keep: bool) {
        self.skip_blanks();
        if self.peek(0) != Some(b'>') {
            self.attribute_list(keep);
        }
    }

    /// Out of line: a tag without attributes does not pay for this frame.
    #[inline(never)]
    fn attribute_list(&mut self, keep: bool) {
        // Bounded like the content loop, by the next poll: one tag can be the
        // whole input (#109). The same one compare per attribute as before.
        while self.pos < self.limit || self.more_attributes() {
            match self.b[self.pos] {
                b'>' => break,
                b'/' => {
                    if self.peek(1) == Some(b'>') {
                        break;
                    }
                    self.pos += 1;
                    self.skip_blanks();
                    continue;
                }
                _ => {}
            }
            if keep && self.attrs.len() == self.attr_room {
                return self.refuse_attributes();
            }
            let name = self.name(true);
            self.skip_blanks();
            let nul = self.nul(Nul::Replace);
            let value = if self.peek(0) == Some(b'=') {
                self.pos += 1;
                self.skip_blanks();
                let raw = self.att_value_raw();
                Some(raw)
            } else {
                None
            };
            if S::ON && keep {
                self.value_offs
                    .push(value.map(|v| v.as_ptr() as usize - self.src.as_ptr() as usize));
            }
            if keep {
                let value = match value {
                    Some(raw) => match polled!(self, |p| decode_html(raw, true, nul, p)) {
                        Ok(v) => Some(v),
                        Err(_) => return self.stop_in_token(),
                    },
                    None => None,
                };
                self.attrs.push((name, value));
            }
            self.skip_blanks();
        }
    }

    /// At `limit` inside a tag: is there more to read? Not at the end of the
    /// input, nor once the parse is stopped or halted.
    #[cold]
    #[inline(never)]
    fn more_attributes(&mut self) -> bool {
        self.pos < self.b.len() && !self.poll()
    }

    /// One attribute too many for this tag: the parse stops here, and the tag
    /// is dropped with it (#110).
    #[cold]
    #[inline(never)]
    fn refuse_attributes(&mut self) {
        if self.attr_room == self.max_attributes {
            self.halt(rusty_xml_core::too_many_attributes(self.max_attributes));
        } else {
            self.halt_nodes();
        }
    }

    /// `htmlParseElementInternal` + `htmlParseStartTag`.
    fn element(&mut self) {
        self.mode = 0;
        self.pos += 1;
        let name = self.name(false);
        let tag = tags::tag_of(name.as_bytes());
        self.auto_close(tag);
        self.check_implied(tag);
        let mut discard = false;
        if tag == HTML && !self.stack.is_empty() {
            discard = true;
        }
        if tag == HEAD && self.stack.len() != 1 {
            discard = true;
        }
        if tag == BODY && self.is_open(BODY) {
            discard = true;
        }
        if discard {
            self.depth += 1;
        }
        self.attrs.clear();
        if S::ON {
            self.value_offs.clear();
            self.n_sax = 0;
        }
        self.attributes(true);
        if self.pos >= self.b.len() || self.halted {
            // A tag cut off by the end of input is dropped, and so is one a
            // cap stopped at.
            self.attrs.clear();
            return;
        }
        if !discard {
            let el = self.open(&name, tag);
            self.add_attributes(el);
            if S::ON {
                self.start_event(&name);
            }
        }
        let Some(top) = self.top() else { return };
        if self.b[self.pos..].starts_with(b"/>") {
            self.pos += 2;
            self.pop_open();
            return;
        }
        if self.b[self.pos] != b'>' {
            return;
        }
        self.pos += 1;
        if tags::is_empty(top.tag) {
            self.pop_open();
        } else {
            self.mode = tags::data_mode(top.tag);
        }
    }

    /// First occurrence of a name wins. A valueless attribute has no value
    /// (boolean ones take their own name). Deduplicating against the parsed
    /// list, then appending without a scan, beat probing the element's
    /// attributes in the arena by 0.3% / 0.1% parse Ir, and the old
    /// `xml_set_prop` (last wins, value = name) cost 1.0% / 0.9% more than both.
    /// Past `ATTR_SCAN_MAX` attributes `add_attributes_wide` takes over. The
    /// test comes before the buffer is taken, so the ordinary tag pays one
    /// comparison for it and nothing else.
    fn add_attributes(&mut self, el: NodeId) {
        if self.attrs.len() > ATTR_SCAN_MAX {
            return self.add_attributes_wide(el);
        }
        let attrs = std::mem::take(&mut self.attrs);
        for (i, (n, v)) in attrs.iter().enumerate() {
            if attrs[..i].iter().any(|(m, _)| m == n) {
                continue;
            }
            self.add_attribute(el, i, n, v);
        }
        // Hand the buffer back so its capacity is reused.
        self.attrs = attrs;
        self.attrs.clear();
    }

    /// `add_attributes` for a tag whose pairwise scan would be quadratic: a
    /// set finds the repeats, as `htmlAttrHashInsert` does. Names are
    /// attacker-chosen, so the set keeps the standard library's keyed hasher.
    #[cold]
    #[inline(never)]
    fn add_attributes_wide(&mut self, el: NodeId) {
        let attrs = std::mem::take(&mut self.attrs);
        let mut seen = WideSeen::with_capacity(attrs.len());
        for (i, (n, v)) in attrs.iter().enumerate() {
            if !seen.repeats(n.as_ref(), i, |j| attrs[j].0 == *n) {
                self.add_attribute(el, i, n, v);
            }
            if i % ATTR_POLL == ATTR_POLL - 1 && self.interrupt.is_some() && self.poll() {
                break;
            }
        }
        self.attrs = attrs;
        self.attrs.clear();
    }

    #[inline(always)]
    fn add_attribute(&mut self, el: NodeId, i: usize, n: &str, v: &Option<Cow<'a, str>>) {
        if S::ON {
            self.add_sax_attr(i, n, v.as_deref());
            if !self.tree {
                return;
            }
        }
        match v {
            Some(v) => {
                self.doc.add_attr(el, n, None, v);
            }
            None if is_boolean_attr(n) => {
                self.doc.add_attr(el, n, None, n);
            }
            None => {
                let id = self.doc.add_attr(el, n, None, "");
                self.doc.html_bare_attrs.push(id);
            }
        }
    }

    /// The `i`th attribute read, for the start event, with the value the tree
    /// gives it.
    fn add_sax_attr(&mut self, i: usize, n: &str, v: Option<&str>) {
        if self.n_sax == self.sax_attrs.len() {
            self.sax_attrs.push(SaxAttr {
                local: String::new(),
                prefix: None,
                uri: None,
                value: String::new(),
                value_input_off: None,
            });
        }
        let a = &mut self.sax_attrs[self.n_sax];
        a.local.clear();
        a.local.push_str(n);
        a.value.clear();
        a.value
            .push_str(v.unwrap_or(if is_boolean_attr(n) { n } else { "" }));
        a.value_input_off = self.value_offs[i];
        self.n_sax += 1;
    }

    /// `htmlParseEndTag` + `htmlAutoCloseOnClose`.
    fn end_tag(&mut self) {
        self.mode = 0;
        self.pos += 2;
        let Some(c) = self.peek(0) else {
            self.start_char_data();
            self.append_unless_halted(Cow::Borrowed("</"));
            return;
        };
        if c == b'>' {
            self.pos += 1;
            return;
        }
        if !c.is_ascii_alphabetic() {
            self.comment(true);
            return;
        }
        let name = self.name(false);
        self.attributes(false);
        match self.peek(0) {
            Some(b'>') => self.pos += 1,
            Some(b'/') if self.peek(1) == Some(b'>') => self.pos += 2,
            _ => return,
        }
        let tag = tags::tag_of(name.as_bytes());
        if self.depth > 0 && (tag == HTML || tag == BODY || tag == HEAD) {
            self.depth -= 1;
            return;
        }
        if let Some(d) = &self.deep {
            let Some(at) = d.top_of(tag, name.as_ref()) else {
                return;
            };
            if d.higher_above(at, tags::end_priority(tag)) {
                return;
            }
            self.truncate_open(at);
            return;
        }
        // Known elements match by tag; only unknown ones compare names.
        let same = |p: &Self, o: Open| {
            if tag == UNKNOWN {
                o.tag == tag && p.doc.name(o.node) == name.as_ref()
            } else {
                o.tag == tag
            }
        };
        let Some(at) = (0..self.stack.len())
            .rev()
            .find(|&i| same(self, self.stack[i]))
        else {
            return;
        };
        // A misplaced end tag only closes elements of lower or equal priority.
        // An index loop: `self.stack[at + 1..].iter().any(..)` measured +0.6%
        // parse Ir on pages, slice-iterator setup on every end tag.
        let pri = tags::end_priority(tag);
        #[allow(clippy::needless_range_loop, reason = "measured cheaper, as above")]
        for i in at + 1..self.stack.len() {
            if tags::end_priority(self.stack[i].tag) > pri {
                return;
            }
        }
        self.truncate_open(at);
    }

    /// `htmlParseComment`. A real comment ends at `-->` or `--!>`; a bogus one
    /// (`<!x>`, `<?x>`, `</ x>`) at the next `>`. Either runs to the end of
    /// input if unterminated, where a real one drops the start of a closer the
    /// input cut off (`-`, `--`, `--!`): libxml2's `htmlParseData` consumes
    /// those as a short terminator rather than keeping them as text.
    fn comment(&mut self, bogus: bool) {
        let start = self.pos;
        let len = self.b.len();
        let body: &'a str = if bogus {
            let Ok(end) = polled!(self, |p| scan::find(self.src, start, '>', p)) else {
                return self.stop_in_token();
            };
            self.pos = end.map_or(len, |e| e + 1);
            &self.src[start..end.unwrap_or(len)]
        } else if self.peek(0) == Some(b'>') {
            self.pos += 1;
            ""
        } else if self.b[start..].starts_with(b"->") {
            self.pos += 2;
            ""
        } else {
            let Ok(end) = polled!(self, |p| scan::comment_end(self.src, start, p)) else {
                return self.stop_in_token();
            };
            match end {
                Some((end, after)) => {
                    self.pos = after;
                    &self.src[start..end]
                }
                None => {
                    self.pos = len;
                    let rest = &self.src[start..];
                    rest.strip_suffix("--!")
                        .or_else(|| rest.strip_suffix("--"))
                        .or_else(|| rest.strip_suffix('-'))
                        .unwrap_or(rest)
                }
            }
        };
        let Ok(body) = polled!(self, |p| scan::decode_none(body, self.has_nul, p)) else {
            return self.stop_in_token();
        };
        if S::ON {
            self.sink.sax().comment(&body);
            self.after_event();
            if !self.tree {
                return;
            }
        }
        let n = self.doc.alloc(NodeKind::Comment, String::new());
        self.doc.node_mut(n).content = rusty_xml_tree::CompactString::from(body);
        let parent = self.top().map_or(NodeId::DOCUMENT, |o| o.node);
        self.doc.xml_add_child(parent, n);
    }

    /// `htmlParseDocTypeDecl`. `xmlSAX2InternalSubset` takes an HTML doctype
    /// only in the prolog, where a later one replaces an earlier one; past the
    /// first element it is parsed and dropped.
    fn doctype(&mut self, prolog: bool) {
        let start = self.pos + 9;
        let Ok(end) = polled!(self, |p| scan::find(self.src, start, '>', p)) else {
            return self.stop_in_token();
        };
        let body = &self.src[start..end.unwrap_or(self.b.len())];
        self.pos = end.map_or(self.b.len(), |e| e + 1);
        if prolog {
            let dtd = parse_html_doctype(body);
            if S::ON {
                self.sink.sax().internal_subset(
                    dtd.name.as_deref().unwrap_or(""),
                    dtd.public_id.as_deref(),
                    dtd.system_id.as_deref(),
                );
                self.after_event();
            }
            self.doc.dtd = Some(dtd);
        }
    }
}

/// Split the body of an HTML `<!DOCTYPE ...>` into name, public id, system id.
///
/// `<!DOCTYPE html>` and the HTML 4.01 form with PUBLIC/SYSTEM identifiers are
/// the two that occur; anything else degrades to a bare name, which is what C
/// does too.
fn parse_html_doctype(body: &str) -> rusty_xml_tree::XmlDtd {
    let mut dtd = rusty_xml_tree::XmlDtd::default();
    let mut rest = body.trim_start();
    let name_end = rest.find(char::is_whitespace).unwrap_or(rest.len());
    if name_end > 0 {
        dtd.name = Some(rest[..name_end].to_string());
    }
    rest = rest[name_end..].trim_start();

    // A quoted literal, either quoting style, as HTML permits both.
    fn literal(r: &mut &str) -> Option<String> {
        *r = r.trim_start();
        let q = r.chars().next().filter(|c| *c == '"' || *c == '\'')?;
        let after = &r[1..];
        let end = after.find(q)?;
        let v = after[..end].to_string();
        *r = &after[end + 1..];
        Some(v)
    }

    // .get(..6) rather than [..6]: a byte index that lands mid-character
    // panics, and a doctype is attacker-controlled text like anything else.
    if rest
        .get(..6)
        .is_some_and(|k| k.eq_ignore_ascii_case("PUBLIC"))
    {
        rest = &rest[6..];
        dtd.public_id = literal(&mut rest);
        dtd.system_id = literal(&mut rest);
    } else if rest
        .get(..6)
        .is_some_and(|k| k.eq_ignore_ascii_case("SYSTEM"))
    {
        rest = &rest[6..];
        dtd.system_id = literal(&mut rest);
    }
    dtd
}

#[cfg(test)]
mod tests {
    use super::scan_cr_nul;

    #[test]
    fn scan_counts_lt_across_blocks_and_the_remainder() {
        for len in [0, 1, 63, 64, 65, 127, 128, 200, 1000] {
            let b: Vec<u8> = (0..len)
                .map(|i| if i % 3 == 0 { b'<' } else { b'a' })
                .collect();
            let want = b.iter().filter(|&&c| c == b'<').count();
            assert_eq!(scan_cr_nul(&b), (false, false, want), "len {len}");
        }
        let all = vec![b'<'; 64 * 5 + 7];
        assert_eq!(scan_cr_nul(&all).2, all.len());
        let mixed = b"<a>\r\n<b>\0</b>".repeat(20);
        assert_eq!(scan_cr_nul(&mixed), (true, true, 60));
    }
}
