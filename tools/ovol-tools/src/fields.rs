//! `ovol-tools fields <repo> [--doc FILE [--check]]`: the record tables of the `ovol` crate, as Markdown, made from
//! its Rust sources.
//!
//! Two tables, each between its markers:
//!
//! * `kinds`: the kind registry (`models/container/kind.rs` and `models/records/mod.rs`);
//! * `fields`: every type that derives `Codec` in `models/records/`, with its fields (name, Rust type, codec
//!   attributes, the doc comment).
//!
//! With no option the tables go to standard output. `--doc FILE` puts them between the markers a document
//! already has; with `--check` nothing is written and a document that differs is an error.
//!
//! The sources are read as text with simple rules that fit how the records are written: one field a line, `///`
//! doc comments, `#[codec(...)]` attributes. A record written another way is an error.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

const RECORDS: &str = "content/ovol/src/models/records";
const KIND_RS: &str = "content/ovol/src/models/container/kind.rs";

/// The modules in the tables' order: the records a kind decodes as first, then the shared parts.
const MODULES: [&str; 21] = [
    "car",
    "draw",
    "spec",
    "tuning",
    "model",
    "mesh",
    "material",
    "texture",
    "course",
    "race_lines",
    "origin",
    "catalog",
    "codes",
    "event",
    "meta",
    "value",
    "ui2d",
    "engine_sound",
    "used_lots",
    "gt2_classic",
    "gt2_rows",
];

type Res<T> = Result<T, String>;

/// A field: name (a tuple's position), type, codec notes, doc.
type Field = (String, String, Vec<String>, String);

/// A type alias: name, what it is, doc.
type Alias = (String, String, String);

enum Shape {
    Unit,
    Struct,
    Tuple,
}

struct Variant {
    name: String,
    discriminant: Option<String>,
    shape: Shape,
    fields: Vec<Field>,
    doc: String,
}

enum Body {
    Struct(Vec<Field>),
    Enum(Vec<Variant>),
}

struct Item {
    name: String,
    doc: String,
    check: Option<String>,
    body: Body,
}

fn word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The run of word characters `s` starts with.
fn word_at(s: &str) -> &str {
    &s[..s.find(|c| !word(c)).unwrap_or(s.len())]
}

/// Text safe inside a Markdown table cell.
fn cell(s: &str) -> String {
    s.replace('|', "\\|").replace('\n', " ").trim().to_string()
}

/// Inline code safe inside a table cell.
fn code(s: &str) -> String {
    format!("`{}`", s.replace('|', "\\|"))
}

/// `///` lines as one paragraph.
fn doc_text<'a>(lines: impl IntoIterator<Item = &'a str>) -> String {
    let parts: Vec<&str> = lines.into_iter().map(|l| l.trim().get(3..).unwrap_or("").trim()).collect();
    parts.join(" ").trim().to_string()
}

/// The last `::` part of a path.
fn last_part(path: &str) -> &str {
    path.rsplit("::").next().unwrap_or(path)
}

/// Notes from `#[codec(...)]` field attributes.
fn codec_attrs(attrs: &[&str]) -> Res<Vec<String>> {
    let mut out = Vec::new();
    for a in attrs {
        let Some(body) = a.strip_prefix("#[codec(").and_then(|r| r.strip_suffix(")]")) else {
            continue;
        };
        let body = body.trim();
        if body == "added" {
            out.push("added".to_string());
        } else if body.starts_with("with") {
            let path = body.split_once('=').ok_or_else(|| format!("codec attribute {a}"))?.1.trim();
            out.push(match last_part(path) {
                "block" => "raw block".to_string(),
                "block_opt" => "raw block, optional".to_string(),
                "palettes_block" => "raw block (palettes)".to_string(),
                other => format!("with {other}"),
            });
        } else {
            return Err(format!("unknown codec attribute {a}"));
        }
    }
    Ok(out)
}

/// The index just past the bracket matching the one at `at`.
fn matching(text: &str, at: usize, open: u8, close: u8) -> Res<usize> {
    let mut depth = 0usize;
    for (j, &b) in text.as_bytes().iter().enumerate().skip(at) {
        if b == open {
            depth += 1;
        } else if b == close {
            depth = depth.saturating_sub(1);
            if depth == 0 {
                return Ok(j + 1);
            }
        }
    }
    Err(format!("unbalanced {}", open as char))
}

/// A field line without its `pub` or `pub(...)`.
fn without_pub(l: &str) -> &str {
    let Some(rest) = l.strip_prefix("pub") else { return l };
    let rest = match rest.strip_prefix('(').and_then(|r| r.split_once(')')) {
        Some((inside, after)) if !inside.contains(')') => after,
        _ => rest,
    };
    if rest.starts_with(char::is_whitespace) { rest.trim_start() } else { l }
}

/// Named fields of a struct or a struct variant.
fn parse_fields(body: &str) -> Res<Vec<Field>> {
    let (mut fields, mut docs, mut attrs) = (Vec::new(), Vec::new(), Vec::new());
    for raw in body.lines() {
        let l = raw.trim();
        if l.is_empty() {
            continue;
        }
        if l.starts_with("///") {
            docs.push(l);
        } else if l.starts_with("//") {
            continue;
        } else if l.starts_with("#[") {
            attrs.push(l);
        } else {
            let bad = || format!("field line: {l}");
            let rest = without_pub(l);
            let name = word_at(rest);
            let ty = rest[name.len()..].trim_start().strip_prefix(':').ok_or_else(bad)?.trim_start();
            let ty = if ty.len() > 1 { ty.strip_suffix(',').unwrap_or(ty) } else { ty };
            if name.is_empty() || ty.is_empty() {
                return Err(bad());
            }
            fields.push((name.to_string(), ty.to_string(), codec_attrs(&attrs)?, doc_text(docs.drain(..))));
            attrs.clear();
        }
    }
    Ok(fields)
}

/// `s` split at commas outside brackets.
fn split_top(s: &str) -> Vec<String> {
    let (mut parts, mut depth, mut cur) = (Vec::new(), 0i32, String::new());
    for ch in s.chars() {
        if "<([{".contains(ch) {
            depth += 1;
        } else if ">)]}".contains(ch) {
            depth -= 1;
        }
        if ch == ',' && depth == 0 {
            parts.push(std::mem::take(&mut cur));
        } else {
            cur.push(ch);
        }
    }
    if !cur.trim().is_empty() {
        parts.push(cur);
    }
    parts
}

/// A tuple part's attributes (`#[...]`) and the type left without them.
fn tuple_part(part: &str) -> (Vec<&str>, String) {
    let (mut attrs, mut ty, mut rest) = (Vec::new(), String::new(), part);
    while let Some(i) = rest.find("#[") {
        let Some(n) = rest[i..].find(']') else { break };
        ty.push_str(&rest[..i]);
        attrs.push(&rest[i..i + n + 1]);
        rest = &rest[i + n + 1..];
    }
    ty.push_str(rest);
    (attrs, ty.trim().to_string())
}

/// The variants of an enum.
fn parse_variants(text: &str) -> Res<Vec<Variant>> {
    let (mut out, mut docs, mut i) = (Vec::new(), Vec::new(), 0);
    let line_end = |from: usize| text[from..].find('\n').map_or(text.len(), |n| from + n);
    while i < text.len() {
        let nl = line_end(i);
        let l = text[i..nl].trim();
        if l.starts_with("///") {
            docs.push(l);
        }
        if l.is_empty() || l.starts_with("//") || l.starts_with("#[") {
            i = nl + 1;
            continue;
        }
        let start = i + (text[i..nl].len() - text[i..nl].trim_start().len());
        let name = word_at(&text[start..]);
        if name.is_empty() {
            return Err(format!("variant line: {l}"));
        }
        let mut j = start + name.len();
        j += text[j..].len() - text[j..].trim_start_matches(' ').len();
        let (mut discriminant, mut shape, mut fields) = (None, Shape::Unit, Vec::new());
        match text.as_bytes().get(j) {
            Some(b'{') => {
                let end = matching(text, j, b'{', b'}')?;
                fields = parse_fields(&text[j + 1..end - 1])?;
                (shape, j) = (Shape::Struct, end);
            }
            Some(b'(') => {
                let end = matching(text, j, b'(', b')')?;
                for (k, part) in split_top(&text[j + 1..end - 1]).iter().enumerate() {
                    let (attrs, ty) = tuple_part(part);
                    fields.push((k.to_string(), ty, codec_attrs(&attrs)?, String::new()));
                }
                (shape, j) = (Shape::Tuple, end);
            }
            Some(b'=') => {
                let value = text[j + 1..].trim_start_matches(|c: char| c.is_whitespace() && c != '\n');
                let value = &value[..value.find([',', '\n']).unwrap_or(value.len())];
                if value.is_empty() {
                    return Err(format!("variant line: {l}"));
                }
                discriminant = Some(value.trim().to_string());
            }
            _ => {}
        }
        i = line_end(j) + 1;
        out.push(Variant { name: name.to_string(), discriminant, shape, fields, doc: doc_text(docs.drain(..)) });
    }
    Ok(out)
}

/// The doc comment over a derive at `at`: the `///` lines before it, attributes between them skipped.
fn doc_before(text: &str, at: usize) -> String {
    let mut docs = Vec::new();
    for l in text[..at].lines().rev() {
        let s = l.trim();
        if s.starts_with("///") {
            docs.insert(0, s);
        } else if s.is_empty() || !s.starts_with("#[") {
            break;
        }
    }
    doc_text(docs)
}

/// The first `pub struct NAME` or `pub enum NAME` of `after`: where it starts, whether it is an enum, its name
/// and where the name ends.
fn head(after: &str) -> Option<(usize, bool, &str, usize)> {
    let mut from = 0;
    while let Some(n) = after[from..].find("pub ") {
        let at = from + n;
        let rest = &after[at + 4..];
        let kind = [("struct ", false), ("enum ", true)].into_iter().find(|(k, _)| rest.starts_with(k));
        if let Some((k, is_enum)) = kind {
            let name = word_at(&rest[k.len()..]);
            if !name.is_empty() {
                return Some((at, is_enum, name, at + 4 + k.len() + name.len()));
            }
        }
        from = at + 4;
    }
    None
}

/// The check a `#[codec(check = path)]` among `attrs` names.
fn check_of(attrs: &str) -> Option<String> {
    let mut from = 0;
    while let Some(n) = attrs[from..].find("#[codec(check") {
        let at = from + n + "#[codec(check".len();
        let rest = attrs[at..].trim_start();
        if let Some(rest) = rest.strip_prefix('=')
            && let Some(end) = rest.find(')')
            && rest[end..].starts_with(")]")
        {
            return Some(last_part(rest[..end].trim_start()).to_string());
        }
        from = at;
    }
    None
}

/// The type aliases of a module: name, what it is, doc.
fn aliases(text: &str) -> Vec<Alias> {
    let lines: Vec<&str> = text.lines().collect();
    let mut out = Vec::new();
    for (k, l) in lines.iter().enumerate() {
        let Some(rest) = l.strip_prefix("pub type ") else { continue };
        let mut name = word_at(rest).len();
        if let Some(g) = rest[name..].strip_prefix('<') {
            let inner = word_at(g);
            if !inner.is_empty() && g[inner.len()..].starts_with('>') {
                name += inner.len() + 2;
            }
        }
        let Some(is) = rest[name..].strip_prefix(" = ") else { continue };
        let Some(end) = is.rfind(';').filter(|e| *e > 0 && name > 0) else { continue };
        // the doc lines right above, blank lines among them included
        let mut first = k;
        let mut at = k;
        while at > 0 {
            let s = lines[at - 1].trim();
            if s.starts_with("///") {
                first = at - 1;
            } else if !s.is_empty() || at == k {
                break;
            }
            at -= 1;
        }
        out.push((rest[..name].to_string(), is[..end].to_string(), doc_text(lines[first..k].iter().copied())));
    }
    out
}

/// Every `Codec` type of a module, in source order, and its aliases.
fn parse_module(path: &Path) -> Res<(Vec<Item>, Vec<Alias>)> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut items = Vec::new();
    let mut from = 0;
    while let Some(n) = text[from..].find("#[derive(") {
        let at = from + n;
        let inside = at + "#[derive(".len();
        let Some(close) = text[inside..].find(')').map(|c| inside + c) else { break };
        if !text[close..].starts_with(")]") {
            from = inside;
            continue;
        }
        from = close + 2;
        if !text[inside..close].split(',').any(|d| d.trim() == "Codec") {
            continue;
        }
        let after = &text[from..];
        let (head_at, is_enum, name, name_end) =
            head(after).ok_or_else(|| format!("{}: a derive with no type after it", path.display()))?;
        let mut k = from + name_end;
        k += text[k..].len() - text[k..].trim_start_matches(' ').len();
        let body = match text.as_bytes().get(k) {
            Some(b'{') => {
                let end = matching(&text, k, b'{', b'}')?;
                let body = &text[k + 1..end - 1];
                if is_enum { Body::Enum(parse_variants(body)?) } else { Body::Struct(parse_fields(body)?) }
            }
            Some(b'(') if !is_enum => {
                let end = matching(&text, k, b'(', b')')?;
                let parts = split_top(&text[k + 1..end - 1]);
                let field = |(i, t): (usize, &String)| (i.to_string(), t.trim().to_string(), Vec::new(), String::new());
                Body::Struct(parts.iter().enumerate().map(field).collect())
            }
            Some(b';') if !is_enum => Body::Struct(Vec::new()),
            other => {
                let found = other.map_or("the end".to_string(), |b| format!("{:?}", *b as char));
                return Err(format!("{}: {name}: unexpected {found}", path.display()));
            }
        };
        items.push(Item {
            name: name.to_string(),
            doc: doc_before(&text, at),
            check: check_of(&after[..head_at]),
            body,
        });
    }
    Ok((items, aliases(&text)))
}

fn notes(n: &[String]) -> String {
    if n.is_empty() { String::new() } else { format!(" ({})", n.join(", ")) }
}

/// The `fields` table.
pub fn fields_region(root: &Path) -> Res<String> {
    let mut out: Vec<String> = Vec::new();
    for module in MODULES {
        let (items, aliases) = parse_module(&root.join(RECORDS).join(format!("{module}.rs")))?;
        out.push(format!("#### `records::{module}`\n"));
        if !aliases.is_empty() {
            out.push("| Alias | Is | Meaning |".into());
            out.push("|---|---|---|".into());
            for (n, t, d) in &aliases {
                out.push(format!("| {} | {} | {} |", code(n), code(t), cell(d)));
            }
            out.push(String::new());
        }
        for it in &items {
            let mut head = match &it.body {
                Body::Struct(_) => format!("**`{}`** (struct", it.name),
                Body::Enum(vs) if !vs.iter().all(|v| matches!(v.shape, Shape::Unit)) => {
                    format!("**`{}`** (enum, a byte for the variant's position, then its fields", it.name)
                }
                Body::Enum(vs) if vs.iter().any(|v| v.discriminant.is_some()) => {
                    format!("**`{}`** (enum, stored as its discriminant, one byte", it.name)
                }
                Body::Enum(_) => format!("**`{}`** (enum, stored as its position, one byte", it.name),
            };
            if let Some(c) = &it.check {
                head += &format!("; checked after decoding by `checks::{c}`");
            }
            head.push(')');
            if !it.doc.is_empty() {
                head += &format!(": {}", it.doc);
            }
            out.push(head);
            out.push(String::new());
            match &it.body {
                Body::Struct(fields) if fields.is_empty() => {
                    out.push("No fields.\n".into());
                    continue;
                }
                Body::Struct(fields) => {
                    out.push("| Field | Type | Meaning |".into());
                    out.push("|---|---|---|".into());
                    for (n, t, no, d) in fields {
                        out.push(format!("| `{n}` | {}{} | {} |", code(t), notes(no), cell(d)));
                    }
                }
                Body::Enum(variants) => {
                    out.push("| Variant | Stored | Fields | Meaning |".into());
                    out.push("|---|---|---|---|".into());
                    for (pos, v) in variants.iter().enumerate() {
                        let stored = v.discriminant.clone().unwrap_or_else(|| pos.to_string());
                        let named = matches!(v.shape, Shape::Struct);
                        let one = |(n, t, no, _): &Field| {
                            let name = if named { format!("`{n}`: ") } else { String::new() };
                            format!("{name}{}{}", code(t), notes(no))
                        };
                        let fl = match v.shape {
                            Shape::Unit => String::new(),
                            _ => v.fields.iter().map(one).collect::<Vec<_>>().join("; "),
                        };
                        let docs = v.fields.iter().filter(|f| !f.3.is_empty());
                        let sub = docs.map(|(n, _, _, d)| format!("`{n}`: {d}")).collect::<Vec<_>>().join(" ");
                        let meaning = if sub.is_empty() { v.doc.clone() } else { format!("{} {sub}", v.doc) };
                        out.push(format!("| `{}` | {stored} | {fl} | {} |", v.name, cell(&meaning)));
                    }
                }
            }
            out.push(String::new());
        }
    }
    Ok(out.join("\n").trim_end().to_string() + "\n")
}

/// The body of `fn name(` in `text`, braces included.
fn fn_body<'a>(text: &'a str, name: &str) -> Res<&'a str> {
    let missing = || format!("{KIND_RS}: no fn {name}");
    let i = text.find(&format!("fn {name}(")).ok_or_else(missing)?;
    let j = i + text[i..].find('{').ok_or_else(missing)?;
    Ok(&text[j..matching(text, j, b'{', b'}')?])
}

/// Every `Kind::NAME` of `text`: where the name ends, and the name.
fn kind_names(text: &str) -> Vec<(usize, &str)> {
    let found = text.match_indices("Kind::").map(|(i, m)| (i + m.len(), word_at(&text[i + m.len()..])));
    found.filter(|(_, n)| !n.is_empty()).map(|(i, n)| (i + n.len(), n)).collect()
}

/// `Kind::NAME => "text"` pairs: the text is letters, digits, `_` and `-`.
fn kind_texts(text: &str) -> BTreeMap<&str, &str> {
    let mut out = BTreeMap::new();
    for (end, name) in kind_names(text) {
        if let Some(rest) = text[end..].strip_prefix(" => \"") {
            let value = &rest[..rest.find(|c| !word(c) && c != '-').unwrap_or(rest.len())];
            if !value.is_empty() && rest[value.len()..].starts_with('"') {
                out.insert(name, value);
            }
        }
    }
    out
}

/// The version of each kind: the number an arm of one or more `Kind::NAME` (joined by `|`) gives.
fn kind_versions(text: &str) -> BTreeMap<&str, &str> {
    let mut out = BTreeMap::new();
    let mut arm: Vec<&str> = Vec::new();
    let mut last = 0;
    for (end, name) in kind_names(text) {
        let between = &text[last..end - name.len() - "Kind::".len()];
        if !arm.is_empty() && between.trim().trim_start_matches('|').trim() != "" {
            arm.clear();
        }
        arm.push(name);
        last = end;
        if let Some(rest) = text[end..].trim_start().strip_prefix("=>") {
            let rest = rest.trim_start();
            let digits = &rest[..rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len())];
            if !digits.is_empty() {
                out.extend(arm.iter().map(|k| (*k, digits)));
            }
            arm.clear();
        }
    }
    out
}

/// The `kinds` table.
pub fn kinds_region(root: &Path) -> Res<String> {
    let read = |p: std::path::PathBuf| std::fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()));
    let text = read(root.join(KIND_RS))?;
    let open = "pub enum Kind {";
    let start = text.find(open).ok_or_else(|| format!("{KIND_RS}: no Kind enum"))? + open.len();
    let body = &text[start..matching(&text, start - 1, b'{', b'}')? - 1];
    let (mut kinds, mut docs) = (Vec::new(), Vec::new());
    for l in body.lines() {
        let s = l.trim();
        if s.starts_with("///") {
            docs.push(s);
            continue;
        }
        let name = word_at(s);
        let tag = s[name.len()..].strip_prefix(" = tag(*b\"").filter(|_| !name.is_empty());
        if let Some(rest) = tag
            && let Some((i, _)) = rest.char_indices().nth(4)
            && rest[i..].starts_with("\"),")
        {
            kinds.push((name, &rest[..i], doc_text(docs.drain(..))));
        }
    }
    let names = kind_texts(fn_body(&text, "name")?);
    let versions = kind_versions(fn_body(&text, "version")?);
    let before = |body: &str, mark: &str| -> BTreeSet<String> {
        let part = body.split(mark).next().unwrap_or(body);
        kind_names(part).into_iter().map(|(_, n)| n.to_string()).collect()
    };
    let meta = before(fn_body(&text, "home")?, "=> Home::Meta");
    let bytes = before(fn_body(&text, "payload")?, "=> Payload::Bytes");
    let mod_rs = read(root.join(RECORDS).join("mod.rs"))?;
    let mut record = BTreeMap::new();
    for (end, name) in kind_names(&mod_rs) {
        if let Some(rest) = mod_rs[end..].strip_prefix(" => node::<") {
            let module = word_at(rest);
            let ty = rest[module.len()..].strip_prefix("::").map(word_at).unwrap_or("");
            if !module.is_empty() && !ty.is_empty() && rest[module.len() + 2 + ty.len()..].starts_with('>') {
                record.insert(name, format!("{module}::{ty}"));
            }
        }
    }
    let mut out = vec![
        "| Kind | Tag | Name | Version | Volumes | Decodes as | What it is |".to_string(),
        "|---|---|---|---|---|---|---|".to_string(),
    ];
    for (k, tag, d) in &kinds {
        let (Some(name), Some(version)) = (names.get(k), versions.get(k)) else {
            return Err(format!("kind {k}: no name or version"));
        };
        let dec = if bytes.contains(*k) {
            "bytes (no record)".to_string()
        } else {
            code(&format!("records::{}", record.get(k).ok_or_else(|| format!("kind {k}: no record"))?))
        };
        let home = if meta.contains(*k) { "`meta`" } else { "content" };
        out.push(format!("| `{k}` | `{tag}` | `{name}` | {version} | {home} | {dec} | {} |", cell(d)));
    }
    Ok(out.join("\n") + "\n")
}

/// A table's opening marker line.
fn begin(name: &str) -> String {
    format!("<!-- {name}:begin (generated by ovol-tools fields; do not edit by hand) -->\n")
}

/// A table's closing marker.
fn end(name: &str) -> String {
    format!("<!-- {name}:end -->")
}

/// `doc` with `content` between the markers of `name`.
fn splice(doc: &str, name: &str, content: &str) -> Res<String> {
    let (b, e) = (begin(name), end(name));
    match (doc.find(&b), doc.find(&e)) {
        (Some(i), Some(j)) if j >= i => Ok(format!("{}{content}{}", &doc[..i + b.len()], &doc[j..])),
        _ => Err(format!("no {name} markers")),
    }
}

/// Runs the command: `<repo> [--doc FILE [--check]]`.
pub fn run(args: &[&str]) -> Res<()> {
    let usage = "usage: ovol-tools fields <repo> [--doc FILE [--check]]";
    let (root, doc, check) = match args {
        [root] => (root, None, false),
        [root, "--doc", doc] => (root, Some(doc), false),
        [root, "--doc", doc, "--check"] => (root, Some(doc), true),
        _ => return Err(usage.into()),
    };
    let root = Path::new(root);
    let (kinds, fields) = (kinds_region(root)?, fields_region(root)?);
    let Some(doc) = doc else {
        print!("{}{kinds}{}\n\n{}{fields}{}\n", begin("kinds"), end("kinds"), begin("fields"), end("fields"));
        return Ok(());
    };
    let old = std::fs::read_to_string(doc).map_err(|e| format!("{doc}: {e}"))?;
    let new = splice(&old, "kinds", &kinds).and_then(|d| splice(&d, "fields", &fields));
    let new = new.map_err(|e| format!("{doc}: {e}"))?;
    if check && new != old {
        return Err(format!("{doc}: out of date; run ovol-tools fields without --check"));
    }
    if new == old {
        println!("{doc}: up to date");
    } else {
        std::fs::write(doc, new).map_err(|e| format!("{doc}: {e}"))?;
        println!("{doc}: written");
    }
    Ok(())
}

#[cfg(test)]
mod tests;
