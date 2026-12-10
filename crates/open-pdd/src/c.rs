//! Conservative readers for C source text with ACSL annotations.
//!
//! Like rust.rs, these read text, not a parsed syntax tree, and are
//! deliberately strict: anything they do not recognise is reported, never
//! silently accepted. The scope is the style open-pdd examples use: one
//! function definition per declaration, contracts in `/*@ ... */` blocks
//! directly above the definition, and spec predicates/logic functions
//! defined in ACSL blocks.

use crate::rust::{self, FnHeader, FnKind};

/// A C function definition or ACSL logic/predicate definition found in
/// source text, mapped onto the shared [`FnHeader`].
#[derive(Debug, Clone)]
pub struct CFound {
    pub header: FnHeader,
}

/// Keywords that look like a function name but are not (control flow,
/// type keywords, ...). A definition named one of these is never accepted.
const NOT_A_NAME: &[&str] = &[
    "if", "else", "while", "for", "switch", "case", "do", "return", "goto", "sizeof", "typedef",
    "struct", "union", "enum", "static", "inline", "const", "unsigned", "signed", "void", "char",
    "short", "int", "long", "float", "double", "bool",
];

/// Blank out ordinary comments, keeping ACSL (`/*@ ... */`) blocks and all
/// offsets/newlines. String and character literals are preserved.
pub fn strip_ordinary_comments(src: &str) -> String {
    let b = src.as_bytes();
    let n = b.len();
    let mut out = Vec::with_capacity(n);
    let blank = |c: u8| if c == b'\n' { b'\n' } else { b' ' };
    let mut i = 0;
    while i < n {
        // ACSL block: keep verbatim.
        if i + 2 < n && b[i] == b'/' && b[i + 1] == b'*' && b[i + 2] == b'@' {
            let mut j = i + 3;
            while j + 1 < n && !(b[j] == b'*' && b[j + 1] == b'/') {
                j += 1;
            }
            let end = (j + 2).min(n);
            out.extend_from_slice(&b[i..end]);
            i = end;
            continue;
        }
        if i + 1 < n && b[i] == b'/' && b[i + 1] == b'*' {
            let mut j = i + 2;
            while j + 1 < n && !(b[j] == b'*' && b[j + 1] == b'/') {
                j += 1;
            }
            let end = (j + 2).min(n);
            for k in i..end {
                out.push(blank(b[k]));
            }
            i = end;
            continue;
        }
        if i + 1 < n && b[i] == b'/' && b[i + 1] == b'/' {
            while i < n && b[i] != b'\n' {
                out.push(blank(b[i]));
                i += 1;
            }
            continue;
        }
        if b[i] == b'"' || b[i] == b'\'' {
            // Copy the literal through unchanged.
            let q = b[i];
            let mut j = i + 1;
            while j < n && b[j] != q {
                if b[j] == b'\\' && j + 1 < n {
                    j += 1;
                }
                j += 1;
            }
            let end = (j + 1).min(n);
            out.extend_from_slice(&b[i..end]);
            i = end;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_default()
}

/// The spans of ACSL blocks (`/*@ ... */`) in `code`, as (start, end)
/// byte offsets.
fn acsl_blocks(code: &str) -> Vec<(usize, usize)> {
    let b = code.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i + 2 < b.len() {
        if b[i] == b'/' && b[i + 1] == b'*' && b[i + 2] == b'@' {
            let mut j = i + 3;
            while j + 1 < b.len() && !(b[j] == b'*' && b[j + 1] == b'/') {
                j += 1;
            }
            let end = (j + 2).min(b.len());
            out.push((i, end));
            i = end;
        } else {
            i += 1;
        }
    }
    out
}

fn in_acsl(blocks: &[(usize, usize)], pos: usize) -> bool {
    blocks.iter().any(|&(s, e)| pos >= s && pos < e)
}

/// Split an ACSL block body into clauses at top-level `;`.
fn acsl_clauses(body: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut cur = String::new();
    for ch in body.chars() {
        match ch {
            '(' | '[' | '{' => {
                depth += 1;
                cur.push(ch);
            }
            ')' | ']' | '}' => {
                depth -= 1;
                cur.push(ch);
            }
            ';' if depth == 0 => {
                push_clause(&mut out, &cur);
                cur.clear();
            }
            _ => cur.push(ch),
        }
    }
    push_clause(&mut out, &cur);
    out
}

fn push_clause(out: &mut Vec<(String, String)>, raw: &str) {
    let t = raw.trim();
    if t.is_empty() {
        return;
    }
    // The first word is the clause keyword; the rest is the clause text.
    let mut words = t.splitn(2, char::is_whitespace);
    let Some(kw) = words.next() else { return };
    let rest = words.next().unwrap_or("").trim().to_string();
    if rest.is_empty() {
        return;
    }
    out.push((kw.to_string(), rest));
}

/// Find every function definition and ACSL logic/predicate definition in
/// comment-free (ordinary comments blanked, ACSL kept) C source text.
pub fn c_definitions(code: &str) -> Vec<CFound> {
    let stripped = strip_ordinary_comments(code);
    let blocks = acsl_blocks(&stripped);
    let b = stripped.as_bytes();
    let mut out = Vec::new();
    // Pending contract clauses collected from ACSL blocks since the last
    // separator (`;` or `}` outside ACSL) — contracts bind to the next
    // definition only.
    let mut pending: Vec<(String, String)> = Vec::new();
    let mut i = 0;
    while i < b.len() {
        // Inside an ACSL block: collect logic/predicate definitions and
        // clause candidates; the scanner jumps past the block.
        if let Some(&(s, e)) = blocks.iter().find(|&&(s2, e2)| i >= s2 && i < e2) {
            let body = &stripped[s + 3..e.saturating_sub(2)];
            for (kw, text) in acsl_clauses(body) {
                match kw.as_str() {
                    "predicate" | "logic" => {
                        // `predicate name(args) = expr` — push_clause already
                        // split at whitespace; re-parse the definition form.
                        if let Some(found) = logic_definition(&text, rust::line_of(code, s)) {
                            out.push(found);
                        }
                    }
                    "requires" | "ensures" | "assigns" | "allocates" => {
                        pending.push((kw.clone(), text));
                    }
                    // Unmapped clause keywords are not part of the bound
                    // contract; the gate compares requires/ensures text.
                    _ => {}
                }
            }
            i = e;
            continue;
        }
        // Separators clear pending contracts.
        if b[i] == b';' || b[i] == b'}' {
            pending.clear();
            i += 1;
            continue;
        }
        // Candidate function definition: identifier '(' ... ')' then '{'.
        if (b[i] as char).is_alphabetic() || b[i] == b'_' {
            let mut j = i;
            while j < b.len() && (b[j] as char).is_alphanumeric() || (j < b.len() && b[j] == b'_') {
                j += 1;
            }
            let name = &stripped[i..j];
            if !NOT_A_NAME.contains(&name) {
                if let Some(k) = definition_at(&stripped, &blocks, j) {
                    let mut sections: Vec<(String, Vec<String>)> = Vec::new();
                    for kw in ["requires", "ensures", "assigns"] {
                        let clauses: Vec<String> = pending
                            .iter()
                            .filter(|(k, _)| k == kw)
                            .map(|(_, t)| t.clone())
                            .collect();
                        if !clauses.is_empty() {
                            sections.push((kw.to_string(), clauses));
                        }
                    }
                    let public = !line_prefix_is_static(&stripped, i);
                    out.push(CFound {
                        header: FnHeader {
                            name: name.to_string(),
                            line: rust::line_of(code, i),
                            public,
                            kind: FnKind::Exec,
                            sections,
                        },
                        });
                    pending.clear();
                    i = k;
                    continue;
                }
            }
            i = j;
            continue;
        }
        i += 1;
    }
    out
}

/// A function definition starting at the identifier `start..name_end`?
/// Returns the offset just past the opening `{` when the identifier is a
/// function name followed by a parameter list and a body.
fn definition_at(code: &str, blocks: &[(usize, usize)], name_end: usize) -> Option<usize> {
    let b = code.as_bytes();
    let mut j = name_end;
    while j < b.len() && (b[j] as char).is_ascii_whitespace() {
        j += 1;
    }
    if j >= b.len() || b[j] != b'(' {
        return None;
    }
    // Match the parameter list, skipping strings and any ACSL inside it.
    let mut depth = 0i32;
    let mut k = j;
    while k < b.len() {
        if in_acsl(blocks, k) {
            // Skip to the end of this ACSL block.
            let &(_, e) = blocks.iter().find(|&&(_, e2)| k < e2).unwrap();
            k = e;
            continue;
        }
        match b[k] {
            b'"' | b'\'' => {
                let q = b[k];
                k += 1;
                while k < b.len() && b[k] != q {
                    if b[k] == b'\\' {
                        k += 1;
                    }
                    k += 1;
                }
            }
            b'(' => depth += 1,
            b')' => {
                depth -= 1;
                if depth == 0 {
                    k += 1;
                    break;
                }
            }
            _ => {}
        }
        k += 1;
    }
    if depth != 0 {
        return None;
    }
    while k < b.len() && (b[k] as char).is_ascii_whitespace() {
        k += 1;
    }
    // A body must follow on this definition; '{' may be on the next line.
    if k < b.len() && b[k] == b'{' && !in_acsl(blocks, k) {
        return Some(k + 1);
    }
    None
}

fn line_prefix_is_static(code: &str, pos: usize) -> bool {
    let line_start = code[..pos].rfind('\n').map(|p| p + 1).unwrap_or(0);
    let prefix = &code[line_start..pos];
    prefix
        .split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .any(|w| w == "static")
}

/// Parse `predicate name(args) = expr` / `logic name(args)` from an ACSL
/// clause whose text followed the keyword.
fn logic_definition(text: &str, line: usize) -> Option<CFound> {
    let t = text.trim();
    // The name runs up to '(' (the parameter list) or whitespace.
    let name: String = t
        .chars()
        .take_while(|c| c.is_alphanumeric() || *c == '_' || *c == ':')
        .collect();
    if name.is_empty()
        || !name
            .chars()
            .next()
            .is_some_and(|c| c.is_alphabetic() || c == '_')
    {
        return None;
    }
    Some(CFound {
        header: FnHeader {
            name: name.to_string(),
            line,
            public: true,
            kind: FnKind::Spec,
            sections: Vec::new(),
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_acsl_and_blanks_ordinary_comments() {
        let src = "/*@ requires a > 0; */\n/* plain */ int f(void) { return a; } // tail\n";
        let s = strip_ordinary_comments(src);
        assert!(s.contains("/*@ requires a > 0; */"));
        assert!(!s.contains("plain"));
        assert!(!s.contains("tail"));
        assert_eq!(s.lines().count(), src.lines().count());
    }

    #[test]
    fn finds_function_definitions_with_contracts() {
        let src = r#"
/*@ requires rb_count_ok(r) && r->count < RB_CAP;
    assigns *r;
    ensures \result == true; */
bool rb_write(rb_t *r, unsigned char b) {
  return true;
}

static int helper(void) {
  return 0;
}
"#;
        let found = c_definitions(src);
        let names: Vec<&str> = found.iter().map(|f| f.header.name.as_str()).collect();
        assert_eq!(names, ["rb_write", "helper"]);
        assert!(found[0].header.public);
        assert!(!found[1].header.public);
        let ensures = found[0].header.clauses("ensures");
        assert_eq!(ensures, vec!["\\result == true"]);
        let assigns = found[0].header.clauses("assigns");
        assert_eq!(assigns, vec!["*r"]);
    }

    #[test]
    fn contracts_do_not_leap_over_separators() {
        let src = r#"
/*@ ensures \result == 1; */
int a(void);
int b(void) { return 2; }
"#;
        // `int a(void);` is a declaration ending in ';', which clears the
        // pending contract; b's definition must not inherit it.
        let found = c_definitions(src);
        assert!(
            found.iter().all(|f| f.header.clauses("ensures").is_empty()),
            "{found:?}"
        );
    }

    #[test]
    fn finds_acsl_predicates() {
        let src = "/*@ predicate rb_count_ok(rb_t *r) = r->count <= RB_CAP; */\n";
        let found = c_definitions(src);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].header.name, "rb_count_ok");
        assert_eq!(found[0].header.kind, FnKind::Spec);
    }

    #[test]
    fn control_flow_is_not_a_definition() {
        let src = r#"
int f(int x) {
  if (x > 0) {
    while (x > 1) { x -= 1; }
  }
  return x;
}
"#;
        let found = c_definitions(src);
        let names: Vec<&str> = found.iter().map(|f| f.header.name.as_str()).collect();
        assert_eq!(names, ["f"]);
    }
}
