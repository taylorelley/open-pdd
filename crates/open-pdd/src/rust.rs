//! Small, conservative readers for Rust and Verus source text.
//!
//! These read text, not a parsed syntax tree. They are deliberately strict:
//! anything they do not recognise is reported, never silently accepted.

use regex::Regex;
use std::sync::OnceLock;

/// Replace every comment with spaces, keeping byte offsets and newlines, so
/// line numbers stay the same. String and character literals are kept.
pub fn strip_comments(src: &str) -> String {
    strip_comments_impl(src, &mut Vec::new())
}

/// Byte offsets where a line comment (`//`, including `///`) starts: not
/// inside a block comment or a string or character literal.
pub fn line_comment_starts(src: &str) -> Vec<usize> {
    let mut starts = Vec::new();
    strip_comments_impl(src, &mut starts);
    starts
}

fn strip_comments_impl(src: &str, line_starts: &mut Vec<usize>) -> String {
    let b = src.as_bytes();
    let n = b.len();
    let mut out: Vec<u8> = Vec::with_capacity(n);
    let mut i = 0;
    let blank = |c: u8| if c == b'\n' { b'\n' } else { b' ' };
    while i < n {
        let c = b[i];
        let next = if i + 1 < n { b[i + 1] } else { 0 };
        if c == b'/' && next == b'/' {
            line_starts.push(i);
            while i < n && b[i] != b'\n' {
                out.push(b' ');
                i += 1;
            }
            continue;
        }
        if c == b'/' && next == b'*' {
            let mut depth = 0usize;
            while i < n {
                let nx = if i + 1 < n { b[i + 1] } else { 0 };
                if b[i] == b'/' && nx == b'*' {
                    depth += 1;
                    out.extend_from_slice(b"  ");
                    i += 2;
                } else if b[i] == b'*' && nx == b'/' {
                    depth -= 1;
                    out.extend_from_slice(b"  ");
                    i += 2;
                    if depth == 0 {
                        break;
                    }
                } else {
                    out.push(blank(b[i]));
                    i += 1;
                }
            }
            continue;
        }
        // Raw strings: r"..", r#".."#, br"..".
        if c == b'r'
            && (i == 0
                || !is_ident_byte(b[i - 1])
                || (b[i - 1] == b'b' && (i < 2 || !is_ident_byte(b[i - 2]))))
        {
            let mut j = i + 1;
            while j < n && b[j] == b'#' {
                j += 1;
            }
            if j < n && b[j] == b'"' {
                let hashes = j - i - 1;
                let mut end = n;
                let mut k = j + 1;
                while k < n {
                    if b[k] == b'"'
                        && k + hashes < n
                        && b[k + 1..=k + hashes].iter().all(|&h| h == b'#')
                    {
                        end = k + 1 + hashes;
                        break;
                    }
                    k += 1;
                }
                out.extend_from_slice(&b[i..end]);
                i = end;
                continue;
            }
        }
        if c == b'"' {
            out.push(c);
            i += 1;
            while i < n {
                let d = b[i];
                out.push(d);
                i += 1;
                if d == b'\\' && i < n {
                    out.push(b[i]);
                    i += 1;
                } else if d == b'"' {
                    break;
                }
            }
            continue;
        }
        if c == b'\'' {
            // Character literal, or a lifetime / label.
            if next == b'\\' {
                let mut k = i + 2;
                while k < n && b[k] != b'\'' && b[k] != b'\n' {
                    k += 1;
                }
                if k < n && b[k] == b'\'' {
                    out.extend_from_slice(&b[i..=k]);
                    i = k + 1;
                    continue;
                }
            } else if let Some(ch) = src[i + 1..].chars().next() {
                let k = i + 1 + ch.len_utf8();
                if k < n && b[k] == b'\'' {
                    out.extend_from_slice(&b[i..=k]);
                    i = k + 1;
                    continue;
                }
            }
        }
        out.push(c);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_default()
}

fn is_ident_byte(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

/// The identifiers in a piece of code.
pub fn words(s: &str) -> impl Iterator<Item = &str> {
    s.split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .filter(|w| !w.is_empty())
}

/// 1-based line number of a byte offset.
pub fn line_of(text: &str, offset: usize) -> usize {
    text[..offset.min(text.len())]
        .bytes()
        .filter(|&c| c == b'\n')
        .count()
        + 1
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FnKind {
    Exec,
    Spec,
    Proof,
}

#[derive(Debug, Clone)]
pub struct FnHeader {
    pub name: String,
    pub line: usize,
    pub public: bool,
    /// `pub(crate)`, `pub(super)` or `pub(in ..)`: callable from other
    /// modules, though not public API.
    pub restricted: bool,
    /// A method of `impl Trait for Type`: callable wherever the trait is,
    /// with no `pub` on the function itself.
    pub trait_impl: bool,
    pub kind: FnKind,
    /// Byte range of the whole item: its leading comments and attributes,
    /// the header and the body.
    pub start: usize,
    pub end: usize,
    /// Specification sections in source order, for example
    /// ("ensures", ["r == f(x)", "g(r)"]).
    pub sections: Vec<(String, Vec<String>)>,
}

impl FnHeader {
    pub fn clauses(&self, keyword: &str) -> Vec<String> {
        self.sections
            .iter()
            .filter(|(k, _)| k == keyword)
            .flat_map(|(_, c)| c.iter().cloned())
            .collect()
    }
}

const SPEC_KEYWORDS: &[&str] = &[
    "requires",
    "ensures",
    "recommends",
    "decreases",
    "returns",
    "opens_invariants",
    "no_unwind",
    "default_ensures",
    "via",
    "when",
];

fn fn_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\bfn\s+(?:r#)?([A-Za-z_][A-Za-z0-9_]*)").unwrap())
}

fn word_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"[A-Za-z_][A-Za-z0-9_]*(\s*\()?").unwrap())
}

/// Find every function header in comment-free source text.
pub fn fn_headers(code: &str) -> Vec<FnHeader> {
    let b = code.as_bytes();
    let masked = mask_attrs_and_literals(code);
    let mut out = Vec::new();
    for m in fn_re().captures_iter(&masked) {
        let whole = m.get(0).unwrap();
        let name = m[1].to_string();
        // Modifiers: text back to the previous item boundary.
        let start = masked[..whole.start()]
            .rfind([';', '{', '}'])
            .map(|p| p + 1)
            .unwrap_or(0);
        let prefix = &masked[start..whole.start()];
        let mut public = false;
        let mut restricted = false;
        let mut kind = FnKind::Exec;
        for w in word_re().find_iter(prefix) {
            let t = w.as_str();
            if t == "pub" {
                public = true;
            } else if t.starts_with("pub") && t.ends_with('(') {
                restricted = true;
            } else if t == "spec" {
                kind = FnKind::Spec;
            } else if t == "proof" {
                kind = FnKind::Proof;
            }
        }
        // Skip generics, then the parameter list.
        let mut i = whole.end();
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        if i < b.len() && b[i] == b'<' {
            let mut depth = 0i32;
            while i < b.len() {
                match b[i] {
                    b'-' if i + 1 < b.len() && b[i + 1] == b'>' => i += 1,
                    b'<' => depth += 1,
                    b'>' => {
                        depth -= 1;
                        if depth == 0 {
                            i += 1;
                            break;
                        }
                    }
                    _ => {}
                }
                i += 1;
            }
        }
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= b.len() || b[i] != b'(' {
            continue;
        }
        let Some(close) = matching(b, i) else {
            continue;
        };
        // Header tail: up to the body '{' or ';' at depth 0.
        let tail_start = close + 1;
        let mut depth = 0i32;
        let mut j = tail_start;
        while j < b.len() {
            match b[j] {
                b'(' | b'[' => depth += 1,
                b')' | b']' => depth -= 1,
                b'{' | b';' if depth == 0 => break,
                _ => {}
            }
            j += 1;
        }
        let tail = &code[tail_start..j.min(b.len())];
        let end = match b.get(j) {
            Some(b'{') => matching(masked.as_bytes(), j).map_or(b.len(), |c| c + 1),
            Some(_) => j + 1,
            None => b.len(),
        };
        out.push(FnHeader {
            name,
            line: line_of(code, whole.start()),
            public,
            restricted,
            trait_impl: in_trait_impl(&masked, whole.start()),
            kind,
            start,
            end,
            sections: sections(tail),
        });
    }
    out
}

/// Whether the item at `at` is directly inside an `impl Trait for Type`
/// block. `masked` has attributes and literals blanked.
fn in_trait_impl(masked: &str, at: usize) -> bool {
    let b = masked.as_bytes();
    let mut depth = 0i32;
    let mut i = at;
    while i > 0 {
        i -= 1;
        match b[i] {
            b'}' => depth += 1,
            b'{' if depth > 0 => depth -= 1,
            b'{' => {
                let from = masked[..i].rfind([';', '{', '}']).map_or(0, |p| p + 1);
                let head: Vec<&str> = words(&masked[from..i]).collect();
                // `impl<F: for<'a> Fn(&'a u8)> T { .. }` also has both words;
                // treating it as a trait impl is the strict side.
                return head.contains(&"impl") && head.contains(&"for");
            }
            _ => {}
        }
    }
    false
}

/// Index of the bracket matching the one at `open`.
pub fn matching(b: &[u8], open: usize) -> Option<usize> {
    let mut depth = 0i32;
    for (k, &c) in b.iter().enumerate().skip(open) {
        match c {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(k);
                }
            }
            _ => {}
        }
    }
    None
}

/// Split a header tail into its specification sections.
fn sections(tail: &str) -> Vec<(String, Vec<String>)> {
    let b = tail.as_bytes();
    let mut marks: Vec<(String, usize, usize)> = Vec::new();
    let mut depth = 0i32;
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        match c {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth -= 1,
            _ => {}
        }
        if depth == 0
            && (c.is_ascii_alphabetic() || c == b'_')
            && (i == 0 || !is_ident_byte(b[i - 1]))
        {
            let mut k = i;
            while k < b.len() && is_ident_byte(b[k]) {
                k += 1;
            }
            let word = &tail[i..k];
            if SPEC_KEYWORDS.contains(&word) {
                marks.push((word.to_string(), i, k));
            }
            i = k;
            continue;
        }
        i += 1;
    }
    let mut out = Vec::new();
    for (n, (kw, _, end)) in marks.iter().enumerate() {
        let stop = marks.get(n + 1).map(|m| m.1).unwrap_or(tail.len());
        out.push((kw.clone(), split_top_level(&tail[*end..stop])));
    }
    out
}

/// Split on commas that are not inside brackets; drop empty pieces.
pub fn split_top_level(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut cur = String::new();
    for ch in s.chars() {
        match ch {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            ',' if depth == 0 => {
                let t = cur.trim();
                if !t.is_empty() {
                    out.push(t.to_string());
                }
                cur.clear();
                continue;
            }
            _ => {}
        }
        cur.push(ch);
    }
    let t = cur.trim();
    if !t.is_empty() {
        out.push(t.to_string());
    }
    out
}

/// A clause in canonical form, for comparison: whitespace inside string and
/// character literals is kept; elsewhere a run of whitespace is dropped
/// unless it separates two word characters (so `x as u8` never equals
/// `xasu8`) or two operator characters (so `x & &y` never equals `x && y`),
/// where it becomes one space.
pub fn normalise_clause(s: &str) -> String {
    let word = |c: char| c.is_alphanumeric() || c == '_';
    // Characters that join into multi-character operators (`&&`, `..=`, `->`).
    let op = |c: char| "!%&*+-./:<=>^|".contains(c);
    let chars: Vec<char> = s.trim().chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        // Raw strings (r"..", r#".."#, br#".."#): copy through to the closing
        // quote followed by the same number of hashes.
        if c == 'r'
            && (i == 0
                || !word(chars[i - 1])
                || (chars[i - 1] == 'b' && (i < 2 || !word(chars[i - 2]))))
        {
            let mut j = i + 1;
            while j < chars.len() && chars[j] == '#' {
                j += 1;
            }
            if j < chars.len() && chars[j] == '"' {
                let hashes = j - i - 1;
                let mut k = j + 1;
                let mut end = chars.len();
                while k < chars.len() {
                    if chars[k] == '"'
                        && k + hashes < chars.len()
                        && chars[k + 1..=k + hashes].iter().all(|&h| h == '#')
                    {
                        end = k + 1 + hashes;
                        break;
                    }
                    k += 1;
                }
                out.extend(&chars[i..end]);
                i = end;
                continue;
            }
        }
        if c == '"' || c == '\'' {
            // Copy the literal through unchanged (a lifetime has no closing quote
            // on the same token, so only copy when one is found nearby).
            let mut j = i + 1;
            while j < chars.len() && chars[j] != c {
                if chars[j] == '\\' {
                    j += 1;
                }
                j += 1;
            }
            if c == '"' || j <= i + 3 {
                let end = (j + 1).min(chars.len());
                out.extend(&chars[i..end]);
                i = end;
                continue;
            }
        }
        if c.is_whitespace() {
            let mut j = i;
            while j < chars.len() && chars[j].is_whitespace() {
                j += 1;
            }
            let before = out.chars().last();
            let after = chars.get(j).copied();
            if let (Some(b), Some(a)) = (before, after) {
                if (word(b) && word(a)) || (op(b) && op(a)) {
                    out.push(' ');
                }
            }
            i = j;
            continue;
        }
        out.push(c);
        i += 1;
    }
    out
}

/// Blank out attributes (`#[...]`, `#![...]`) and string literals, keeping
/// byte offsets and newlines, so text inside them is never read as an item
/// boundary or a `spec`/`proof`/`pub` modifier.
pub fn mask_attrs_and_literals(code: &str) -> String {
    let b = code.as_bytes();
    let mut out = b.to_vec();
    let blank = |out: &mut Vec<u8>, from: usize, to: usize| {
        for c in out.iter_mut().take(to.min(b.len())).skip(from) {
            if *c != b'\n' {
                *c = b' ';
            }
        }
    };
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'#' {
            let j = attr_bracket(b, i);
            if j < b.len() && b[j] == b'[' {
                if let Some(close) = matching_skipping_strings(b, j) {
                    blank(&mut out, i, close + 1);
                    i = close + 1;
                    continue;
                }
            }
        }
        if let Some(end) = literal_end(b, i) {
            blank(&mut out, i, end);
            i = end;
            continue;
        }
        i += 1;
    }
    // Blanked ranges start and end on ASCII delimiters, so whole characters
    // are replaced and the result is valid UTF-8 of the same length.
    String::from_utf8(out).unwrap_or_else(|_| code.to_string())
}

/// Blank out string and character literals outside attributes, keeping
/// byte offsets and newlines. Attributes are kept whole (with any strings
/// in them, such as `cfg(feature = "...")`), so a check can still read
/// them, while text in an ordinary string is never read as code.
pub fn mask_literals_outside_attrs(code: &str) -> String {
    let b = code.as_bytes();
    let mut out = b.to_vec();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'#' {
            let j = attr_bracket(b, i);
            if j < b.len() && b[j] == b'[' {
                if let Some(close) = matching_skipping_strings(b, j) {
                    i = close + 1;
                    continue;
                }
            }
        }
        if let Some(end) = literal_end(b, i) {
            for c in out.iter_mut().take(end.min(b.len())).skip(i) {
                if *c != b'\n' {
                    *c = b' ';
                }
            }
            i = end;
            continue;
        }
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| code.to_string())
}

/// Index just past the string literal starting at `open` (a `"`).
fn string_end(b: &[u8], open: usize) -> usize {
    let mut j = open + 1;
    while j < b.len() && b[j] != b'"' {
        if b[j] == b'\\' {
            j += 1;
        }
        j += 1;
    }
    (j + 1).min(b.len())
}

/// If a string, raw string or character literal starts at `i`, the index
/// just past it. Raw strings (`r"..."`, `r#"..."#`, `br#"..."#`) end only at a
/// quote followed by the same number of hashes. A lifetime (`'a`) is not a
/// literal.
fn literal_end(b: &[u8], i: usize) -> Option<usize> {
    let word = |c: u8| c.is_ascii_alphanumeric() || c == b'_' || c >= 0x80;
    match b[i] {
        b'"' => Some(string_end(b, i)),
        b'r' if i == 0 || !word(b[i - 1]) || (b[i - 1] == b'b' && (i < 2 || !word(b[i - 2]))) => {
            let mut j = i + 1;
            while j < b.len() && b[j] == b'#' {
                j += 1;
            }
            if j >= b.len() || b[j] != b'"' {
                return None;
            }
            let hashes = j - i - 1;
            let mut k = j + 1;
            while k < b.len() {
                if b[k] == b'"'
                    && k + hashes < b.len()
                    && b[k + 1..=k + hashes].iter().all(|&h| h == b'#')
                {
                    return Some(k + 1 + hashes);
                }
                k += 1;
            }
            Some(b.len())
        }
        b'\'' => {
            let mut j = i + 1;
            if j < b.len() && b[j] == b'\\' {
                j += 2;
                while j < b.len() && j <= i + 12 && b[j] != b'\'' {
                    j += 1;
                }
            } else if j < b.len() {
                // One character, possibly multi-byte UTF-8.
                j += 1;
                while j < b.len() && (b[j] & 0xC0) == 0x80 {
                    j += 1;
                }
            }
            (j < b.len() && b[j] == b'\'').then_some(j + 1)
        }
        _ => None,
    }
}

/// Like `matching`, but brackets inside literals do not count.
/// Where the `[` of an attribute starting at the `#` at `i` would be: past
/// an optional `!`, with the whitespace Rust allows around it.
pub fn attr_bracket(b: &[u8], i: usize) -> usize {
    let skip = |mut j: usize| {
        while j < b.len() && b[j].is_ascii_whitespace() {
            j += 1;
        }
        j
    };
    let j = skip(i + 1);
    if b.get(j) == Some(&b'!') {
        skip(j + 1)
    } else {
        j
    }
}

pub fn matching_skipping_strings(b: &[u8], open: usize) -> Option<usize> {
    let mut depth = 0i32;
    let mut k = open;
    while k < b.len() {
        match b[k] {
            _ if literal_end(b, k).is_some() => {
                k = literal_end(b, k).unwrap_or(k + 1);
                continue;
            }
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(k);
                }
            }
            _ => {}
        }
        k += 1;
    }
    None
}

/// If the clause is exactly one call `path::name(args)`, return `name`.
pub fn called_predicate(clause: &str) -> Option<String> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        Regex::new(r"^(?:[A-Za-z_][A-Za-z0-9_]*::)*([A-Za-z_][A-Za-z0-9_]*)\(").unwrap()
    });
    let c = normalise_clause(clause);
    let m = re.captures(&c)?;
    let open = m.get(0)?.end() - 1;
    let close = matching(c.as_bytes(), open)?;
    if close + 1 == c.len() {
        Some(m[1].to_string())
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_comments_keeps_lines_and_strings() {
        let src = "a // x\n/* y\n z */ b \"// s\" '/' r#\"/*\"# c";
        let s = strip_comments(src);
        assert_eq!(s.lines().count(), src.lines().count());
        assert!(s.contains("\"// s\""));
        assert!(s.contains("'/'"));
        assert!(s.contains("r#\"/*\"#"));
        assert!(s.ends_with(" c"));
        assert!(!s.contains('x') && !s.contains('y'));
    }

    #[test]
    fn nested_block_comments() {
        let s = strip_comments("a /* x /* y */ z */ b");
        assert_eq!(s.trim_start_matches('a').trim(), "b");
    }

    #[test]
    fn lifetimes_are_not_chars() {
        let s = strip_comments("fn f<'a>(x: &'a u8) // c\n");
        assert!(s.contains("&'a u8"));
        assert!(!s.contains('c'));
    }

    #[test]
    fn reads_verus_headers() {
        let src = r#"
pub open spec fn p(x: u8) -> bool { x > 1 }
proof fn lemma(x: u8) ensures p(x) ==> x > 0, { }
fn helper(b: u8) -> (r: bool) ensures r == p(b), { true }
pub fn api(s: &[u8], n: usize) -> (r: Option<u16>)
    requires
        pre(s@, n),
    ensures
        post(s@, r),
        r matches Some(v) ==> v <= 4095,
    decreases n,
{
    None
}
pub(crate) fn internal() {}
"#;
        let h = fn_headers(&strip_comments(src));
        let names: Vec<_> = h.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["p", "lemma", "helper", "api", "internal"]);
        assert_eq!(h[0].kind, FnKind::Spec);
        assert_eq!(h[1].kind, FnKind::Proof);
        assert!(!h[2].public && h[2].kind == FnKind::Exec);
        assert!(h[3].public);
        assert_eq!(h[3].clauses("requires"), ["pre(s@, n)"]);
        assert_eq!(
            h[3].clauses("ensures"),
            ["post(s@, r)", "r matches Some(v) ==> v <= 4095"]
        );
        assert_eq!(h[3].clauses("decreases"), ["n"]);
        assert!(!h[4].public);
    }

    #[test]
    fn raw_strings_keep_their_contents() {
        assert_ne!(
            normalise_clause(r##"post(r#"a " : b"#, r)"##),
            normalise_clause(r##"post(r#"a ":b"#, r)"##)
        );
        assert_eq!(
            normalise_clause(r##"post( r#"a " : b"# , r )"##),
            r##"post(r#"a " : b"#,r)"##
        );
        assert_ne!(
            normalise_clause("post(x as u8, r)"),
            normalise_clause("post(xasu8, r)")
        );
    }

    #[test]
    fn operator_boundaries_are_kept() {
        assert_ne!(
            normalise_clause("post(x & &y == z, r)"),
            normalise_clause("post(x && y == z, r)")
        );
        assert_eq!(
            normalise_clause("post( x&&y , r )"),
            normalise_clause("post(x && y, r)")
        );
        assert_eq!(
            normalise_clause("post(a, (b))"),
            normalise_clause("post(a,(b))")
        );
    }

    #[test]
    fn raw_string_attribute_does_not_hide_items() {
        let src = "#[doc = r#\" \" ] \"#]\npub fn unbound() {}\n";
        let h = fn_headers(src);
        assert_eq!(h.len(), 1, "{h:?}");
        assert_eq!(h[0].name, "unbound");
        let src = "#[doc = '\"']\npub fn after_char() {}\n";
        assert_eq!(fn_headers(src)[0].name, "after_char");
    }

    #[test]
    fn headers_know_their_reach_and_extent() {
        let src = "use a::b;\n/// [AB-01] doc\npub(crate) fn f() -> u8 { 1 }\nimpl Iterator for X {\n    fn next(&mut self) { g() }\n}\nimpl X { fn own(&self) {} }\n";
        let h = fn_headers(&strip_comments(src));
        assert!(h[0].restricted && !h[0].public && !h[0].trait_impl);
        assert!(src[h[0].start..h[0].end].contains("[AB-01] doc"));
        assert!(src[h[0].start..h[0].end].ends_with("{ 1 }"));
        assert!(h[1].trait_impl);
        assert!(!h[2].trait_impl);
    }

    #[test]
    fn predicate_calls() {
        assert_eq!(
            called_predicate("spec::post(s@, r)").as_deref(),
            Some("post")
        );
        assert_eq!(called_predicate(" post( s@ , r ) "), Some("post".into()));
        assert_eq!(called_predicate("post(s@, r) && true"), None);
        assert_eq!(called_predicate("post(a) || q(b)"), None);
        assert_eq!(called_predicate("r == x"), None);
    }
}
