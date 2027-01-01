//! Character encodings matching libxml2 `encoding.h` without iconv.
//! 8-bit tables are byte-identical to v2.15.3 `codegen/charset.inc`.

use crate::encoding_tables::*;
use crate::error::{XmlError, XML_ERR_INVALID_ENCODING, XML_ERR_UNSUPPORTED_ENCODING};
use rusty_xml_tree::Interrupt;

/// Input bytes converted between two polls of the caller's interrupt (#70):
/// a large transcoded input can be stopped part way through.
const CONVERT_BLOCK: usize = 64 * 1024;

/// Fail with the "interrupted" error if the interrupt has fired.
#[inline]
fn poll(interrupt: Option<&dyn Interrupt>) -> Result<(), XmlError> {
    if interrupt.is_some_and(|i| i.is_interrupted()) {
        return Err(crate::error::interrupted_error());
    }
    Ok(())
}

/// libxml2 `xmlCharEncoding` discriminants.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum XmlCharEncoding {
    Error = -1,
    None = 0,
    Utf8 = 1,
    Utf16Le = 2,
    Utf16Be = 3,
    Ucs4Le = 4,
    Ucs4Be = 5,
    Ebcdic = 6,
    Ucs4_2143 = 7,
    Ucs4_3412 = 8,
    Ucs2 = 9,
    Iso8859_1 = 10,
    Iso8859_2 = 11,
    Iso8859_3 = 12,
    Iso8859_4 = 13,
    Iso8859_5 = 14,
    Iso8859_6 = 15,
    Iso8859_7 = 16,
    Iso8859_8 = 17,
    Iso8859_9 = 18,
    Iso2022Jp = 19,
    ShiftJis = 20,
    EucJp = 21,
    Ascii = 22,
    Utf16 = 23,
    Html = 24,
    Iso8859_10 = 25,
    Iso8859_11 = 26,
    Iso8859_13 = 27,
    Iso8859_14 = 28,
    Iso8859_15 = 29,
    Iso8859_16 = 30,
    Windows1252 = 31,
    Windows1250 = 32,
    Windows1251 = 33,
    Windows1253 = 34,
    Windows1254 = 35,
    Windows1255 = 36,
    Windows1256 = 37,
    Windows1257 = 38,
    Windows1258 = 39,
    Koi8R = 40,
    Koi8U = 41,
    Ibm866 = 42,
    Macintosh = 43,
}

const NAME_MAP: &[(&str, XmlCharEncoding)] = &[
    ("ascii", XmlCharEncoding::Ascii),
    ("windows-1250", XmlCharEncoding::Windows1250),
    ("cp1250", XmlCharEncoding::Windows1250),
    ("windows1250", XmlCharEncoding::Windows1250),
    ("windows-1251", XmlCharEncoding::Windows1251),
    ("cp1251", XmlCharEncoding::Windows1251),
    ("windows1251", XmlCharEncoding::Windows1251),
    ("windows-1253", XmlCharEncoding::Windows1253),
    ("cp1253", XmlCharEncoding::Windows1253),
    ("windows1253", XmlCharEncoding::Windows1253),
    ("windows-1254", XmlCharEncoding::Windows1254),
    ("cp1254", XmlCharEncoding::Windows1254),
    ("windows1254", XmlCharEncoding::Windows1254),
    ("windows-1255", XmlCharEncoding::Windows1255),
    ("cp1255", XmlCharEncoding::Windows1255),
    ("windows1255", XmlCharEncoding::Windows1255),
    ("windows-1256", XmlCharEncoding::Windows1256),
    ("cp1256", XmlCharEncoding::Windows1256),
    ("windows1256", XmlCharEncoding::Windows1256),
    ("windows-1257", XmlCharEncoding::Windows1257),
    ("cp1257", XmlCharEncoding::Windows1257),
    ("windows1257", XmlCharEncoding::Windows1257),
    ("windows-1258", XmlCharEncoding::Windows1258),
    ("cp1258", XmlCharEncoding::Windows1258),
    ("windows1258", XmlCharEncoding::Windows1258),
    ("koi8-r", XmlCharEncoding::Koi8R),
    ("koi8r", XmlCharEncoding::Koi8R),
    ("cskoi8r", XmlCharEncoding::Koi8R),
    ("koi8-u", XmlCharEncoding::Koi8U),
    ("koi8u", XmlCharEncoding::Koi8U),
    ("ibm866", XmlCharEncoding::Ibm866),
    ("cp866", XmlCharEncoding::Ibm866),
    ("866", XmlCharEncoding::Ibm866),
    ("macintosh", XmlCharEncoding::Macintosh),
    ("mac", XmlCharEncoding::Macintosh),
    ("csmacintosh", XmlCharEncoding::Macintosh),
    ("csisolatin1", XmlCharEncoding::Iso8859_1),
    ("iso-8859-1", XmlCharEncoding::Iso8859_1),
    ("iso-8859-2", XmlCharEncoding::Iso8859_2),
    ("iso-8859-3", XmlCharEncoding::Iso8859_3),
    ("iso-8859-4", XmlCharEncoding::Iso8859_4),
    ("iso-8859-5", XmlCharEncoding::Iso8859_5),
    ("iso-8859-6", XmlCharEncoding::Iso8859_6),
    ("iso-8859-7", XmlCharEncoding::Iso8859_7),
    ("iso-8859-8", XmlCharEncoding::Iso8859_8),
    ("iso-8859-9", XmlCharEncoding::Iso8859_9),
    ("iso-8859-10", XmlCharEncoding::Iso8859_10),
    ("iso-8859-11", XmlCharEncoding::Iso8859_11),
    ("iso-8859-13", XmlCharEncoding::Iso8859_13),
    ("iso-8859-14", XmlCharEncoding::Iso8859_14),
    ("iso-8859-15", XmlCharEncoding::Iso8859_15),
    ("iso-8859-16", XmlCharEncoding::Iso8859_16),
    ("iso8859-1", XmlCharEncoding::Iso8859_1),
    ("iso_8859-1", XmlCharEncoding::Iso8859_1),
    ("latin1", XmlCharEncoding::Iso8859_1),
    ("us-ascii", XmlCharEncoding::Ascii),
    ("utf-16", XmlCharEncoding::Utf16),
    ("utf-16be", XmlCharEncoding::Utf16Be),
    ("utf-16le", XmlCharEncoding::Utf16Le),
    ("utf-8", XmlCharEncoding::Utf8),
    ("utf16", XmlCharEncoding::Utf16),
    ("utf8", XmlCharEncoding::Utf8),
    ("unicode", XmlCharEncoding::Utf16),
    ("ucs-2", XmlCharEncoding::Ucs2),
    ("ucs-4", XmlCharEncoding::Ucs4Le),
    ("ucs2", XmlCharEncoding::Ucs2),
    ("ucs4", XmlCharEncoding::Ucs4Le),
    ("windows-1252", XmlCharEncoding::Windows1252),
    ("x-cp1252", XmlCharEncoding::Windows1252),
    ("ibm037", XmlCharEncoding::Ebcdic),
    ("ebcdic", XmlCharEncoding::Ebcdic),
    ("iso-2022-jp", XmlCharEncoding::Iso2022Jp),
    ("shift_jis", XmlCharEncoding::ShiftJis),
    ("shift-jis", XmlCharEncoding::ShiftJis),
    ("sjis", XmlCharEncoding::ShiftJis),
    ("euc-jp", XmlCharEncoding::EucJp),
    // The rest of libxml2 2.15.3's built-in table (`xmlEncTable`, encoding.c),
    // which the names above did not cover. A `<meta charset="latin2">` was
    // unsupported here and decoded in libxml2 (#27).
    ("ansi_x3.4-1968", XmlCharEncoding::Ascii),
    ("arabic", XmlCharEncoding::Iso8859_6),
    ("asmo-708", XmlCharEncoding::Iso8859_6),
    ("cp1252", XmlCharEncoding::Windows1252),
    ("cp819", XmlCharEncoding::Iso8859_1),
    ("cseucpkdfmtjapanese", XmlCharEncoding::EucJp),
    ("csiso2022jp", XmlCharEncoding::Iso2022Jp),
    ("csiso88596e", XmlCharEncoding::Iso8859_6),
    ("csiso88596i", XmlCharEncoding::Iso8859_6),
    ("csiso88598e", XmlCharEncoding::Iso8859_8),
    ("csiso88598i", XmlCharEncoding::Iso8859_8),
    ("csisolatin2", XmlCharEncoding::Iso8859_2),
    ("csisolatin3", XmlCharEncoding::Iso8859_3),
    ("csisolatin4", XmlCharEncoding::Iso8859_4),
    ("csisolatin5", XmlCharEncoding::Iso8859_9),
    ("csisolatin6", XmlCharEncoding::Iso8859_10),
    ("csisolatin9", XmlCharEncoding::Iso8859_15),
    ("csisolatinarabic", XmlCharEncoding::Iso8859_6),
    ("csisolatincyrillic", XmlCharEncoding::Iso8859_5),
    ("csisolatingreek", XmlCharEncoding::Iso8859_7),
    ("csisolatinhebrew", XmlCharEncoding::Iso8859_8),
    ("csshiftjis", XmlCharEncoding::ShiftJis),
    ("csunicode", XmlCharEncoding::Utf16),
    ("cyrillic", XmlCharEncoding::Iso8859_5),
    ("ecma-114", XmlCharEncoding::Iso8859_6),
    ("ecma-118", XmlCharEncoding::Iso8859_7),
    ("elot_928", XmlCharEncoding::Iso8859_7),
    ("greek", XmlCharEncoding::Iso8859_7),
    ("greek8", XmlCharEncoding::Iso8859_7),
    ("html", XmlCharEncoding::Html),
    ("ibm819", XmlCharEncoding::Iso8859_1),
    ("iso latin 1", XmlCharEncoding::Iso8859_1),
    ("iso latin 2", XmlCharEncoding::Iso8859_2),
    ("iso-10646-ucs-2", XmlCharEncoding::Ucs2),
    ("iso-10646-ucs-4", XmlCharEncoding::Ucs4Le),
    ("iso-8859-6-e", XmlCharEncoding::Iso8859_6),
    ("iso-8859-6-i", XmlCharEncoding::Iso8859_6),
    ("iso-8859-8-i", XmlCharEncoding::Iso8859_8),
    ("iso-ir-100", XmlCharEncoding::Iso8859_1),
    ("iso-ir-101", XmlCharEncoding::Iso8859_2),
    ("iso-ir-109", XmlCharEncoding::Iso8859_3),
    ("iso-ir-110", XmlCharEncoding::Iso8859_4),
    ("iso-ir-126", XmlCharEncoding::Iso8859_7),
    ("iso-ir-127", XmlCharEncoding::Iso8859_6),
    ("iso-ir-138", XmlCharEncoding::Iso8859_8),
    ("iso-ir-144", XmlCharEncoding::Iso8859_5),
    ("iso-ir-148", XmlCharEncoding::Iso8859_9),
    ("iso_8859-6", XmlCharEncoding::Iso8859_6),
    ("iso_8859-6:1987", XmlCharEncoding::Iso8859_6),
    ("iso_8859-7", XmlCharEncoding::Iso8859_7),
    ("iso_8859-7:1987", XmlCharEncoding::Iso8859_7),
    ("iso_8859-8", XmlCharEncoding::Iso8859_8),
    ("iso_8859-8:1988", XmlCharEncoding::Iso8859_8),
    ("iso_8859-9", XmlCharEncoding::Iso8859_9),
    ("iso_8859-9:1989", XmlCharEncoding::Iso8859_9),
    ("l1", XmlCharEncoding::Iso8859_1),
    ("l2", XmlCharEncoding::Iso8859_2),
    ("l3", XmlCharEncoding::Iso8859_3),
    ("l4", XmlCharEncoding::Iso8859_4),
    ("l5", XmlCharEncoding::Iso8859_9),
    ("l6", XmlCharEncoding::Iso8859_10),
    ("l9", XmlCharEncoding::Iso8859_15),
    ("latin2", XmlCharEncoding::Iso8859_2),
    ("latin3", XmlCharEncoding::Iso8859_3),
    ("latin4", XmlCharEncoding::Iso8859_4),
    ("latin5", XmlCharEncoding::Iso8859_9),
    ("latin6", XmlCharEncoding::Iso8859_10),
    ("logical", XmlCharEncoding::Iso8859_8),
    ("ms932", XmlCharEncoding::ShiftJis),
    ("ms_kanji", XmlCharEncoding::ShiftJis),
    ("sun_eu_greek", XmlCharEncoding::Iso8859_7),
    ("unicode-1-1-utf-8", XmlCharEncoding::Utf8),
    ("unicode11utf8", XmlCharEncoding::Utf8),
    ("unicode20utf8", XmlCharEncoding::Utf8),
    ("unicodefffe", XmlCharEncoding::Utf16Be),
    ("unicodefeff", XmlCharEncoding::Utf16Le),
    ("visual", XmlCharEncoding::Iso8859_8),
    ("windows-31j", XmlCharEncoding::ShiftJis),
    ("x-euc-jp", XmlCharEncoding::EucJp),
    ("x-sjis", XmlCharEncoding::ShiftJis),
    ("x-unicode20utf8", XmlCharEncoding::Utf8),
];

/// `xmlParseCharEncoding`.
#[doc(alias = "xmlParseCharEncoding")]
pub fn xml_parse_char_encoding(name: &str) -> XmlCharEncoding {
    // NAME_MAP is lowercase (a test holds it to that), so an ASCII
    // case-insensitive compare matches what lowercasing a copy did, without
    // the allocation on every parse that declares an encoding (#80).
    let name = name.trim();
    for (n, enc) in NAME_MAP {
        if n.eq_ignore_ascii_case(name) {
            return if *enc == XmlCharEncoding::Utf16 {
                XmlCharEncoding::Utf16Le
            } else {
                *enc
            };
        }
    }
    XmlCharEncoding::Error
}

/// `xmlGetCharEncodingName`.
#[doc(alias = "xmlGetCharEncodingName")]
pub fn xml_get_char_encoding_name(enc: XmlCharEncoding) -> Option<&'static str> {
    Some(match enc {
        XmlCharEncoding::Utf8 => "UTF-8",
        XmlCharEncoding::Utf16Le | XmlCharEncoding::Utf16Be | XmlCharEncoding::Utf16 => "UTF-16",
        XmlCharEncoding::Ucs4Le | XmlCharEncoding::Ucs4Be => "UCS-4",
        XmlCharEncoding::Iso8859_1 => "ISO-8859-1",
        XmlCharEncoding::Windows1250 => "windows-1250",
        XmlCharEncoding::Windows1251 => "windows-1251",
        XmlCharEncoding::Windows1253 => "windows-1253",
        XmlCharEncoding::Windows1254 => "windows-1254",
        XmlCharEncoding::Windows1255 => "windows-1255",
        XmlCharEncoding::Windows1256 => "windows-1256",
        XmlCharEncoding::Windows1257 => "windows-1257",
        XmlCharEncoding::Windows1258 => "windows-1258",
        XmlCharEncoding::Koi8R => "KOI8-R",
        XmlCharEncoding::Koi8U => "KOI8-U",
        XmlCharEncoding::Ibm866 => "IBM866",
        XmlCharEncoding::Macintosh => "macintosh",
        XmlCharEncoding::Iso8859_2 => "ISO-8859-2",
        XmlCharEncoding::Iso8859_3 => "ISO-8859-3",
        XmlCharEncoding::Iso8859_4 => "ISO-8859-4",
        XmlCharEncoding::Iso8859_5 => "ISO-8859-5",
        XmlCharEncoding::Iso8859_6 => "ISO-8859-6",
        XmlCharEncoding::Iso8859_7 => "ISO-8859-7",
        XmlCharEncoding::Iso8859_8 => "ISO-8859-8",
        XmlCharEncoding::Iso8859_9 => "ISO-8859-9",
        XmlCharEncoding::Iso8859_10 => "ISO-8859-10",
        XmlCharEncoding::Iso8859_11 => "ISO-8859-11",
        XmlCharEncoding::Iso8859_13 => "ISO-8859-13",
        XmlCharEncoding::Iso8859_14 => "ISO-8859-14",
        XmlCharEncoding::Iso8859_15 => "ISO-8859-15",
        XmlCharEncoding::Iso8859_16 => "ISO-8859-16",
        XmlCharEncoding::Ascii => "US-ASCII",
        XmlCharEncoding::Windows1252 => "windows-1252",
        XmlCharEncoding::Ebcdic => "IBM037",
        XmlCharEncoding::Ucs2 => "UCS-2",
        XmlCharEncoding::Iso2022Jp => "ISO-2022-JP",
        XmlCharEncoding::ShiftJis => "Shift_JIS",
        XmlCharEncoding::EucJp => "EUC-JP",
        XmlCharEncoding::Html => "HTML",
        XmlCharEncoding::None
        | XmlCharEncoding::Error
        | XmlCharEncoding::Ucs4_2143
        | XmlCharEncoding::Ucs4_3412 => return None,
    })
}

/// `xmlDetectCharEncoding` — XML 1.0 appendix F plus libxml2's UTF-16 extras.
#[doc(alias = "xmlDetectCharEncoding")]
pub fn xml_detect_char_encoding(input: &[u8]) -> XmlCharEncoding {
    if input.len() >= 4 {
        let b = &input[..4];
        if b == [0x00, 0x00, 0x00, 0x3C] {
            return XmlCharEncoding::Ucs4Be;
        }
        if b == [0x3C, 0x00, 0x00, 0x00] {
            return XmlCharEncoding::Ucs4Le;
        }
        if b == [0x00, 0x00, 0x3C, 0x00] {
            return XmlCharEncoding::Ucs4_2143;
        }
        if b == [0x00, 0x3C, 0x00, 0x00] {
            return XmlCharEncoding::Ucs4_3412;
        }
        if b == [0x4C, 0x6F, 0xA7, 0x94] {
            return XmlCharEncoding::Ebcdic;
        }
        if b == [0x3C, 0x3F, 0x78, 0x6D] {
            return XmlCharEncoding::Utf8;
        }
        if b == [0x3C, 0x00, 0x3F, 0x00] {
            return XmlCharEncoding::Utf16Le;
        }
        if b == [0x00, 0x3C, 0x00, 0x3F] {
            return XmlCharEncoding::Utf16Be;
        }
        if b == [0x00, 0x00, 0xFE, 0xFF] {
            return XmlCharEncoding::Ucs4Be;
        }
        if b == [0xFF, 0xFE, 0x00, 0x00] {
            return XmlCharEncoding::Ucs4Le;
        }
    }
    if input.len() >= 3 && input[..3] == [0xEF, 0xBB, 0xBF] {
        return XmlCharEncoding::Utf8;
    }
    if input.len() >= 2 {
        if input[0] == 0xFE && input[1] == 0xFF {
            return XmlCharEncoding::Utf16Be;
        }
        if input[0] == 0xFF && input[1] == 0xFE {
            return XmlCharEncoding::Utf16Le;
        }
    }
    XmlCharEncoding::None
}

/// One block of an ASCII-compatible single-byte encoding: runs of ASCII are
/// copied as they stand, `high` maps the other bytes.
#[inline(always)]
fn push_block(out: &mut Vec<u8>, mut block: &[u8], high: impl Fn(u8) -> Option<char>) {
    while let Some(&b) = block.first() {
        if b >= 0x80 {
            if let Some(c) = high(b) {
                out.extend_from_slice(c.encode_utf8(&mut [0u8; 4]).as_bytes());
            }
            block = &block[1..];
            continue;
        }
        let mut n = 0;
        while block.get(n..n + 16).is_some_and(<[u8]>::is_ascii) {
            n += 16;
        }
        n += block[n..].iter().take_while(|b| b.is_ascii()).count();
        out.extend_from_slice(&block[..n]);
        block = &block[n..];
    }
}

fn eightbit_to_utf8(
    input: &[u8],
    table: &[u16; 128],
    interrupt: Option<&dyn Interrupt>,
) -> Result<Vec<u8>, XmlError> {
    let mut out = Vec::with_capacity(input.len() * 2);
    for block in input.chunks(CONVERT_BLOCK) {
        poll(interrupt)?;
        push_block(&mut out, block, |b| {
            char::from_u32(u32::from(table[usize::from(b - 0x80)]))
        });
    }
    Ok(out)
}

/// `String::from_utf8_lossy`, polling `interrupt` between blocks (#117).
#[doc(hidden)]
pub fn utf8_lossy(input: &[u8], interrupt: Option<&dyn Interrupt>) -> Result<String, XmlError> {
    let mut out = String::with_capacity(input.len());
    let mut at = 0;
    while at < input.len() {
        poll(interrupt)?;
        let mut end = input.len().min(at + CONVERT_BLOCK);
        // Not inside a character: back over its continuation bytes, of which
        // there are at most three. A longer run of them is not a character,
        // and every byte of it is replaced alone wherever the cut falls.
        if end < input.len() {
            let back = input[at..end]
                .iter()
                .rev()
                .take(4)
                .position(|&b| b & 0xC0 != 0x80);
            if input[end] & 0xC0 == 0x80 {
                end -= back.map_or(0, |k| k + 1);
            }
        }
        for chunk in input[at..end].utf8_chunks() {
            out.push_str(chunk.valid());
            if !chunk.invalid().is_empty() {
                out.push('\u{fffd}');
            }
        }
        at = end;
    }
    Ok(out)
}

/// Decode with an ASCII-compatible single-byte encoding: ISO-8859-1 or one of
/// the 8-bit tables. `None` for every other encoding.
#[doc(hidden)]
pub fn single_byte_to_utf8(
    input: &[u8],
    enc: XmlCharEncoding,
    interrupt: Option<&dyn Interrupt>,
) -> Result<Option<Vec<u8>>, XmlError> {
    match enc {
        XmlCharEncoding::Iso8859_1 => latin1_to_utf8(input, interrupt).map(Some),
        other => match table_for(other) {
            Some(t) => eightbit_to_utf8(input, t, interrupt).map(Some),
            None => Ok(None),
        },
    }
}

/// Whether `single_byte_to_utf8` can decode `enc`.
#[doc(hidden)]
pub fn is_single_byte(enc: XmlCharEncoding) -> bool {
    enc == XmlCharEncoding::Iso8859_1 || table_for(enc).is_some()
}

fn latin1_to_utf8(input: &[u8], interrupt: Option<&dyn Interrupt>) -> Result<Vec<u8>, XmlError> {
    let mut out = Vec::with_capacity(input.len() * 2);
    for block in input.chunks(CONVERT_BLOCK) {
        poll(interrupt)?;
        push_block(&mut out, block, |b| Some(b as char));
    }
    Ok(out)
}

fn utf16_to_utf8(
    input: &[u8],
    be: bool,
    interrupt: Option<&dyn Interrupt>,
) -> Result<Vec<u8>, XmlError> {
    let mut i = 0;
    if input.len() >= 2 {
        let bom = if be {
            input[0] == 0xFE && input[1] == 0xFF
        } else {
            input[0] == 0xFF && input[1] == 0xFE
        };
        if bom {
            i = 2;
        }
    }
    let mut units = Vec::new();
    while i + 1 < input.len() {
        if i % CONVERT_BLOCK < 2 {
            poll(interrupt)?;
        }
        let u = if be {
            u16::from_be_bytes([input[i], input[i + 1]])
        } else {
            u16::from_le_bytes([input[i], input[i + 1]])
        };
        units.push(u);
        i += 2;
    }
    let s = String::from_utf16(&units)
        .map_err(|_| XmlError::new(XML_ERR_UNSUPPORTED_ENCODING, "Invalid UTF-16", 0, 0))?;
    Ok(s.into_bytes())
}

fn ucs4_to_utf8(
    input: &[u8],
    order: [usize; 4],
    interrupt: Option<&dyn Interrupt>,
) -> Result<Vec<u8>, XmlError> {
    let mut i = 0;
    if input.len() >= 4 {
        let w = u32::from_be_bytes([input[0], input[1], input[2], input[3]]);
        if w == 0xFEFF || w == 0xFFFE0000 {
            i = 4;
        }
    }
    let mut out = String::new();
    while i + 3 < input.len() {
        if i % CONVERT_BLOCK < 4 {
            poll(interrupt)?;
        }
        let b = [input[i], input[i + 1], input[i + 2], input[i + 3]];
        let cp = u32::from_be_bytes([b[order[0]], b[order[1]], b[order[2]], b[order[3]]]);
        match char::from_u32(cp) {
            Some(c) if c != '\u{feff}' || !out.is_empty() => out.push(c),
            Some(_) => {}
            None => {
                return Err(XmlError::new(
                    XML_ERR_UNSUPPORTED_ENCODING,
                    "Invalid UCS-4",
                    0,
                    0,
                ));
            }
        }
        i += 4;
    }
    Ok(out.into_bytes())
}

/// IBM037 (EBCDIC) — enough to convert XML documents detected as `4C 6F A7 94`.
static CP037: [u16; 256] = [
    0x00, 0x01, 0x02, 0x03, 0x9c, 0x09, 0x86, 0x7f, 0x97, 0x8d, 0x8e, 0x0b, 0x0c, 0x0d, 0x0e, 0x0f,
    0x10, 0x11, 0x12, 0x13, 0x9d, 0x85, 0x08, 0x87, 0x18, 0x19, 0x92, 0x8f, 0x1c, 0x1d, 0x1e, 0x1f,
    0x80, 0x81, 0x82, 0x83, 0x84, 0x0a, 0x17, 0x1b, 0x88, 0x89, 0x8a, 0x8b, 0x8c, 0x05, 0x06, 0x07,
    0x90, 0x91, 0x16, 0x93, 0x94, 0x95, 0x96, 0x04, 0x98, 0x99, 0x9a, 0x9b, 0x14, 0x15, 0x9e, 0x1a,
    0x20, 0xa0, 0xe2, 0xe4, 0xe0, 0xe1, 0xe3, 0xe5, 0xe7, 0xf1, 0xa2, 0x2e, 0x3c, 0x28, 0x2b, 0x7c,
    0x26, 0xe9, 0xea, 0xeb, 0xe8, 0xed, 0xee, 0xef, 0xec, 0xdf, 0x21, 0x24, 0x2a, 0x29, 0x3b, 0xac,
    0x2d, 0x2f, 0xc2, 0xc4, 0xc0, 0xc1, 0xc3, 0xc5, 0xc7, 0xd1, 0xa6, 0x2c, 0x25, 0x5f, 0x3e, 0x3f,
    0xf8, 0xc9, 0xca, 0xcb, 0xc8, 0xcd, 0xce, 0xcf, 0xcc, 0x60, 0x3a, 0x23, 0x40, 0x27, 0x3d, 0x22,
    0xd8, 0x61, 0x62, 0x63, 0x64, 0x65, 0x66, 0x67, 0x68, 0x69, 0xab, 0xbb, 0xf0, 0xfd, 0xfe, 0xb1,
    0xb0, 0x6a, 0x6b, 0x6c, 0x6d, 0x6e, 0x6f, 0x70, 0x71, 0x72, 0xaa, 0xba, 0xe6, 0xb8, 0xc6, 0xa4,
    0xb5, 0x7e, 0x73, 0x74, 0x75, 0x76, 0x77, 0x78, 0x79, 0x7a, 0xa1, 0xbf, 0xd0, 0xdd, 0xde, 0xae,
    0x5e, 0xa3, 0xa5, 0xb7, 0xa9, 0xa7, 0xb6, 0xbc, 0xbd, 0xbe, 0x5b, 0x5d, 0xaf, 0xa8, 0xb4, 0xd7,
    0x7b, 0x41, 0x42, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48, 0x49, 0xad, 0xf4, 0xf6, 0xf2, 0xf3, 0xf5,
    0x7d, 0x4a, 0x4b, 0x4c, 0x4d, 0x4e, 0x4f, 0x50, 0x51, 0x52, 0xb9, 0xfb, 0xfc, 0xf9, 0xfa, 0xff,
    0x5c, 0xf7, 0x53, 0x54, 0x55, 0x56, 0x57, 0x58, 0x59, 0x5a, 0xb2, 0xd4, 0xd6, 0xd2, 0xd3, 0xd5,
    0x30, 0x31, 0x32, 0x33, 0x34, 0x35, 0x36, 0x37, 0x38, 0x39, 0xb3, 0xdb, 0xdc, 0xd9, 0xda, 0x9f,
];

fn table_for(enc: XmlCharEncoding) -> Option<&'static [u16; 128]> {
    Some(match enc {
        XmlCharEncoding::Iso8859_2 => &XML_UNICODE_ISO8859_2,
        XmlCharEncoding::Iso8859_3 => &XML_UNICODE_ISO8859_3,
        XmlCharEncoding::Iso8859_4 => &XML_UNICODE_ISO8859_4,
        XmlCharEncoding::Iso8859_5 => &XML_UNICODE_ISO8859_5,
        XmlCharEncoding::Iso8859_6 => &XML_UNICODE_ISO8859_6,
        XmlCharEncoding::Iso8859_7 => &XML_UNICODE_ISO8859_7,
        XmlCharEncoding::Iso8859_8 => &XML_UNICODE_ISO8859_8,
        XmlCharEncoding::Iso8859_9 => &XML_UNICODE_ISO8859_9,
        XmlCharEncoding::Iso8859_10 => &XML_UNICODE_ISO8859_10,
        XmlCharEncoding::Iso8859_11 => &XML_UNICODE_ISO8859_11,
        XmlCharEncoding::Iso8859_13 => &XML_UNICODE_ISO8859_13,
        XmlCharEncoding::Iso8859_14 => &XML_UNICODE_ISO8859_14,
        XmlCharEncoding::Iso8859_15 => &XML_UNICODE_ISO8859_15,
        XmlCharEncoding::Iso8859_16 => &XML_UNICODE_ISO8859_16,
        XmlCharEncoding::Windows1252 => &XML_UNICODE_WINDOWS_1252,
        XmlCharEncoding::Windows1250 => &crate::encoding_tables_more::XML_UNICODE_WINDOWS1250,
        XmlCharEncoding::Windows1251 => &crate::encoding_tables_more::XML_UNICODE_WINDOWS1251,
        XmlCharEncoding::Windows1253 => &crate::encoding_tables_more::XML_UNICODE_WINDOWS1253,
        XmlCharEncoding::Windows1254 => &crate::encoding_tables_more::XML_UNICODE_WINDOWS1254,
        XmlCharEncoding::Windows1255 => &crate::encoding_tables_more::XML_UNICODE_WINDOWS1255,
        XmlCharEncoding::Windows1256 => &crate::encoding_tables_more::XML_UNICODE_WINDOWS1256,
        XmlCharEncoding::Windows1257 => &crate::encoding_tables_more::XML_UNICODE_WINDOWS1257,
        XmlCharEncoding::Windows1258 => &crate::encoding_tables_more::XML_UNICODE_WINDOWS1258,
        XmlCharEncoding::Koi8R => &crate::encoding_tables_more::XML_UNICODE_KOI8R,
        XmlCharEncoding::Koi8U => &crate::encoding_tables_more::XML_UNICODE_KOI8U,
        XmlCharEncoding::Ibm866 => &crate::encoding_tables_more::XML_UNICODE_IBM866,
        XmlCharEncoding::Macintosh => &crate::encoding_tables_more::XML_UNICODE_MACINTOSH,

        _ => return None,
    })
}

fn sniff_encoding_decl(bytes: &[u8]) -> Option<XmlCharEncoding> {
    // The declaration is ASCII. Scanning the bytes directly avoids building a
    // 1 KB String and a second lowercased copy of it on every single parse.
    let n = bytes.len().min(1024);
    let head = &bytes[..n];
    if head.len() < 8 {
        return None;
    }
    let idx = head
        .windows(8)
        .position(|w| w.eq_ignore_ascii_case(b"encoding"))?;
    let mut i = idx + 8;
    while i < n && matches!(head[i], b' ' | b'\t' | b'\r' | b'\n' | b'=') {
        i += 1;
    }
    if i >= n || (head[i] != b'"' && head[i] != b'\'') {
        return None;
    }
    let q = head[i];
    i += 1;
    let start = i;
    while i < n && head[i] != q {
        i += 1;
    }
    if i >= n {
        return None;
    }
    let name = std::str::from_utf8(&head[start..i]).ok()?;
    xml_parse_char_encoding(name).into_option()
}

impl XmlCharEncoding {
    fn into_option(self) -> Option<XmlCharEncoding> {
        match self {
            XmlCharEncoding::Error | XmlCharEncoding::None => None,
            e => Some(e),
        }
    }
}

/// Convert `input` to UTF-8. `hint` is the `encoding` argument to `xmlReadMemory`.
pub fn xml_convert_to_utf8(
    input: &[u8],
    hint: Option<&str>,
) -> Result<(Vec<u8>, Option<String>), XmlError> {
    let (c, n) = xml_convert_to_utf8_cow(input, hint)?;
    Ok((c.into_owned(), n.map(str::to_string)))
}

/// As [`xml_convert_to_utf8`], but borrows the input when it is already UTF-8.
/// The overwhelmingly common case is a UTF-8 document, and copying it whole
/// before parsing costs one allocation and one full memcpy per parse.
#[doc(hidden)]
pub fn xml_convert_to_utf8_cow<'a>(
    input: &'a [u8],
    hint: Option<&str>,
) -> Result<(std::borrow::Cow<'a, [u8]>, Option<&'static str>), XmlError> {
    decode_input(input, hint, true, None)
}

/// The encoding a caller's `encoding` argument names, when it is one this
/// crate decodes. An unknown name is ignored, as libxml2 warns and carries on
/// (#84).
#[doc(hidden)]
pub fn encoding_override(hint: Option<&str>) -> Option<XmlCharEncoding> {
    hint.and_then(|h| xml_parse_char_encoding(h).into_option())
}

/// Bytes to UTF-8: the one entry every byte input goes through, documents,
/// both parsers' declared encodings, external DTDs and XInclude text (#71).
/// `hint` (the caller's `encoding` argument, or a text declaration's) decides
/// when it names an encoding; otherwise a BOM or the initial bytes, and then,
/// when `sniff_decl`, an `encoding` pseudo-attribute in the first kilobyte.
/// A hint is never overruled by the declaration: a UTF-8 hint used to let a
/// declared ISO-8859-1 re-decode text that was already UTF-8 (#84). UTF-8
/// input is borrowed, not checked; conversion polls `interrupt` every
/// [`CONVERT_BLOCK`] bytes.
#[doc(hidden)]
pub fn decode_input<'a>(
    input: &'a [u8],
    hint: Option<&str>,
    sniff_decl: bool,
    interrupt: Option<&dyn Interrupt>,
) -> Result<(std::borrow::Cow<'a, [u8]>, Option<&'static str>), XmlError> {
    if input.len() >= 2 && input[0] == 0x1f && input[1] == 0x8b {
        return Err(XmlError::new(
            XML_ERR_UNSUPPORTED_ENCODING,
            "gzip input requires the unzip feature / XML_PARSE_UNZIP",
            0,
            0,
        ));
    }
    let hinted = encoding_override(hint);
    let mut enc = hinted.unwrap_or_else(|| xml_detect_char_encoding(input));
    if hinted.is_none()
        && sniff_decl
        && (enc == XmlCharEncoding::None || enc == XmlCharEncoding::Utf8)
    {
        if let Some(d) = sniff_encoding_decl(input) {
            if d != XmlCharEncoding::Utf8 && d != XmlCharEncoding::Ascii {
                enc = d;
            }
        }
    }
    if enc == XmlCharEncoding::None || enc == XmlCharEncoding::Utf8 || enc == XmlCharEncoding::Ascii
    {
        // Slice past a BOM rather than draining it, which memmoved the document.
        let body = if input.starts_with(&[0xEF, 0xBB, 0xBF]) {
            &input[3..]
        } else {
            input
        };
        return Ok((
            std::borrow::Cow::Borrowed(body),
            xml_get_char_encoding_name(enc),
        ));
    }
    let converted = match enc {
        XmlCharEncoding::Iso8859_1 => latin1_to_utf8(input, interrupt)?,
        XmlCharEncoding::Utf16Le | XmlCharEncoding::Utf16 => {
            utf16_to_utf8(input, false, interrupt)?
        }
        XmlCharEncoding::Utf16Be => utf16_to_utf8(input, true, interrupt)?,
        XmlCharEncoding::Ucs4Be => ucs4_to_utf8(input, [0, 1, 2, 3], interrupt)?,
        XmlCharEncoding::Ucs4Le => ucs4_to_utf8(input, [3, 2, 1, 0], interrupt)?,
        XmlCharEncoding::Ucs4_2143 => ucs4_to_utf8(input, [1, 0, 3, 2], interrupt)?,
        XmlCharEncoding::Ucs4_3412 => ucs4_to_utf8(input, [2, 3, 0, 1], interrupt)?,
        XmlCharEncoding::Ucs2 => utf16_to_utf8(input, true, interrupt)?,
        XmlCharEncoding::Ebcdic => {
            let mut out = Vec::new();
            for block in input.chunks(CONVERT_BLOCK) {
                poll(interrupt)?;
                for &b in block {
                    let c = char::from_u32(CP037[b as usize] as u32).unwrap_or('\u{fffd}');
                    let mut buf = [0u8; 4];
                    out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
                }
            }
            out
        }
        other => {
            if let Some(t) = table_for(other) {
                eightbit_to_utf8(input, t, interrupt)?
            } else {
                return Err(XmlError::new(
                    XML_ERR_UNSUPPORTED_ENCODING,
                    format!(
                        "Unsupported encoding {}",
                        xml_get_char_encoding_name(other).unwrap_or("?")
                    ),
                    0,
                    0,
                ));
            }
        }
    };
    Ok((
        std::borrow::Cow::Owned(converted),
        xml_get_char_encoding_name(enc),
    ))
}

/// [`decode_input`] for text that must end up valid: an external DTD or
/// XInclude text. No `encoding` sniffing (a text declaration is read by its
/// caller and passed as `hint`). Bytes that are not UTF-8 when nothing
/// declared another encoding are refused, as libxml2 refuses them ("Invalid
/// bytes in character encoding", `XML_ERR_INVALID_ENCODING`), instead of
/// becoming U+FFFD (#70).
#[doc(hidden)]
pub fn decode_text<'a>(
    input: &'a [u8],
    hint: Option<&str>,
    interrupt: Option<&dyn Interrupt>,
) -> Result<std::borrow::Cow<'a, str>, XmlError> {
    if let Some(h) = hint {
        if xml_parse_char_encoding(h).into_option().is_none() {
            return Err(XmlError::new(
                XML_ERR_UNSUPPORTED_ENCODING,
                format!("Unsupported encoding: {h}"),
                0,
                0,
            ));
        }
    }
    let (bytes, _) = decode_input(input, hint, false, interrupt)?;
    match bytes {
        std::borrow::Cow::Borrowed(b) => match std::str::from_utf8(b) {
            Ok(s) => Ok(std::borrow::Cow::Borrowed(s)),
            Err(e) => Err(invalid_bytes(b, e.valid_up_to())),
        },
        std::borrow::Cow::Owned(v) => match String::from_utf8(v) {
            Ok(s) => Ok(std::borrow::Cow::Owned(s)),
            Err(e) => {
                let at = e.utf8_error().valid_up_to();
                Err(invalid_bytes(e.as_bytes(), at))
            }
        },
    }
}

fn invalid_bytes(b: &[u8], at: usize) -> XmlError {
    let line = 1 + b[..at].iter().filter(|&&c| c == b'\n').count();
    let shown: Vec<String> = b[at..b.len().min(at + 4)]
        .iter()
        .map(|c| format!("0x{c:02X}"))
        .collect();
    XmlError::new(
        XML_ERR_INVALID_ENCODING,
        format!(
            "Invalid bytes in character encoding, Bytes: {}",
            shown.join(" ")
        ),
        u32::try_from(line).unwrap_or(u32::MAX),
        0,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lossy_in_blocks_is_lossy_in_one_pass() {
        // Every kind of sequence, whole and cut short, at every offset around
        // a block boundary.
        for unit in [
            &b"\xC3\xA9"[..],
            b"\xE2\x82\xAC",
            b"\xF0\x9F\x98\x80",
            b"\xE2\x82",
            b"\xF0\x9F\x98",
            b"\x80",
            b"\xE9",
            b"a\x80\x80",
            b"\xF0\x80\x80\x80\x80",
        ] {
            for before in CONVERT_BLOCK - 6..CONVERT_BLOCK + 1 {
                let mut b = vec![b'a'; before];
                b.extend_from_slice(&unit.repeat(4));
                b.push(b'z');
                let want = String::from_utf8_lossy(&b);
                assert!(utf8_lossy(&b, None).unwrap() == want, "{unit:?} {before}");
            }
        }
    }

    #[test]
    fn latin1_converts() {
        let (u, _) = xml_convert_to_utf8(&[0xE9], Some("ISO-8859-1")).unwrap();
        assert_eq!(u, "é".as_bytes());
    }

    #[test]
    fn utf16_le_bom() {
        // BOM + `<a/>` in UTF-16LE
        let mut b = vec![0xFF, 0xFE];
        for c in "<a/>".encode_utf16() {
            b.extend_from_slice(&c.to_le_bytes());
        }
        let (u, _) = xml_convert_to_utf8(&b, None).unwrap();
        assert_eq!(
            std::str::from_utf8(&u)
                .unwrap()
                .trim_start_matches('\u{feff}'),
            "<a/>"
        );
    }

    #[test]
    fn iso8859_2_table() {
        // 0xA1 → U+0104 LATIN CAPITAL LETTER A WITH OGONEK
        let (u, _) = xml_convert_to_utf8(&[0xA1], Some("ISO-8859-2")).unwrap();
        assert_eq!(u, "Ą".as_bytes());
    }

    #[test]
    fn parse_encoding_names() {
        assert_eq!(xml_parse_char_encoding("utf-8"), XmlCharEncoding::Utf8);
        assert_eq!(
            xml_parse_char_encoding("latin1"),
            XmlCharEncoding::Iso8859_1
        );
        assert_eq!(
            xml_parse_char_encoding("windows-1252"),
            XmlCharEncoding::Windows1252
        );
    }

    #[test]
    fn name_map_is_lowercase() {
        for (n, _) in NAME_MAP {
            assert_eq!(*n, n.to_ascii_lowercase());
        }
        assert_eq!(
            xml_parse_char_encoding(" Iso-8859-1 "),
            XmlCharEncoding::Iso8859_1
        );
        assert_eq!(xml_parse_char_encoding("UTF-8"), XmlCharEncoding::Utf8);
    }
}
