//! What a hand edit of a `.java` file CHANGES, read from the text of the edit alone (Sprint 28g S0, D1).
//!
//! The blunt gate in [`crate::editgate`] asks only "is this a Java file". This module asks the
//! question the deliverable is about: does the edit perform a refactoring a jawata tool already
//! performs, and if so which tool and which call?
//!
//! # What this can and cannot see
//!
//! It reads `old_string` and `new_string` and nothing else — no AST, no other file, no earlier
//! edit. That is a hard limit and it is stated here rather than discovered in review: the shapes
//! below are the ones whose DIFF is recognisable by itself. A call site that gained an argument
//! because a signature changed elsewhere, a statement block moved between two methods across two
//! edits, a new interface assembled from methods a class already had — each is textually
//! indistinguishable from authoring, and a classifier that refused them would refuse authoring.
//! So it does not. The replay against the Sprint 8 census (`tests`, gated on
//! `JAWATA_CENSUS_EDITS`) measures how much that costs, and the number is in the plan, not here.
//!
//! # Precision over recall, on purpose
//!
//! A shape is claimed only when the whole diff is explained by it. Every rule therefore starts from
//! "the token streams, with comments removed, agree except for X" and refuses nothing it cannot
//! fully account for. A false refusal blocks real work in every session that deploys this; a miss
//! costs one hand edit that a tool would have done.

/// One recognised refactoring: what it is, which tool does it, and the call that does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shape {
    pub name: &'static str,
    pub tool: &'static str,
    pub call: &'static str,
}

const IMPORT: Shape = Shape {
    name: "an import added, removed or qualified by hand",
    tool: "organize_imports",
    call: "organize_imports(filePath=…)",
};
const VISIBILITY: Shape = Shape {
    name: "a visibility change",
    tool: "change_method_signature",
    call: "change_method_signature(visibility=…, symbol=pkg.Type#member)",
};
const RENAME: Shape = Shape {
    name: "a rename",
    tool: "rename_symbol",
    call: "rename_symbol(symbol=…, newName=…)",
};
const SIGNATURE: Shape = Shape {
    name: "a parameter-list change on a declaration",
    tool: "change_method_signature",
    call: "change_method_signature(kind=change_signature, symbol=pkg.Type#method, newParameters=[…])",
};
const RECORD_COMPONENT: Shape = Shape {
    name: "a record component added",
    tool: "data",
    call: "data(kind=add_record_component, symbol=pkg.Record, componentName=…, componentType=…)",
};
const DELETE_MEMBER: Shape = Shape {
    name: "a private member deleted",
    tool: "apply_cleanup",
    call: "apply_cleanup(kind=remove_dead_code, symbol=pkg.Type#member)",
};
const EXTRACT_METHOD: Shape = Shape {
    name: "a range extracted into a new method",
    tool: "extract",
    call: "extract(kind=method, filePath=…, startLine=…, endLine=…, methodName=…)",
};
const EQUALITY_PAIR: Shape = Shape {
    name: "an equality pair started by hand",
    tool: "generate",
    call: "generate(kind=equals_hashcode, typeName=pkg.Type, fields=[…])",
};
const STRING_FORM: Shape = Shape {
    name: "a string form started by hand",
    tool: "generate",
    call: "generate(kind=tostring, typeName=pkg.Type, fields=[…])",
};
const FIELD_CONSTRUCTOR: Shape = Shape {
    name: "a constructor over fields started by hand",
    tool: "generate",
    call: "generate(kind=constructor, typeName=pkg.Type, fields=[…])",
};

/// The shape an edit performs, or `None` for everything this cannot account for — which is the
/// answer for all authoring.
///
/// `old` is empty for a `Write` (a whole file), and a whole file is never a refactoring of itself.
pub fn classify(old: &str, new: &str) -> Option<Shape> {
    if old.trim().is_empty() {
        return None;
    }
    // A pair that differs only in comment text is prose, not a shape (28h-bugfixes z200).
    let (old_code, new_code) = (strip_comments(old), strip_comments(new));
    if old_code == new_code {
        return None;
    }
    let (ot, nt) = (tokens(&old_code), tokens(&new_code));
    if let Some(s) = import_shape(old, new, &ot, &nt) {
        return Some(s);
    }
    if let Some(s) = visibility_shape(&ot, &nt) {
        return Some(s);
    }
    if let Some(s) = rename_shape(&ot, &nt) {
        return Some(s);
    }
    if let Some(s) = signature_shape(&ot, &nt) {
        return Some(s);
    }
    if let Some(s) = delete_member_shape(&ot, &nt) {
        return Some(s);
    }
    if let Some(s) = generator_shape(&ot, &nt) {
        return Some(s);
    }
    extract_method_shape(old, new)
}

// ---- tokens ---------------------------------------------------------------------------------

/// The text with its comments removed: `//` to the end of the line, `/* ... */` ranges, the text before a first
/// `*/` (a fragment that begins mid-doc-comment), and any line whose trimmed start is `*` or `///` (a continuation
/// of a Javadoc block). String and char literals are left intact; line breaks are kept (28h-bugfixes z200).
pub fn strip_comments(src: &str) -> String {
    let src = match (src.find("*/"), src.find("/*")) {
        (Some(close), open) if open.map_or(true, |o| close < o) => &src[close + 2..],
        _ => src,
    };
    let b = src.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'/' && b.get(i + 1) == Some(&b'/') {
            while i < b.len() && b[i] != b'\n' {
                i += 1;
            }
        } else if b[i] == b'/' && b.get(i + 1) == Some(&b'*') {
            i += 2;
            while i < b.len() && !(b[i] == b'*' && b.get(i + 1) == Some(&b'/')) {
                if b[i] == b'\n' {
                    out.push(b'\n');
                }
                i += 1;
            }
            i = (i + 2).min(b.len());
        } else if b[i] == b'"' || b[i] == b'\'' {
            let quote = b[i];
            let start = i;
            i += 1;
            while i < b.len() && b[i] != quote {
                if b[i] == b'\\' {
                    i += 1;
                }
                i += 1;
            }
            i = (i + 1).min(b.len());
            out.extend_from_slice(&b[start..i]);
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    let text = String::from_utf8_lossy(&out).into_owned();
    text.split('\n')
        .filter(|line| {
            let t = line.trim_start();
            !(t.starts_with('*') || t.starts_with("///"))
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// True when `fragment` occurs in `file_text` and EVERY occurrence lies wholly inside a comment of that file, by a
/// comment-aware scan that knows string and char literals, `//` and `/* */` (28h-bugfixes z200). An empty fragment is never
/// inside a comment.
pub fn lies_in_comment(file_text: &str, fragment: &str) -> bool {
    if fragment.is_empty() {
        return false;
    }
    let hits: Vec<usize> = file_text.match_indices(fragment).map(|(at, _)| at).collect();
    if hits.is_empty() {
        return false;
    }
    let mask = comment_mask(file_text.as_bytes());
    hits.iter().all(|&at| (at..at + fragment.len()).all(|k| mask[k]))
}

/// One flag per byte of `b`: true where the byte is part of a comment (delimiters included).
fn comment_mask(b: &[u8]) -> Vec<bool> {
    let mut mask = vec![false; b.len()];
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'/' && b.get(i + 1) == Some(&b'/') {
            while i < b.len() && b[i] != b'\n' {
                mask[i] = true;
                i += 1;
            }
        } else if b[i] == b'/' && b.get(i + 1) == Some(&b'*') {
            let start = i;
            i += 2;
            while i < b.len() && !(b[i] == b'*' && b.get(i + 1) == Some(&b'/')) {
                i += 1;
            }
            i = (i + 2).min(b.len());
            for flag in &mut mask[start..i] {
                *flag = true;
            }
        } else if b[i] == b'"' || b[i] == b'\'' {
            let quote = b[i];
            i += 1;
            while i < b.len() && b[i] != quote {
                if b[i] == b'\\' {
                    i += 1;
                }
                i += 1;
            }
            i = (i + 1).min(b.len());
        } else {
            i += 1;
        }
    }
    mask
}

/// Java tokens with comments and whitespace removed. A string or char literal is ONE token, so a
/// change inside a literal is a change of that token and never reads as a rename.
fn tokens(src: &str) -> Vec<String> {
    // An edit often begins in the middle of a doc comment; everything up to its closing `*/` is
    // comment, or its words would read as code and every such edit would look like a rewrite.
    let src = match (src.find("*/"), src.find("/*")) {
        (Some(close), open) if open.map_or(true, |o| close < o) => &src[close + 2..],
        _ => src,
    };
    let chars: Vec<char> = src.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        if c.is_whitespace() {
            i += 1;
        } else if c == '/' && next == Some('/') {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
        } else if c == '/' && next == Some('*') {
            i += 2;
            while i < chars.len() && !(chars[i] == '*' && chars.get(i + 1).copied() == Some('/')) {
                i += 1;
            }
            i += 2;
        } else if c == '"' || c == '\'' {
            let quote = c;
            let start = i;
            i += 1;
            while i < chars.len() && chars[i] != quote {
                if chars[i] == '\\' {
                    i += 1;
                }
                i += 1;
            }
            i += 1;
            out.push(chars[start..i.min(chars.len())].iter().collect());
        } else if c.is_alphanumeric() || c == '_' || c == '$' {
            let start = i;
            while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_' || chars[i] == '$') {
                i += 1;
            }
            out.push(chars[start..i].iter().collect());
        } else {
            out.push(c.to_string());
            i += 1;
        }
    }
    out
}

fn is_ident(t: &str) -> bool {
    t.chars().next().is_some_and(|c| c.is_alphabetic() || c == '_' || c == '$')
        && !KEYWORDS.contains(&t)
}

const KEYWORDS: &[&str] = &[
    "abstract", "assert", "boolean", "break", "byte", "case", "catch", "char", "class", "const",
    "continue", "default", "do", "double", "else", "enum", "extends", "final", "finally", "float",
    "for", "goto", "if", "implements", "import", "instanceof", "int", "interface", "long", "native",
    "new", "package", "private", "protected", "public", "return", "short", "static", "strictfp",
    "super", "switch", "synchronized", "this", "throw", "throws", "transient", "try", "void",
    "volatile", "while", "true", "false", "null",
];

// ---- imports --------------------------------------------------------------------------------

fn import_shape(old: &str, new: &str, ot: &[String], nt: &[String]) -> Option<Shape> {
    // Import lines added or removed, everything else equal.
    let strip = |s: &str| -> Vec<String> {
        tokens(
            &s.lines()
                .filter(|l| !l.trim_start().starts_with("import "))
                .collect::<Vec<_>>()
                .join("\n"),
        )
    };
    let imports = |s: &str| s.lines().filter(|l| l.trim_start().starts_with("import ")).count();
    if (imports(old) > 0 || imports(new) > 0) && strip(old) == strip(new) {
        return Some(IMPORT);
    }
    // A simple type name replaced by its fully qualified form, and nothing else changed.
    if qualification_only(ot, nt) {
        return Some(IMPORT);
    }
    None
}

/// `new` is `old` with some identifier `T` rewritten to `pkg.sub.T` (lower-case package segments).
fn qualification_only(old: &[String], new: &[String]) -> bool {
    let (mut i, mut j, mut changed) = (0, 0, false);
    while i < old.len() && j < new.len() {
        if old[i] == new[j] {
            i += 1;
            j += 1;
            continue;
        }
        // new[j..] must read  seg . seg . … . old[i]  with lower-case segments.
        let mut k = j;
        let mut segments = 0;
        while let (Some(seg), Some(dot)) = (new.get(k), new.get(k + 1)) {
            let lower = seg.chars().next().is_some_and(char::is_lowercase) && is_ident(seg);
            if lower && dot == "." {
                segments += 1;
                k += 2;
            } else {
                break;
            }
        }
        if segments > 0 && new.get(k) == Some(&old[i]) {
            changed = true;
            i += 1;
            j = k + 1;
        } else {
            return false;
        }
    }
    changed && i == old.len() && j == new.len()
}

// ---- visibility, rename ---------------------------------------------------------------------

fn visibility_shape(ot: &[String], nt: &[String]) -> Option<Shape> {
    const V: [&str; 3] = ["public", "protected", "private"];
    let strip = |t: &[String]| -> Vec<String> { t.iter().filter(|x| !V.contains(&x.as_str())).cloned().collect() };
    if ot == nt || strip(ot) != strip(nt) {
        return None;
    }
    // change_method_signature changes a METHOD's or a CONSTRUCTOR's visibility only. A type's or a field's
    // visibility is not its job, so a hand edit of one names no tool.
    let first_difference = ot.iter().zip(nt).position(|(a, b)| a != b).unwrap_or(ot.len());
    declares_a_method_or_constructor(ot, first_difference).then_some(VISIBILITY)
}

/// Whether the declaration that the tokens from `from` begin is a method or a constructor: a `(` comes before any
/// token that ends or begins a type, a field's initialiser or a body (`class`, `interface`, `enum`, `record`, `=`, `;`, `{`).
fn declares_a_method_or_constructor(tokens: &[String], from: usize) -> bool {
    for t in tokens.iter().skip(from) {
        match t.as_str() {
            "(" => return true,
            "class" | "interface" | "enum" | "record" | "=" | ";" | "{" | "}" => return false,
            _ => {}
        }
    }
    false
}

fn rename_shape(ot: &[String], nt: &[String]) -> Option<Shape> {
    if ot.len() != nt.len() {
        return None;
    }
    let mut pair: Option<(&String, &String)> = None;
    let mut at_a_declaration = false;
    for (i, (a, b)) in ot.iter().zip(nt).enumerate() {
        if a == b {
            continue;
        }
        if !is_ident(a) || !is_ident(b) {
            return None;
        }
        match pair {
            None => pair = Some((a, b)),
            Some((x, y)) if x == a && y == b => {}
            Some(_) => return None,
        }
        at_a_declaration |= declares(ot, i);
    }
    // A rename changes the NAME OF A DECLARATION. Swapping one identifier for another at every
    // use (`Wait.SPIN` -> `Wait.BLOCK`, `System.err` -> `System.out`, `HashMap` ->
    // `ConcurrentHashMap`) is a different edit, and a tool that renames declarations does not do it.
    // The held-out look refused those as renames until this was required.
    (pair.is_some() && at_a_declaration).then_some(RENAME)
}

/// Whether the identifier at `i` is being DECLARED: it follows a type or a declaring keyword, is not
/// a member access or a construction, and is followed by something a declaration continues with.
/// Two words of prose (`the foo bar`) fail the last test, which keeps comment text from reading as
/// a declaration.
fn declares(tokens: &[String], i: usize) -> bool {
    let Some(prev) = i.checked_sub(1).and_then(|p| tokens.get(p)) else {
        return false;
    };
    if matches!(prev.as_str(), "class" | "interface" | "enum" | "record") {
        return true;
    }
    let typeish = prev == ">" || prev == "]"
        || ["void", "int", "long", "double", "float", "boolean", "char", "byte", "short"].contains(&prev.as_str())
        || (is_ident(prev) && !["return", "new", "throw", "else", "case", "assert", "yield"].contains(&prev.as_str()));
    let follows = tokens.get(i + 1).is_some_and(|n| ["(", ";", "=", ",", ")", "{", ":", "["].contains(&n.as_str()));
    typeish && follows
}

// ---- signatures -----------------------------------------------------------------------------

/// The streams agree except INSIDE one parenthesis group that is the parameter list of a
/// declaration — `Type name ( … ) {` — or the header of a record.
fn signature_shape(ot: &[String], nt: &[String]) -> Option<Shape> {
    let mut p = 0;
    while p < ot.len() && p < nt.len() && ot[p] == nt[p] {
        p += 1;
    }
    let mut s = 0;
    while s < ot.len() - p.min(ot.len()) && s < nt.len() - p.min(nt.len()) && ot[ot.len() - 1 - s] == nt[nt.len() - 1 - s] {
        s += 1;
    }
    if p == ot.len() && p == nt.len() {
        return None;
    }
    // Unmatched '(' before the first difference, in the shared prefix.
    let mut depth = 0i32;
    let mut open = None;
    for (idx, t) in ot.iter().take(p).enumerate().rev() {
        match t.as_str() {
            ")" => depth += 1,
            "(" if depth == 0 => {
                open = Some(idx);
                break;
            }
            "(" => depth -= 1,
            _ => {}
        }
    }
    let open = open?;
    // The group must close in the shared suffix, in both streams, before anything else differs.
    let (o_end, n_end) = (ot.len() - s, nt.len() - s);
    let (o_tail, n_tail) = (&ot[o_end..], &nt[n_end..]);
    let close = group_close(o_tail)?;
    if group_close(n_tail) != Some(close) {
        return None;
    }
    // The differing region itself must stay inside the group: no unbalanced parens in it.
    let balanced = |slice: &[String]| {
        let mut d = 0i32;
        for t in slice {
            match t.as_str() {
                "(" => d += 1,
                ")" => d -= 1,
                _ => {}
            }
            if d < 0 {
                return false;
            }
        }
        d == 0
    };
    if !balanced(&ot[p..o_end]) || !balanced(&nt[p..n_end]) {
        return None;
    }
    // Before the '(' : `name`, preceded by a type-ish token — or `record Name`.
    let name = ot.get(open.checked_sub(1)?)?;
    if !is_ident(name) {
        return None;
    }
    let before = open.checked_sub(2).and_then(|i| ot.get(i));
    let record = before.is_some_and(|b| b == "record");
    let typeish = before.is_some_and(|b| {
        b == ">" || b == "]" || ["void", "int", "long", "double", "float", "boolean", "char", "byte", "short"].contains(&b.as_str())
            || (is_ident(b) && !["return", "new", "throw", "else", "case", "assert", "yield"].contains(&b.as_str()))
    });
    if !record && !typeish {
        return None;
    }
    // After the ')' : a declaration continues with `{`, `throws` or `;` (a call continues with `;`
    // too, but a call is not preceded by a type — checked above).
    let after = o_tail.get(close + 1);
    let decl_follow = after.is_some_and(|t| t == "{" || t == "throws" || t == ";");
    if !record && !decl_follow {
        return None;
    }
    // A header that gained or lost whole parameters, or retyped them — not an empty-to-empty edit.
    if ot[p..o_end] == nt[p..n_end] {
        return None;
    }
    Some(if record { RECORD_COMPONENT } else { SIGNATURE })
}

/// Index of the ')' that closes a group already opened before `tail` (depth starts at 1).
fn group_close(tail: &[String]) -> Option<usize> {
    let mut depth = 1i32;
    for (i, t) in tail.iter().enumerate() {
        match t.as_str() {
            "(" => depth += 1,
            ")" => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
    }
    None
}

// ---- deleted member -------------------------------------------------------------------------

/// Nothing was added in code; what was removed is one or more complete `private` members.
///
/// The removed block can sit anywhere, and a shared `private` keyword at its edge makes a plain
/// common-prefix/suffix cut land one token off, so every start position is tried.
fn delete_member_shape(ot: &[String], nt: &[String]) -> Option<Shape> {
    if nt.len() >= ot.len() {
        return None;
    }
    let removed_len = ot.len() - nt.len();
    for start in 0..=nt.len() {
        if ot[..start] == nt[..start] && ot[start + removed_len..] == nt[start..]
            && private_members_only(&ot[start..start + removed_len])
        {
            return Some(DELETE_MEMBER);
        }
    }
    None
}

/// The tokens are one or more COMPLETE `private` members: each starts at `private` and ends at a
/// `;` at depth zero or at the brace that closes its body.
fn private_members_only(removed: &[String]) -> bool {
    let mut i = 0;
    while i < removed.len() {
        if removed[i] != "private" {
            return false;
        }
        let (mut brace, mut paren) = (0i32, 0i32);
        let mut ended = false;
        while i < removed.len() {
            match removed[i].as_str() {
                "{" => brace += 1,
                "}" => {
                    brace -= 1;
                    if brace == 0 && paren == 0 {
                        i += 1;
                        ended = true;
                        break;
                    }
                }
                "(" => paren += 1,
                ")" => paren -= 1,
                ";" if brace == 0 && paren == 0 => {
                    i += 1;
                    ended = true;
                    break;
                }
                _ => {}
            }
            i += 1;
        }
        if !ended {
            return false;
        }
    }
    !removed.is_empty()
}

// ---- extract method -------------------------------------------------------------------------

/// The method stays where it was and calls a NEW method, and a contiguous run of at least three
/// significant lines of the old body now sits under that new declaration.
///
/// Both halves are needed. "Some lines recur" alone refused a test rewritten in the same idiom
/// (the replay found six such authoring edits), because rewriting code re-uses its lines. An
/// extraction keeps the original declaration line above the new one, and carries a CONTIGUOUS
/// range, not a scatter.
fn extract_method_shape(old: &str, new: &str) -> Option<Shape> {
    let old_lines: Vec<&str> = old.lines().map(str::trim).collect();
    let new_lines: Vec<&str> = new.lines().map(str::trim).collect();
    // The original declaration: the first line of the old text that looks like one.
    let original_decl = old_lines.iter().copied().find(|l| looks_like_method_decl(l))?;
    let original_at = new_lines.iter().position(|l| *l == original_decl)?;
    let decl_at = new_lines
        .iter()
        .enumerate()
        .position(|(i, l)| i > original_at && looks_like_method_decl(l) && !old_lines.contains(l))?;
    let below = &new_lines[decl_at + 1..];
    let significant = |l: &str| {
        l.len() >= 12 && !l.starts_with("//") && !l.starts_with('*') && !l.starts_with("/*") && l != "}"
    };
    // Longest contiguous run of old lines found, in order, under the new declaration.
    let mut best = 0;
    let mut best_run: &[&str] = &[];
    for start in 0..old_lines.len() {
        for offset in 0..below.len() {
            let mut k = 0;
            let mut sig = 0;
            while start + k < old_lines.len() && offset + k < below.len() && old_lines[start + k] == below[offset + k] {
                if significant(old_lines[start + k]) {
                    sig += 1;
                }
                k += 1;
            }
            if sig > best {
                best = sig;
                best_run = &old_lines[start..start + k];
            }
        }
    }
    // MOVED, not copied: the run must be gone from where the old method had it. A sibling that
    // repeats the original's lines leaves the original whole, and that is duplication by hand.
    let above = &new_lines[..decl_at];
    let still_above = !best_run.is_empty() && above.windows(best_run.len()).any(|w| w == best_run);
    (best >= 3 && !still_above).then_some(EXTRACT_METHOD)
}

fn looks_like_method_decl(t: &str) -> bool {
    if !t.ends_with('{') || !t.contains('(') || t.starts_with("//") || t.starts_with('*') {
        return false;
    }
    let head = t.split('(').next().unwrap_or("");
    let words: Vec<&str> = head.split_whitespace().collect();
    if words.len() < 2 {
        return false;
    }
    let first = words.first().copied().unwrap_or("");
    if ["if", "for", "while", "switch", "catch", "return", "else", "new", "try", "synchronized", "do"].contains(&first) {
        return false;
    }
    words.last().is_some_and(|w| is_ident(w))
}

// ---- boilerplate a generator writes (Sprint 28h S14, D24) ----------------------------------------

/// One method-shaped member of an inserted run: its name, whether it declares a return type (a
/// constructor does not), the tokens between its parentheses, and the tokens of its body.
struct Member<'a> {
    name: &'a str,
    typed: bool,
    params: &'a [String],
    body: &'a [String],
}

/// The tokens `new` has and `old` lacks, when `new` is `old` with ONE run of text inserted and
/// nothing else changed. Anything that also removes or alters a token is not an insertion.
fn inserted_run<'a>(ot: &[String], nt: &'a [String]) -> Option<&'a [String]> {
    let prefix = ot.iter().zip(nt).take_while(|(a, b)| a == b).count();
    let suffix = ot[prefix..].iter().rev().zip(nt[prefix..].iter().rev()).take_while(|(a, b)| a == b).count();
    (prefix + suffix == ot.len() && nt.len() > ot.len()).then(|| &nt[prefix..nt.len() - suffix])
}

/// The run as a sequence of method-shaped members and nothing else; `None` when any token is
/// outside one (a field, an initialiser, a nested type), because then the run is more than boilerplate.
fn members(run: &[String]) -> Option<Vec<Member<'_>>> {
    const MODIFIERS: [&str; 6] = ["public", "protected", "private", "final", "static", "synchronized"];
    let mut out = Vec::new();
    let mut i = 0;
    while i < run.len() {
        let open = (i..run.len()).find(|&k| run[k] == "{")?;
        let head = &run[i..open];
        let paren = head.iter().position(|t| t == "(")?;
        if paren == 0 || head.last().map(String::as_str) != Some(")") || !is_ident(&head[paren - 1]) {
            return None;
        }
        let mut depth = 0;
        let mut close = None;
        for (k, t) in run.iter().enumerate().skip(open) {
            match t.as_str() {
                "{" => depth += 1,
                "}" => {
                    depth -= 1;
                    if depth == 0 {
                        close = Some(k);
                        break;
                    }
                }
                _ => {}
            }
        }
        let close = close?;
        // What stands before the name once annotations and modifiers are set aside: a return type, or nothing.
        let mut typed = false;
        let mut k = 0;
        while k < paren - 1 {
            if head[k] == "@" {
                k += 2;
            } else {
                typed |= !MODIFIERS.contains(&head[k].as_str());
                k += 1;
            }
        }
        out.push(Member { name: &head[paren - 1], typed, params: &head[paren + 1..head.len() - 1], body: &run[open + 1..close] });
        i = close + 1;
    }
    (!out.is_empty()).then_some(out)
}

/// A parameter list `Type a, Type b` as the names, splitting on commas outside angle brackets.
fn parameter_names(params: &[String]) -> Option<Vec<&str>> {
    let (mut names, mut start, mut angle) = (Vec::new(), 0, 0);
    for (k, t) in params.iter().enumerate().chain(std::iter::once((params.len(), &",".to_string()))) {
        match t.as_str() {
            "<" => angle += 1,
            ">" => angle -= 1,
            "," if angle == 0 => {
                let one = &params[start..k];
                let name = one.last()?;
                if one.len() < 2 || !is_ident(name) {
                    return None;
                }
                names.push(name.as_str());
                start = k + 1;
            }
            _ => {}
        }
    }
    Some(names)
}

/// A constructor whose whole body is `this.f = f;` for each of its own parameters, once each.
fn assigns_only_its_parameters(member: &Member<'_>) -> bool {
    let Some(names) = parameter_names(member.params) else { return false };
    let statements: Vec<&[String]> = member.body.split(|t| t == ";").collect();
    let Some((last, whole)) = statements.split_last() else { return false };
    if !last.is_empty() || whole.len() != names.len() {
        return false;
    }
    let mut seen = Vec::new();
    for s in whole {
        match s {
            [this, dot, field, eq, value] if this == "this" && dot == "." && eq == "=" && field == value && names.contains(&field.as_str()) => {
                seen.push(field.as_str());
            }
            _ => return false,
        }
    }
    seen.sort_unstable();
    seen.dedup();
    seen.len() == names.len()
}

/// Boilerplate a generator writes, typed by hand: an `equals`/`hashCode` pair, a `toString`, or a
/// constructor that only assigns its parameters to fields. Claimed only when the edit is nothing but
/// that insertion (precision over recall: an `equals` beside other new code is authoring, and so is
/// any change to an existing member).
fn generator_shape(ot: &[String], nt: &[String]) -> Option<Shape> {
    let found = members(inserted_run(ot, nt)?)?;
    let equals = |m: &Member<'_>| m.name == "equals" && m.typed && matches!(m.params, [t, x] if t == "Object" && is_ident(x));
    let hash = |m: &Member<'_>| m.name == "hashCode" && m.typed && m.params.is_empty();
    if found.iter().all(|m| equals(m) || hash(m)) {
        return Some(EQUALITY_PAIR);
    }
    if let [only] = found.as_slice() {
        if only.name == "toString" && only.typed && only.params.is_empty() {
            return Some(STRING_FORM);
        }
        if !only.typed && !only.params.is_empty() && assigns_only_its_parameters(only) {
            return Some(FIELD_CONSTRUCTOR);
        }
    }
    None
}

const TEST_SKELETON: Shape = Shape {
    name: "a test skeleton started by hand",
    tool: "generate",
    call: "generate(kind=test_skeleton, typeName=pkg.Type, framework=junit5)",
};

/// The index of the token that closes the bracket opened at `open` (`(`/`)` or `{`/`}`), or `None`.
fn closing(t: &[String], open: usize) -> Option<usize> {
    let (o, c) = if t[open] == "(" { ("(", ")") } else { ("{", "}") };
    let mut depth = 0;
    for (k, tok) in t.iter().enumerate().skip(open) {
        if tok == o {
            depth += 1;
        } else if tok == c {
            depth -= 1;
            if depth == 0 {
                return Some(k);
            }
        }
    }
    None
}

/// What a WHOLE NEW `.java` file is, when it is a test skeleton typed by hand (Sprint 28h S14, D24).
///
/// `classify` leaves a `Write` alone on purpose: a whole file is never a refactoring of itself. A
/// skeleton is different because it is boilerplate, not authoring, and `generate(kind=test_skeleton)`
/// writes exactly it. So this claims a new file only when EVERY member of its one top-level class is a
/// `@Test` method, or a `@BeforeEach`/`@AfterEach`/`@BeforeAll`/`@AfterAll` fixture, with a body that is
/// empty or a single `fail("…")` (comments do not count; the generator's `// TODO` lines are comments).
/// One assertion, one helper method, one nested type or one field initialiser makes it a test somebody
/// wrote, and it passes.
pub fn classify_new_file(content: &str) -> Option<Shape> {
    const FIXTURES: [&str; 6] = ["BeforeEach", "AfterEach", "BeforeAll", "AfterAll", "Before", "After"];
    let t = tokens(content);
    let (mut depth, mut tests, mut i) = (0usize, 0usize, 0usize);
    while i < t.len() {
        match t[i].as_str() {
            "{" => {
                depth += 1;
                if depth > 1 {
                    return None; // a nested type, an initialiser: more than a skeleton
                }
            }
            "}" => depth = depth.saturating_sub(1),
            "(" if depth == 1 && i > 0 && is_ident(&t[i - 1]) && !(i > 1 && t[i - 2] == "@") => {
                let params_end = closing(&t, i)?;
                let mut open = params_end + 1;
                while open < t.len() && t[open] != "{" && t[open] != ";" {
                    open += 1; // `throws A, B`
                }
                if t.get(open).map(String::as_str) != Some("{") {
                    return None;
                }
                let end = closing(&t, open)?;
                // The annotations standing before this member's name.
                let mut names = Vec::new();
                let mut j = i - 1;
                while j > 0 && !matches!(t[j - 1].as_str(), ";" | "{" | "}") {
                    j -= 1;
                    if t[j] == "@" {
                        // `@Test`, or `@org.junit.jupiter.api.Test`: the last segment names it.
                        let mut n = j + 1;
                        while t.get(n + 1).map(String::as_str) == Some(".") && n + 2 < i {
                            n += 2;
                        }
                        names.push(t[n].as_str());
                    }
                }
                let is_test = names.contains(&"Test");
                if !is_test && !names.iter().any(|n| FIXTURES.contains(n)) {
                    return None; // a helper, a constructor: somebody's own code
                }
                let body = &t[open + 1..end];
                let trivial = body.is_empty()
                    || matches!(body, [f, p, s, q, semi] if f == "fail" && p == "(" && s.starts_with('"') && q == ")" && semi == ";");
                if !trivial {
                    return None;
                }
                tests += usize::from(is_test);
                i = end;
            }
            _ => {}
        }
        i += 1;
    }
    (tests > 0).then_some(TEST_SKELETON)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strip_comments_keeps_a_double_slash_and_a_block_opener_inside_a_string() {
        // The comment scanner must not start a comment inside a string literal (28h-bugfixes z200).
        let src = "String u = \"http://x\"; // gone\nString v = \"/* kept */\";";
        let stripped = strip_comments(src);
        assert!(stripped.contains("\"http://x\""), "{stripped}");
        assert!(stripped.contains("\"/* kept */\""), "{stripped}");
        assert!(!stripped.contains("gone"), "{stripped}");
        assert!(stripped.contains('\n'), "line breaks are kept: {stripped:?}");
    }

    #[test]
    fn lies_in_comment_ignores_a_block_closer_inside_a_string() {
        // `*/` inside a string does not close a comment, so the word after it is code (28h-bugfixes z200).
        let file = "class A { String s = \"*/\"; int which = 1; /* prose which */ }";
        assert!(!lies_in_comment(file, "which = 1"));
        assert!(lies_in_comment(file, "prose which"));
    }

    fn tool(old: &str, new: &str) -> Option<&'static str> {
        classify(old, new).map(|s| s.tool)
    }

    #[test]
    fn imports_added_removed_or_qualified_by_hand_name_organize_imports() {
        assert_eq!(tool("import a.B;\nimport a.C;\n", "import a.B;\n"), Some("organize_imports"));
        assert_eq!(tool("import a.B;\n", "import a.B;\nimport a.D;\n"), Some("organize_imports"));
        assert_eq!(
            tool("void f(Contract c) {}", "void f(com.jats2.model.Contract c) {}"),
            Some("organize_imports"),
            "a simple name rewritten to its qualified form is the import the author skipped"
        );
        // The control: a qualified name that REPLACES a different name is not that.
        assert_eq!(tool("x = Contract.of(1);", "x = com.x.Other.of(1);"), None);
    }

    #[test]
    fn a_visibility_change_names_the_signature_tool_and_a_body_change_is_authoring() {
        assert_eq!(
            tool("    private long exitDecisionTs() {", "    public long exitDecisionTs() {"),
            Some("change_method_signature")
        );
        // Visibility AND a body change together is authoring.
        assert_eq!(
            tool("private int f() { return 1; }", "public int f() { return 2; }"),
            None
        );
    }

    #[test]
    fn a_visibility_change_on_a_type_names_no_tool() {
        // change_method_signature changes a method's or a constructor's visibility only (28h-bugfixes 2b_r T2).
        assert_eq!(tool("protected record ToTheRecord", "public record ToTheRecord"), None);
        assert_eq!(tool("protected record ToTheRecord(int a) {}", "public record ToTheRecord(int a) {}"), None);
        assert_eq!(tool("    private class Inner {", "    public class Inner {"), None);
        assert_eq!(tool("    private interface Port {", "    public interface Port {"), None);
        assert_eq!(tool("    private enum Mode {", "    public enum Mode {"), None);
        assert_eq!(tool("    protected static final class Box {", "    public static final class Box {"), None);
    }

    #[test]
    fn a_visibility_change_on_a_field_names_no_tool() {
        assert_eq!(tool("    private int count;", "    public int count;"), None);
    }

    #[test]
    fn a_visibility_change_on_a_method_or_a_constructor_still_names_change_method_signature() {
        assert_eq!(
            tool("    private long exitDecisionTs() {", "    public long exitDecisionTs() {"),
            Some("change_method_signature")
        );
        assert_eq!(tool("    private Slot() {", "    public Slot() {"), Some("change_method_signature"));
    }

    #[test]
    fn a_pure_identifier_substitution_is_a_rename_and_two_different_ones_are_not() {
        assert_eq!(
            tool("void routeFillToAlgo_delegates() {", "void slotRouteFill_delegates() {"),
            Some("rename_symbol")
        );
        // Every occurrence renamed consistently is still one rename.
        assert_eq!(tool("int a = 1; return a;", "int count = 1; return count;"), Some("rename_symbol"));
        // Two different substitutions are not.
        assert_eq!(tool("int a = b;", "int c = d;"), None);
        // The held-out false positives: a swap at a USE is not a rename of a declaration.
        assert_eq!(tool("strategy = Wait.SPIN;", "strategy = Wait.BLOCK;"), None);
        assert_eq!(tool("System.err.println(x);", "System.out.println(x);"), None);
        assert_eq!(tool("m = new HashMap<>();", "m = new ConcurrentHashMap<>();"), None);
        assert_eq!(tool("log(currentSlotId);", "log(placingSlotId);"), None);
        // Prose: two words in a comment-like fragment are not a declaration.
        assert_eq!(tool("the foo bar baz", "the foo qux baz"), None);
        // A change inside a string literal is a change of that literal, never a rename.
        assert_eq!(tool("log(\"x\");", "log(\"y\");"), None);
    }

    #[test]
    fn a_parameter_list_change_on_a_declaration_is_a_signature_change_and_on_a_call_is_not() {
        assert_eq!(
            tool("private void installCallbacks() {", "private void installCallbacks(long flattenAtEpochMs) {"),
            Some("change_method_signature")
        );
        // A call that gained an argument is indistinguishable from authoring.
        assert_eq!(tool("        installCallbacks();\n", "        installCallbacks(flattenAtEpochMs);\n"), None);
        assert_eq!(
            tool(
                "public record OrderCapture(String symbol, long qty) {}",
                "public record OrderCapture(String symbol, long qty,\n Thread placedOn) {}"
            ),
            Some("data")
        );
    }

    #[test]
    fn deleting_a_private_member_names_remove_dead_code_and_deleting_a_public_one_does_not() {
        assert_eq!(
            tool("    private long a = 1;\n    private SlotCallback callback;\n\n", "    private long a = 1;\n\n"),
            Some("apply_cleanup")
        );
        assert_eq!(
            tool("    private long a = 1;\n    public SlotCallback callback;\n\n", "    private long a = 1;\n\n"),
            None
        );
    }

    #[test]
    fn new_code_and_a_new_file_pass_untouched() {
        assert_eq!(tool("", "package x;\npublic class A {}\n"), None);
        assert_eq!(tool("    void a() {}\n", "    void a() {}\n\n    void b() { work(); }\n"), None);
    }

    /// THE REPLAY (D1's measure): the Sprint 8 census, edit by edit, through the classifier.
    ///
    /// Gated on `JAWATA_CENSUS_EDITS` (the 312 edit calls as JSON, extracted from the session
    /// transcript) and `JAWATA_CENSUS_LABELS` (the census appendix, one row per `#`). The edit text
    /// is another project's source, so it is read from a path and never committed; a run without
    /// the variables says NOT RUN rather than passing. The hard assertion is the one that protects
    /// real work: NO authoring or comment edit may be refused. The refusal count of the 47 is
    /// reported, not asserted — it is the measure, and the plan records the number.
    #[test]
    fn the_sprint_8_census_replayed() {
        let (Ok(edits), Ok(labels)) = (std::env::var("JAWATA_CENSUS_EDITS"), std::env::var("JAWATA_CENSUS_LABELS")) else {
            eprintln!("census replay: NOT RUN — JAWATA_CENSUS_EDITS / JAWATA_CENSUS_LABELS unset");
            return;
        };
        let edits: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(edits).expect("edits")).expect("json");
        let labels: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(labels).expect("labels")).expect("json");
        let (mut refused, mut passed): (Vec<(u64, String, String)>, Vec<(u64, String, String)>) = (vec![], vec![]);
        let mut by_status: std::collections::BTreeMap<String, (u32, u32)> = Default::default();
        let mut false_refusals = vec![];
        let mut missed = vec![];
        for e in edits.as_array().expect("array") {
            let n = e["n"].as_u64().expect("n");
            let Some(l) = labels.get(n.to_string()) else { continue };
            let status = l["status"].as_str().unwrap_or("?").to_string();
            if status == "NEVER-LANDED" || status == "EXCLUDED" {
                continue;
            }
            let (old, new) = (e["old"].as_str().unwrap_or(""), e["new"].as_str().unwrap_or(""));
            let verdict = classify(old, new);
            let entry = by_status.entry(status.clone()).or_default();
            match verdict {
                Some(shape) => {
                    entry.0 += 1;
                    refused.push((n, status.clone(), shape.tool.to_string()));
                    if status == "AUTHORING" || status == "COMMENT" {
                        false_refusals.push(format!("#{n} {} -> {}", l["shape"], shape.tool));
                    }
                }
                None => {
                    entry.1 += 1;
                    passed.push((n, status.clone(), String::new()));
                    if status == "EXISTS" {
                        missed.push(format!("#{n} {} / {}", l["shape"].as_str().unwrap_or(""), l["jt"].as_str().unwrap_or("")));
                    }
                }
            }
        }
        // D1's measure, through the gate and not only the classifier: each refused tool-bearing
        // edit is refused BY NAME, and with the check switched off none is.
        let mut named = 0;
        let mut let_through_when_off = 0;
        for (n, status, tool) in &refused {
            if status != "EXISTS" {
                continue;
            }
            let e = &edits.as_array().expect("array")[(*n - 1) as usize];
            let shape = classify(e["old"].as_str().unwrap_or(""), e["new"].as_str().unwrap_or("")).expect("refused above");
            match crate::editgate::judge_shaped(&shape, "X.java", None, None, true) {
                crate::editgate::EditVerdict::Denied(r) if r.contains(tool.as_str()) => named += 1,
                other => panic!("#{n} was classified {tool} but the gate said {other:?}"),
            }
            if matches!(crate::editgate::judge_shaped(&shape, "X.java", None, None, false), crate::editgate::EditVerdict::Allowed(_)) {
                let_through_when_off += 1;
            }
        }
        let report = format!(
            "refused BY NAME among the tool-bearing edits: {named}; let through with the check off: {let_through_when_off}\ncensus replay: per status (refused, passed) = {by_status:?}\nFALSE REFUSALS (authoring/comment refused): {}\n{}\nMISSED (tool-bearing, passed): {}\n{}\n",
            false_refusals.len(),
            false_refusals.join("\n"),
            missed.len(),
            missed.join("\n"),
        );
        if let Ok(path) = std::env::var("JAWATA_CENSUS_REPORT") {
            let _ = std::fs::write(path, &report);
        }
        eprintln!("{report}");
        assert!(false_refusals.is_empty(), "authoring or comment edits were refused:\n{report}");
        // The recall floor measured on 2026-10-11: a rule that quietly stops matching lowers it.
        assert!(named >= 24, "fewer tool-bearing edits are refused by name than the 24 measured:\n{report}");
        assert_eq!(named, let_through_when_off, "the control: switched off, every one of them passes");
    }

    /// THE HELD-OUT LOOK: edits the rules were never tuned on, listed for a human to judge. There
    /// are no labels, so this asserts nothing — it is how derive-on-A/validate-on-B is done by
    /// reading. Gated on `JAWATA_HELDOUT_EDITS`; writes `JAWATA_HELDOUT_REPORT`.
    #[test]
    fn edits_outside_the_census_listed_for_review() {
        let Ok(path) = std::env::var("JAWATA_HELDOUT_EDITS") else {
            eprintln!("held-out look: NOT RUN — JAWATA_HELDOUT_EDITS unset");
            return;
        };
        let edits: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(path).expect("edits")).expect("json");
        let mut out = String::new();
        let (mut total, mut refused) = (0, 0);
        let mut by_tool: std::collections::BTreeMap<&str, u32> = Default::default();
        for e in edits.as_array().expect("array") {
            total += 1;
            let (old, new) = (e["old"].as_str().unwrap_or(""), e["new"].as_str().unwrap_or(""));
            if let Some(shape) = classify(old, new) {
                refused += 1;
                *by_tool.entry(shape.tool).or_default() += 1;
                let cut = |s: &str| s.chars().take(160).collect::<String>().replace('\n', "⏎");
                out.push_str(&format!("#{} {} [{}]\n  OLD {}\n  NEW {}\n", e["n"], shape.name, e["file"].as_str().unwrap_or("").rsplit('/').next().unwrap_or(""), cut(old), cut(new)));
            }
        }
        let head = format!("held-out: {refused} of {total} refused; by tool {by_tool:?}\n");
        if let Ok(p) = std::env::var("JAWATA_HELDOUT_REPORT") {
            let _ = std::fs::write(p, format!("{head}{out}"));
        }
        eprintln!("{head}");
    }

    const POINT: &str = "class P {\n    private final long id;\n    private final String name;\n}\n";

    fn inside_point(members: &str) -> String {
        POINT.replace("name;\n}", &format!("name;\n\n{members}}}"))
    }

    /// D24 (28h S14): THE GUARD'S OWN TEST. An equality pair typed by hand is steered to `generate`
    /// before it lands; the controls differ from it in one thing each, so a classifier that refused
    /// every insertion, or every `equals`, would fail one of them.
    ///
    /// THE TOKEN SAVING OF ONE GENERATED PAIR AGAINST ONE TYPED (the spec's second D24 measure),
    /// measured 2026-11-01 on `LegacyOrderService` (three fields: `status`, `totalCents`, `customer`):
    /// the `equals`/`hashCode` pair `generate(kind=equals_hashcode)` wrote is 538 characters of code,
    /// typed; the call that asks for it is 114 characters of arguments. At four characters to a token
    /// that is about 134 tokens typed against about 28 asked for, a ratio of 4.7 (an estimate by
    /// characters, since no tokenizer was at hand). The typed text is output the brain generates; the
    /// call's answer, which carries the same code back as a diff, is input it only reads.
    #[test]
    fn a_hand_typed_equality_pair_is_steered_to_generate_and_other_authoring_is_not() {
        let pair = "    @Override\n    public boolean equals(Object o) {\n        if (this == o) return true;\n        if (!(o instanceof P)) return false;\n        P p = (P) o;\n        return id == p.id && java.util.Objects.equals(name, p.name);\n    }\n\n    @Override\n    public int hashCode() {\n        return java.util.Objects.hash(id, name);\n    }\n";
        assert_eq!(tool(POINT, &inside_point(pair)), Some("generate"), "the pair, typed whole");
        let only_equals = "    @Override\n    public boolean equals(Object o) {\n        return o instanceof P p && id == p.id;\n    }\n";
        assert_eq!(tool(POINT, &inside_point(only_equals)), Some("generate"), "an equals alone STARTS the pair");
        // Controls. An unrelated method beside the pair is authoring.
        let beside = format!("{pair}\n    void log() {{\n        System.out.println(id);\n    }}\n");
        assert_eq!(tool(POINT, &inside_point(&beside)), None, "the whole diff must be boilerplate");
        // A method that merely begins with the name, and an equals of another shape, are authoring.
        assert_eq!(tool(POINT, &inside_point("    boolean equalsIgnoringCase(String s) {\n        return name.equalsIgnoreCase(s);\n    }\n")), None);
        assert_eq!(tool(POINT, &inside_point("    boolean equals(Object o, int mode) {\n        return mode == 0;\n    }\n")), None);
        // Changing an equals that already exists is not an insertion.
        let had = inside_point(only_equals);
        assert_eq!(tool(&had, &had.replace("id == p.id", "id == p.id && name.equals(p.name)")), None);
    }

    #[test]
    fn a_hand_typed_string_form_or_field_constructor_is_steered_to_generate_and_logic_is_not() {
        let string_form = "    @Override\n    public String toString() {\n        return \"P{id=\" + id + \", name=\" + name + \"}\";\n    }\n";
        assert_eq!(tool(POINT, &inside_point(string_form)), Some("generate"));
        let constructor = "    public P(long id, String name) {\n        this.id = id;\n        this.name = name;\n    }\n";
        assert_eq!(tool(POINT, &inside_point(constructor)), Some("generate"));
        // Controls: a constructor that does anything but assign, or assigns something else, is authoring.
        let validating = "    public P(long id, String name) {\n        if (id < 0) throw new IllegalArgumentException();\n        this.id = id;\n        this.name = name;\n    }\n";
        assert_eq!(tool(POINT, &inside_point(validating)), None);
        let computed = "    public P(long id, String name) {\n        this.id = id;\n        this.name = name.trim();\n    }\n";
        assert_eq!(tool(POINT, &inside_point(computed)), None);
        let partial = "    public P(long id, String name) {\n        this.id = id;\n    }\n";
        assert_eq!(tool(POINT, &inside_point(partial)), None, "a parameter left unassigned is not the generated shape");
        // A toString that takes a parameter is a different method.
        assert_eq!(tool(POINT, &inside_point("    String toString(int indent) {\n        return \" \".repeat(indent) + name;\n    }\n")), None);
    }

    /// A skeleton as `generate(kind=test_skeleton)` writes it: a fixture and one stub per method, whose
    /// bodies are comments and a `fail`.
    const GENERATED_SKELETON: &str = "package com.example;\n\nimport static org.junit.jupiter.api.Assertions.fail;\n\nimport org.junit.jupiter.api.BeforeEach;\nimport org.junit.jupiter.api.Test;\n\nclass OrderServiceTest {\n\n    private OrderService subject;\n\n    @BeforeEach\n    void setUp() {\n        // TODO: instantiate subject\n    }\n\n    @Test\n    void place() {\n        // TODO: implement\n        fail(\"not yet implemented\");\n    }\n\n    @Test\n    void cancel() {\n        // TODO: implement\n        fail(\"not yet implemented\");\n    }\n}\n";

    /// D24 (28h S14): a test skeleton written as a new file by hand is steered to `generate`, and a test
    /// somebody wrote is not. Each control differs from the skeleton in one thing.
    #[test]
    fn a_hand_typed_test_skeleton_is_steered_to_generate_and_a_written_test_is_not() {
        assert_eq!(classify_new_file(GENERATED_SKELETON).map(|s| s.tool), Some("generate"));
        assert_eq!(
            classify_new_file("class ATest {\n    @org.junit.jupiter.api.Test\n    void a() {}\n}\n").map(|s| s.tool),
            Some("generate"),
            "an empty stub is a skeleton"
        );
        // One assertion in one stub makes it a test somebody wrote.
        let asserting = GENERATED_SKELETON.replacen("fail(\"not yet implemented\");", "assertEquals(1, subject.place());", 1);
        assert_eq!(classify_new_file(&asserting), None);
        // A helper method beside the stubs is somebody's own code.
        let helper = GENERATED_SKELETON.replace("    @Test\n    void cancel()", "    int helper() {\n        return 1;\n    }\n\n    @Test\n    void cancel()");
        assert_eq!(classify_new_file(&helper), None);
        // A nested type is more than a skeleton.
        let nested = GENERATED_SKELETON.replace("    @Test\n    void cancel()", "    static class Fake {\n    }\n\n    @Test\n    void cancel()");
        assert_eq!(classify_new_file(&nested), None);
        // No test at all: a fixture alone, or an ordinary class, is not a skeleton.
        assert_eq!(classify_new_file("class A {\n    @BeforeEach\n    void setUp() {}\n}\n"), None);
        assert_eq!(classify_new_file("class A {\n    void a() {}\n}\n"), None);
        assert_eq!(classify_new_file(""), None);
    }

    #[test]
    fn a_sibling_method_that_repeats_the_originals_lines_is_authoring_not_an_extraction() {
        let old = "    void a(Event e) {\n        Event ev = new Event();\n        ev.type = e.type;\n        ev.when = e.when;\n        dispatch(ev);\n    }\n";
        let new = format!("{old}\n    void b(Event e) {{\n        Event ev = new Event();\n        ev.type = e.type;\n        ev.when = e.when;\n        dispatch(ev);\n    }}\n");
        assert_eq!(None, classify(old, &new), "the original stays whole, so nothing was moved");
    }

    #[test]
    fn extracting_a_range_into_a_new_method_is_recognised_by_the_lines_that_moved() {
        let old = "    int f(List<X> xs) {\n        int total = 0;\n        for (X x : xs) {\n            total += x.weightOfTheThing();\n            total += x.otherWeightOfTheThing();\n        }\n        return total;\n    }\n";
        let new = "    int f(List<X> xs) {\n        return sum(xs);\n    }\n\n    private int sum(List<X> xs) {\n        int total = 0;\n        for (X x : xs) {\n            total += x.weightOfTheThing();\n            total += x.otherWeightOfTheThing();\n        }\n        return total;\n    }\n";
        assert_eq!(tool(old, new), Some("extract"));
        // The control: the same lines appearing in BOTH places is duplication by hand, not a move.
        assert_eq!(tool("    int f() {\n        return 1;\n    }\n", "    int f() {\n        return 1;\n    }\n    int g() {\n        return 1;\n    }\n"), None);
    }
}

#[cfg(test)]
mod surface_tests {
    use super::*;

    /// Each shape names the engine tool that performs it, in a sentence the agent is told to run. A tool the
    /// engine retired, or one that changes nothing, would send the agent to a call that cannot do the edit.
    #[test]
    fn every_shape_names_an_engine_tool_that_changes_code() {
        for shape in [
            IMPORT, VISIBILITY, RENAME, SIGNATURE, RECORD_COMPONENT, DELETE_MEMBER, EXTRACT_METHOD, EQUALITY_PAIR, STRING_FORM,
            FIELD_CONSTRUCTOR, TEST_SKELETON,
        ] {
            assert!(
                crate::surface::changes_code(shape.tool),
                "the shape '{}' names '{}', which is not an engine tool that changes code",
                shape.name,
                shape.tool
            );
            let head = shape.call.split('(').next().unwrap_or("");
            assert_eq!(shape.tool, head, "the call '{}' must call the tool the shape names", shape.call);
        }
    }
}
