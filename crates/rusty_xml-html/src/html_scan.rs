//! Scans that one token can stretch over the whole input, and the passes in
//! front of the parser (#117).
//!
//! Each is compiled twice: with [`Never`], where it is the plain scan, and
//! with an [`InterruptPoll`], where it works a [`BLOCK`] at a time and polls
//! in between. The parser picks one per token, so a parse without an interrupt
//! runs the code it always did.

use crate::html::{is_ws, DATA_SCRIPT_ESC1, DATA_SCRIPT_ESC2};
use crate::html_tags as tags;
use rusty_xml_tree::{InterruptPoll, Interrupted};
use std::borrow::Cow;

/// Input bytes between two polls inside one token.
pub(crate) const BLOCK: usize = 16 * 1024;

/// What a scan polls.
pub(crate) trait Poll {
    const ON: bool;
    fn check(&self) -> Result<(), Interrupted>;
}

/// No interrupt.
pub(crate) struct Never;

impl Poll for Never {
    const ON: bool = false;
    #[inline(always)]
    fn check(&self) -> Result<(), Interrupted> {
        Ok(())
    }
}

impl Poll for InterruptPoll<'_> {
    const ON: bool = true;
    fn check(&self) -> Result<(), Interrupted> {
        InterruptPoll::check(self)
    }
}

/// Where the block from `at` ends: on a character boundary, or at the end.
#[inline(always)]
pub(crate) fn block_end<P: Poll>(src: &str, at: usize) -> usize {
    if !P::ON || src.len() - at <= BLOCK {
        return src.len();
    }
    let mut end = at + BLOCK;
    while !src.is_char_boundary(end) {
        end += 1;
    }
    end
}

/// The first `c` (ASCII) at or after `from`.
#[inline(always)]
pub(crate) fn find<P: Poll>(
    src: &str,
    from: usize,
    c: char,
    p: &P,
) -> Result<Option<usize>, Interrupted> {
    let mut at = from;
    loop {
        let to = block_end::<P>(src, at);
        if let Some(k) = src[at..to].find(c) {
            return Ok(Some(at + k));
        }
        if to == src.len() {
            return Ok(None);
        }
        p.check()?;
        at = to;
    }
}

/// The end of the run of `-` that `at` is in or just past.
#[inline]
fn dashes_end<P: Poll>(b: &[u8], mut at: usize, p: &P) -> Result<usize, Interrupted> {
    let mut next = at.saturating_add(BLOCK);
    while b.get(at..at + 16) == Some(&[b'-'; 16]) {
        at += 16;
        if P::ON && at >= next {
            p.check()?;
            next = at + BLOCK;
        }
    }
    while b.get(at) == Some(&b'-') {
        at += 1;
    }
    Ok(at)
}

/// The closer (`-->` or `--!>`) of a comment whose text starts at `from`: where
/// the text ends and where the closer does. A run of dashes is stepped over at
/// once: only its last two can begin a closer, and searching for `--` again at
/// each took 15 ns a dash.
#[inline(always)]
pub(crate) fn comment_end<P: Poll>(
    src: &str,
    from: usize,
    p: &P,
) -> Result<Option<(usize, usize)>, Interrupted> {
    let b = src.as_bytes();
    let mut at = from;
    let mut after_pair = false;
    let mut to = block_end::<P>(src, at);
    loop {
        // After a pair that closed nothing, the next dash is often the next
        // pair, and finding one byte costs less to set up than finding two.
        let near = if after_pair {
            src[at..to]
                .find('-')
                .filter(|k| b.get(at + k + 1) == Some(&b'-'))
        } else {
            None
        };
        let Some(k) = near.or_else(|| src[at..to].find("--")) else {
            if to == src.len() {
                return Ok(None);
            }
            p.check()?;
            after_pair = false;
            // The block may have ended between two dashes.
            at = if b[to - 1] == b'-' { to - 1 } else { to };
            to = block_end::<P>(src, to);
            continue;
        };
        let mut after = at + k + 2;
        if b.get(after) == Some(&b'-') {
            after = dashes_end(b, after, p)?;
        }
        match b.get(after) {
            Some(b'>') => return Ok(Some((after - 2, after + 1))),
            Some(b'!') if b.get(after + 1) == Some(&b'>') => {
                return Ok(Some((after - 2, after + 2)))
            }
            _ => {
                at = after;
                after_pair = true;
            }
        }
        if P::ON && at >= to {
            p.check()?;
            to = block_end::<P>(src, at);
        }
    }
}

/// The end of an unquoted attribute value: a blank or `>`.
#[inline(always)]
pub(crate) fn unquoted_end<P: Poll>(b: &[u8], from: usize, p: &P) -> Result<usize, Interrupted> {
    let mut i = from;
    loop {
        let to = if P::ON {
            b.len().min(i + BLOCK)
        } else {
            b.len()
        };
        while i < to && !matches!(b[i], b' ' | b'\t' | b'\n' | 0x0c | b'\r' | b'>') {
            i += 1;
        }
        if i < to || to == b.len() {
            return Ok(i);
        }
        p.check()?;
    }
}

/// Raw text keeps references as written; only NUL becomes U+FFFD. A block at a
/// time with an interrupt or without: short searches cost less than one over
/// the input. The copy has room for some NULs from the start, because growing
/// it from nothing took twice its size again at the peak.
pub(crate) fn decode_none<'s, P: Poll>(
    s: &'s str,
    has_nul: bool,
    p: &P,
) -> Result<Cow<'s, str>, Interrupted> {
    if !has_nul {
        return Ok(Cow::Borrowed(s));
    }
    let mut out = String::new();
    let (mut at, mut last) = (0, 0);
    while at < s.len() {
        let to = block_end::<InterruptPoll<'_>>(s, at);
        for (k, _) in s[at..to].match_indices('\0') {
            if out.is_empty() {
                out.reserve_exact(s.len() + s.len() / 8 + 2);
            }
            out.push_str(&s[last..at + k]);
            out.push('\u{fffd}');
            last = at + k + 1;
        }
        p.check()?;
        at = to;
    }
    if last == 0 {
        return Ok(Cow::Borrowed(s));
    }
    out.push_str(&s[last..]);
    Ok(Cow::Owned(out))
}

/// The extent of RCDATA / RAWTEXT / script data starting at `from`: up to the
/// `<` of `</name` followed by a blank, `/` or `>` (case-insensitive), or the
/// end of input. Script data also tracks libxml2's `<!--` escape states, in
/// which `<script` and `</script` nest. Returns the end and whether the end
/// tag was found.
pub(crate) fn scan_raw<P: Poll>(
    src: &str,
    from: usize,
    name: &[u8],
    mode: u8,
    p: &P,
) -> Result<(usize, bool), Interrupted> {
    let b = src.as_bytes();
    let mut m = mode;
    let mut i = from;
    let mut block = &src[..block_end::<P>(src, i)];
    loop {
        if P::ON && i >= block.len() && block.len() < b.len() {
            p.check()?;
            block = &src[..block_end::<P>(src, i)];
        }
        // Next candidate: '<' always; '-' too in the escape states. memchr
        // between '<'s beat a byte loop by 3.0% parse Ir on real pages (long
        // scripts) and lost 0.2% on short synthetic ones.
        let found = if block.as_bytes().get(i) == Some(&b'<') {
            Some(0)
        } else if m == DATA_SCRIPT_ESC1 || m == DATA_SCRIPT_ESC2 {
            block.as_bytes()[i..]
                .iter()
                .position(|&c| c == b'<' || c == b'-')
        } else {
            block[i..].find('<')
        };
        let Some(k) = found else {
            if block.len() == b.len() {
                return Ok((b.len(), false));
            }
            p.check()?;
            i = block.len();
            block = &src[..block_end::<P>(src, i)];
            continue;
        };
        i += k;
        if b[i] == b'-' {
            if b.get(i + 1) == Some(&b'-') && b.get(i + 2) == Some(&b'>') {
                m = tags::DATA_SCRIPT;
            }
            i += 1;
            continue;
        }
        let mut j = i + 1;
        if j < b.len() {
            if m == tags::DATA_SCRIPT && b[j] == b'!' {
                if b.get(j + 1) == Some(&b'-') && b.get(j + 2) == Some(&b'-') {
                    m = DATA_SCRIPT_ESC1;
                }
            } else {
                let solidus = b[j] == b'/';
                if solidus {
                    j += 1;
                }
                if solidus || m == DATA_SCRIPT_ESC1 {
                    let mut k = 0;
                    while j < b.len() && k < name.len() && name[k] == (b[j] | 0x20) {
                        k += 1;
                        j += 1;
                    }
                    if k == name.len() && j < b.len() {
                        let c = b[j];
                        if c == b'>' || c == b'/' || is_ws(c) {
                            if m == DATA_SCRIPT_ESC1 && !solidus {
                                m = DATA_SCRIPT_ESC2;
                            } else if m == DATA_SCRIPT_ESC2 {
                                m = DATA_SCRIPT_ESC1;
                            } else {
                                return Ok((i, true));
                            }
                        }
                    }
                }
            }
        }
        i += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The search this replaced: `--` again at every dash.
    fn by_every_dash(src: &str) -> Option<(usize, usize)> {
        let b = src.as_bytes();
        let mut from = 0;
        loop {
            let d = from + src[from..].find("--")?;
            match b.get(d + 2) {
                Some(b'>') => return Some((d, d + 3)),
                Some(b'!') if b.get(d + 3) == Some(&b'>') => return Some((d, d + 4)),
                _ => from = d + 1,
            }
        }
    }

    #[test]
    fn a_comment_ends_where_it_did() {
        // Every string of up to seven of these, then runs around the 16-byte
        // step.
        for len in 0..=7u32 {
            for n in 0..4usize.pow(len) {
                let s: String = (0..len)
                    .map(|i| ['-', '!', '>', 'a'][n / 4usize.pow(i) % 4])
                    .collect();
                let got = comment_end(&s, 0, &Never).unwrap();
                assert_eq!(got, by_every_dash(&s), "{s:?}");
            }
        }
        for dashes in 0..40 {
            for tail in ["", ">", "!>", "!", "a-->", "!-->", "- ->"] {
                let s = format!("a{}{tail}", "-".repeat(dashes));
                let got = comment_end(&s, 0, &Never).unwrap();
                assert_eq!(got, by_every_dash(&s), "{s:?}");
            }
        }
    }

    #[test]
    fn decode_none_is_a_plain_replace() {
        let fill = "\u{e9}".repeat(BLOCK / 2);
        for s in [
            String::new(),
            "a\0".to_string(),
            "\0".repeat(3 * BLOCK),
            format!("{fill}\0{fill}x\0"),
            format!("x{fill}\0{fill}"),
            format!("x{fill}{fill}"),
            format!("\0{fill}{fill}{fill}"),
            "abc\0\u{20ac}".repeat(BLOCK),
        ] {
            let got = decode_none(&s, true, &Never).unwrap();
            assert_eq!(got, s.replace('\0', "\u{fffd}"));
            assert_eq!(matches!(got, Cow::Borrowed(_)), !s.contains('\0'));
        }
    }
}
