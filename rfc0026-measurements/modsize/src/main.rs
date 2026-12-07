//! modsize: reproducible per-file size and import measures for RFC 0026.
//!
//! Usage: modsize <repo-root> <scope-dir>... > out.tsv
//!
//! Definitions (all after removing test-only code):
//! * Files: every `.rs` under the scope dirs, skipping any path with a `tests`, `benches`,
//!   `examples` or `target` component, and skipping files that are only reachable through a
//!   test-gated `mod x;` declaration (resolved with Rust's module path rules, `#[path]` honoured).
//! * Test-only code: any item, impl item, trait item, foreign item, `let`, field, variant,
//!   match arm, struct-literal field, statement macro or common statement expression whose
//!   attributes include `#[test]` or a `#[cfg(..)]` whose predicate can only be true under
//!   `test` (`test`, `all(.., test, ..)`, `any` of such). `#![cfg(test)]` removes the file.
//! * sloc: lines holding at least one non-comment token outside test-only code.
//!   Doc comments count as comments. Lines inside a multi-line string literal count.
//! * phys: physical lines minus lines that lie entirely inside test-only code.
//! * use_leaves: leaves of every module-level `use` tree (file root and inline modules,
//!   any visibility), each name in braces once, a glob counted as one leaf.
//! * use_leaves_priv: the same, excluding `pub`/`pub(..)` re-exports.
//! * use_mods: distinct source module paths of those leaves.
//! * fn_body_use_leaves: leaves of `use` items inside function bodies (not in use_leaves).
//! * inline_full / inline_mod: distinct `crate::..` paths written outside `use` items
//!   (macro bodies included, since this is a token scan), as full paths and as their module
//!   prefix (last segment dropped).
use proc_macro2::{LineColumn, TokenStream, TokenTree};
use std::collections::{BTreeSet, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use syn::spanned::Spanned;
use syn::visit::Visit;

type Range = (LineColumn, LineColumn);

fn lc_le(a: LineColumn, b: LineColumn) -> bool {
    (a.line, a.column) <= (b.line, b.column)
}

/// Does this cfg predicate imply `test`?
fn requires_test(meta: &syn::Meta) -> bool {
    match meta {
        syn::Meta::Path(p) => p.is_ident("test"),
        syn::Meta::List(l) => {
            let nested: Vec<syn::Meta> = match l.parse_args_with(
                syn::punctuated::Punctuated::<syn::Meta, syn::Token![,]>::parse_terminated,
            ) {
                Ok(n) => n.into_iter().collect(),
                Err(_) => return false,
            };
            if l.path.is_ident("all") {
                nested.iter().any(requires_test)
            } else if l.path.is_ident("any") {
                !nested.is_empty() && nested.iter().all(requires_test)
            } else {
                false
            }
        }
        syn::Meta::NameValue(_) => false,
    }
}

#[derive(Default, Clone, Copy)]
struct Gate {
    exact: bool,
    any: bool,
}

fn gate(attrs: &[syn::Attribute]) -> Gate {
    let mut g = Gate::default();
    for a in attrs {
        if a.path().is_ident("test") {
            g.any = true;
        }
        if a.path().is_ident("cfg") {
            if let Ok(m) = a.parse_args::<syn::Meta>() {
                if matches!(&m, syn::Meta::Path(p) if p.is_ident("test")) {
                    g.exact = true;
                }
                if requires_test(&m) {
                    g.any = true;
                }
            }
        }
    }
    g
}

#[derive(Default)]
struct Removal {
    ranges: Vec<Range>,
    exact: usize,
    extra: usize,
}

impl Removal {
    fn check(&mut self, attrs: &[syn::Attribute], span: proc_macro2::Span) -> bool {
        let g = gate(attrs);
        if g.any {
            self.ranges.push((span.start(), span.end()));
            if g.exact {
                self.exact += 1;
            } else {
                self.extra += 1;
            }
            true
        } else {
            false
        }
    }
}

impl<'a> Visit<'a> for Removal {
    fn visit_item(&mut self, i: &'a syn::Item) {
        let attrs: &[syn::Attribute] = match i {
            syn::Item::Const(x) => &x.attrs,
            syn::Item::Enum(x) => &x.attrs,
            syn::Item::ExternCrate(x) => &x.attrs,
            syn::Item::Fn(x) => &x.attrs,
            syn::Item::ForeignMod(x) => &x.attrs,
            syn::Item::Impl(x) => &x.attrs,
            syn::Item::Macro(x) => &x.attrs,
            syn::Item::Mod(x) => &x.attrs,
            syn::Item::Static(x) => &x.attrs,
            syn::Item::Struct(x) => &x.attrs,
            syn::Item::Trait(x) => &x.attrs,
            syn::Item::TraitAlias(x) => &x.attrs,
            syn::Item::Type(x) => &x.attrs,
            syn::Item::Union(x) => &x.attrs,
            syn::Item::Use(x) => &x.attrs,
            _ => &[],
        };
        if !self.check(attrs, i.span()) {
            syn::visit::visit_item(self, i);
        }
    }
    fn visit_impl_item(&mut self, i: &'a syn::ImplItem) {
        let attrs: &[syn::Attribute] = match i {
            syn::ImplItem::Const(x) => &x.attrs,
            syn::ImplItem::Fn(x) => &x.attrs,
            syn::ImplItem::Type(x) => &x.attrs,
            syn::ImplItem::Macro(x) => &x.attrs,
            _ => &[],
        };
        if !self.check(attrs, i.span()) {
            syn::visit::visit_impl_item(self, i);
        }
    }
    fn visit_trait_item(&mut self, i: &'a syn::TraitItem) {
        let attrs: &[syn::Attribute] = match i {
            syn::TraitItem::Const(x) => &x.attrs,
            syn::TraitItem::Fn(x) => &x.attrs,
            syn::TraitItem::Type(x) => &x.attrs,
            syn::TraitItem::Macro(x) => &x.attrs,
            _ => &[],
        };
        if !self.check(attrs, i.span()) {
            syn::visit::visit_trait_item(self, i);
        }
    }
    fn visit_foreign_item(&mut self, i: &'a syn::ForeignItem) {
        let attrs: &[syn::Attribute] = match i {
            syn::ForeignItem::Fn(x) => &x.attrs,
            syn::ForeignItem::Static(x) => &x.attrs,
            syn::ForeignItem::Type(x) => &x.attrs,
            syn::ForeignItem::Macro(x) => &x.attrs,
            _ => &[],
        };
        if !self.check(attrs, i.span()) {
            syn::visit::visit_foreign_item(self, i);
        }
    }
    fn visit_local(&mut self, i: &'a syn::Local) {
        if !self.check(&i.attrs, i.span()) {
            syn::visit::visit_local(self, i);
        }
    }
    fn visit_stmt_macro(&mut self, i: &'a syn::StmtMacro) {
        if !self.check(&i.attrs, i.span()) {
            syn::visit::visit_stmt_macro(self, i);
        }
    }
    fn visit_field(&mut self, i: &'a syn::Field) {
        if !self.check(&i.attrs, i.span()) {
            syn::visit::visit_field(self, i);
        }
    }
    fn visit_variant(&mut self, i: &'a syn::Variant) {
        if !self.check(&i.attrs, i.span()) {
            syn::visit::visit_variant(self, i);
        }
    }
    fn visit_arm(&mut self, i: &'a syn::Arm) {
        if !self.check(&i.attrs, i.span()) {
            syn::visit::visit_arm(self, i);
        }
    }
    fn visit_field_value(&mut self, i: &'a syn::FieldValue) {
        if !self.check(&i.attrs, i.span()) {
            syn::visit::visit_field_value(self, i);
        }
    }
    fn visit_expr(&mut self, e: &'a syn::Expr) {
        let attrs: &[syn::Attribute] = match e {
            syn::Expr::Block(x) => &x.attrs,
            syn::Expr::Call(x) => &x.attrs,
            syn::Expr::MethodCall(x) => &x.attrs,
            syn::Expr::Macro(x) => &x.attrs,
            syn::Expr::If(x) => &x.attrs,
            syn::Expr::Assign(x) => &x.attrs,
            syn::Expr::Unsafe(x) => &x.attrs,
            syn::Expr::Struct(x) => &x.attrs,
            syn::Expr::Path(x) => &x.attrs,
            syn::Expr::Lit(x) => &x.attrs,
            _ => &[],
        };
        if !self.check(attrs, e.span()) {
            syn::visit::visit_expr(self, e);
        }
    }
}

/// `ranges` must be sorted and non-overlapping (see `merge`).
fn inside(ranges: &[Range], p: LineColumn) -> bool {
    let i = ranges.partition_point(|(a, _)| lc_le(*a, p));
    i > 0 && lc_le(p, ranges[i - 1].1)
}

/// Sort ranges and merge overlapping ones, so `inside` can binary-search.
fn merge(mut v: Vec<Range>) -> Vec<Range> {
    v.sort_by_key(|(a, _)| (a.line, a.column));
    let mut out: Vec<Range> = Vec::with_capacity(v.len());
    for r in v {
        match out.last_mut() {
            Some(last) if lc_le(r.0, last.1) => {
                if !lc_le(r.1, last.1) {
                    last.1 = r.1;
                }
            }
            _ => out.push(r),
        }
    }
    out
}

fn is_pub(v: &syn::Visibility) -> bool {
    !matches!(v, syn::Visibility::Inherited)
}

#[derive(Default)]
struct Uses {
    leaves: usize,
    leaves_priv: usize,
    globs: usize,
    mods: BTreeSet<String>,
    ranges: Vec<Range>,
}

fn walk_tree(t: &syn::UseTree, prefix: &mut Vec<String>, out: &mut Vec<(String, bool)>) {
    match t {
        syn::UseTree::Path(p) => {
            prefix.push(p.ident.to_string());
            walk_tree(&p.tree, prefix, out);
            prefix.pop();
        }
        syn::UseTree::Name(n) => {
            if n.ident == "self" {
                let parent = prefix[..prefix.len().saturating_sub(1)].join("::");
                out.push((parent, false));
            } else {
                out.push((prefix.join("::"), false));
            }
        }
        syn::UseTree::Rename(_) => out.push((prefix.join("::"), false)),
        syn::UseTree::Glob(_) => out.push((prefix.join("::"), true)),
        syn::UseTree::Group(g) => {
            for i in &g.items {
                walk_tree(i, prefix, out);
            }
        }
    }
}

fn collect_uses(items: &[syn::Item], removed: &[Range], u: &mut Uses) {
    for it in items {
        if inside(removed, it.span().start()) {
            continue;
        }
        match it {
            syn::Item::Use(x) => {
                u.ranges.push((x.span().start(), x.span().end()));
                let mut leaves = Vec::new();
                walk_tree(&x.tree, &mut Vec::new(), &mut leaves);
                u.leaves += leaves.len();
                if !is_pub(&x.vis) {
                    u.leaves_priv += leaves.len();
                }
                for (m, glob) in leaves {
                    if glob {
                        u.globs += 1;
                    }
                    u.mods.insert(m);
                }
            }
            syn::Item::Mod(m) => {
                if let Some((_, inner)) = &m.content {
                    collect_uses(inner, removed, u);
                }
            }
            _ => {}
        }
    }
}

fn fn_body_uses(file: &syn::File, removed: &[Range], u: &mut Uses) -> usize {
    struct FnUses<'r> {
        removed: &'r [Range],
        n: usize,
        ranges: Vec<Range>,
    }
    impl<'a, 'r> Visit<'a> for FnUses<'r> {
        fn visit_block(&mut self, b: &'a syn::Block) {
            for s in &b.stmts {
                if let syn::Stmt::Item(syn::Item::Use(x)) = s {
                    if !inside(self.removed, x.span().start()) {
                        let mut leaves = Vec::new();
                        walk_tree(&x.tree, &mut Vec::new(), &mut leaves);
                        self.n += leaves.len();
                        self.ranges.push((x.span().start(), x.span().end()));
                    }
                }
            }
            syn::visit::visit_block(self, b);
        }
    }
    let mut v = FnUses { removed, n: 0, ranges: Vec::new() };
    v.visit_file(file);
    u.ranges.extend(v.ranges);
    v.n
}

#[derive(Clone)]
enum Tok {
    Ident(String),
    Punct(char),
    Other,
}

/// Flatten a token stream into (range, is_comment, token) entries.
fn flatten(ts: TokenStream, lines: &[Vec<char>], out: &mut Vec<(Range, bool, Tok)>) {
    let toks: Vec<TokenTree> = ts.into_iter().collect();
    let mut i = 0;
    while i < toks.len() {
        let t = &toks[i];
        // Doc comments arrive as `#` [`!`] `[doc = ".."]`; the source at `#` starts with `//` or `/*`.
        if let TokenTree::Punct(p) = t {
            if p.as_char() == '#' {
                let s = p.span().start();
                let src_is_comment = lines
                    .get(s.line.saturating_sub(1))
                    .map(|l| {
                        let rest: String = l.iter().skip(s.column).take(2).collect();
                        rest == "//" || rest == "/*"
                    })
                    .unwrap_or(false);
                if src_is_comment {
                    let mut j = i + 1;
                    if let Some(TokenTree::Punct(b)) = toks.get(j) {
                        if b.as_char() == '!' {
                            j += 1;
                        }
                    }
                    if let Some(TokenTree::Group(g)) = toks.get(j) {
                        out.push(((s, g.span().end()), true, Tok::Other));
                        i = j + 1;
                        continue;
                    }
                }
            }
        }
        match t {
            TokenTree::Group(g) => {
                let o = g.span_open();
                let c = g.span_close();
                out.push(((o.start(), o.end()), false, Tok::Other));
                flatten(g.stream(), lines, out);
                out.push(((c.start(), c.end()), false, Tok::Other));
            }
            TokenTree::Ident(id) => {
                out.push(((id.span().start(), id.span().end()), false, Tok::Ident(id.to_string())))
            }
            TokenTree::Punct(p) => {
                out.push(((p.span().start(), p.span().end()), false, Tok::Punct(p.as_char())))
            }
            TokenTree::Literal(l) => {
                out.push(((l.span().start(), l.span().end()), false, Tok::Other))
            }
        }
        i += 1;
    }
}

struct FileResult {
    inline_syn: usize,
    phys_total: usize,
    phys: usize,
    sloc: usize,
    uses: Uses,
    fn_uses: usize,
    inline_full: usize,
    inline_mod: usize,
    facade: bool,
    generated: bool,
    removed_exact: usize,
    removed_extra: usize,
    whole_file_test: bool,
}

fn measure(text: &str, file: &syn::File) -> FileResult {
    let lines: Vec<Vec<char>> = text.lines().map(|l| l.chars().collect()).collect();
    let phys_total = lines.len();
    let generated = text.lines().take(5).any(|l| {
        l.trim_start().starts_with("//") && l.to_ascii_lowercase().contains("generated")
    });
    let whole_file_test = gate(&file.attrs).any;
    let mut rem = Removal::default();
    if whole_file_test {
        rem.ranges.push((
            LineColumn { line: 0, column: 0 },
            LineColumn { line: usize::MAX, column: usize::MAX },
        ));
    } else {
        rem.visit_file(file);
    }
    let removed = merge(rem.ranges.clone());
    let mut uses = Uses::default();
    collect_uses(&file.items, &removed, &mut uses);
    let fn_uses = fn_body_uses(file, &removed, &mut uses);
    uses.ranges = merge(std::mem::take(&mut uses.ranges));

    let ts: TokenStream = text.parse().unwrap_or_default();
    let mut toks = Vec::new();
    flatten(ts, &lines, &mut toks);
    let mut code_lines: HashSet<usize> = HashSet::new();
    let mut kept: Vec<(Range, Tok)> = Vec::new();
    for (r, is_comment, t) in &toks {
        if *is_comment || inside(&removed, r.0) {
            continue;
        }
        for l in r.0.line..=r.1.line {
            code_lines.insert(l);
        }
        kept.push((*r, t.clone()));
    }
    let mut removed_lines: HashSet<usize> = HashSet::new();
    for (a, b) in &removed {
        if a.line == 0 {
            removed_lines.extend(1..=phys_total);
            break;
        }
        for l in a.line..=b.line {
            let line = lines.get(l - 1);
            let start_ok = l > a.line
                || line.map(|s| s.iter().take(a.column).all(|c| c.is_whitespace())).unwrap_or(true);
            let end_ok = l < b.line
                || line.map(|s| s.iter().skip(b.column).all(|c| c.is_whitespace())).unwrap_or(true);
            if start_ok && end_ok {
                removed_lines.insert(l);
            }
        }
    }
    let phys = phys_total.saturating_sub(removed_lines.len());

    let mut full: BTreeSet<String> = BTreeSet::new();
    let mut modp: BTreeSet<String> = BTreeSet::new();
    let n = kept.len();
    let mut i = 0;
    while i < n {
        if let Tok::Ident(s) = &kept[i].1 {
            if s == "crate" && !inside(&uses.ranges, kept[i].0 .0) {
                let mut segs: Vec<String> = Vec::new();
                let mut j = i + 1;
                loop {
                    let c1 = matches!(kept.get(j).map(|k| &k.1), Some(Tok::Punct(':')));
                    let c2 = matches!(kept.get(j + 1).map(|k| &k.1), Some(Tok::Punct(':')));
                    if !(c1 && c2) {
                        break;
                    }
                    match kept.get(j + 2).map(|k| &k.1) {
                        Some(Tok::Ident(seg)) => {
                            segs.push(seg.clone());
                            j += 3;
                        }
                        _ => break,
                    }
                }
                if !segs.is_empty() {
                    full.insert(segs.join("::"));
                    let m = if segs.len() > 1 { segs[..segs.len() - 1].join("::") } else { String::new() };
                    modp.insert(m);
                }
                i = j.max(i + 1);
                continue;
            }
        }
        i += 1;
    }

    let live: Vec<&syn::Item> =
        file.items.iter().filter(|it| !inside(&removed, it.span().start())).collect();
    let facade = live.iter().any(|it| matches!(it, syn::Item::Use(_)))
        && live.iter().all(|it| match it {
            syn::Item::Use(u) => is_pub(&u.vis),
            syn::Item::Mod(m) => m.content.is_none(),
            syn::Item::ExternCrate(_) => true,
            _ => false,
        });

    // Variant: syn path visitor (macro bodies not seen), outside `use` items.
    struct PathV<'r> { removed: &'r [Range], set: BTreeSet<String> }
    impl<'a, 'r> Visit<'a> for PathV<'r> {
        fn visit_item_use(&mut self, _: &'a syn::ItemUse) {}
        fn visit_path(&mut self, p: &'a syn::Path) {
            if p.segments.first().map(|s| s.ident == "crate").unwrap_or(false)
                && p.segments.len() > 1
                && !inside(self.removed, p.span().start())
            {
                let v: Vec<String> = p.segments.iter().skip(1).map(|s| s.ident.to_string()).collect();
                self.set.insert(v.join("::"));
            }
            syn::visit::visit_path(self, p);
        }
    }
    let mut pv = PathV { removed: &removed, set: BTreeSet::new() };
    pv.visit_file(file);
    let inline_syn = pv.set.len();

    FileResult {
        inline_syn,
        phys_total,
        phys,
        sloc: code_lines.len(),
        uses,
        fn_uses,
        inline_full: full.len(),
        inline_mod: modp.len(),
        facade,
        generated,
        removed_exact: rem.exact,
        removed_extra: rem.extra,
        whole_file_test,
    }
}

fn skip_name(name: &str) -> bool {
    matches!(name, "tests" | "benches" | "examples" | "target")
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = fs::read_dir(dir) else { return };
    let mut entries: Vec<_> = rd.flatten().map(|e| e.path()).collect();
    entries.sort();
    for p in entries {
        let name = p.file_name().and_then(|s| s.to_str()).unwrap_or("").to_string();
        if p.is_dir() {
            if !skip_name(&name) {
                walk(&p, out);
            }
        } else if name.ends_with(".rs") {
            out.push(p);
        }
    }
}

/// Directory in which `mod x;` at the top level of `file` is looked up.
fn mod_dir(file: &Path) -> PathBuf {
    let parent = file.parent().unwrap_or(Path::new("")).to_path_buf();
    let name = file.file_name().and_then(|s| s.to_str()).unwrap_or("");
    if matches!(name, "mod.rs" | "lib.rs" | "main.rs" | "build.rs") {
        parent
    } else {
        parent.join(file.file_stem().unwrap_or_default())
    }
}

fn path_attr(attrs: &[syn::Attribute]) -> Option<String> {
    for a in attrs {
        if a.path().is_ident("path") {
            if let syn::Meta::NameValue(nv) = &a.meta {
                if let syn::Expr::Lit(syn::ExprLit { lit: syn::Lit::Str(s), .. }) = &nv.value {
                    return Some(s.value());
                }
            }
        }
    }
    None
}

/// Collect (child file, test_gated) for every `mod x;` in `items`.
fn mod_decls(
    items: &[syn::Item],
    file: &Path,
    dir: &Path,
    inline_depth: usize,
    gated: bool,
    out: &mut Vec<(PathBuf, bool)>,
) {
    for it in items {
        if let syn::Item::Mod(m) = it {
            let g = gated || gate(&m.attrs).any;
            let name = m.ident.to_string();
            match &m.content {
                None => {
                    let cands: Vec<PathBuf> = if let Some(p) = path_attr(&m.attrs) {
                        let base = if inline_depth == 0 {
                            file.parent().unwrap_or(Path::new("")).to_path_buf()
                        } else {
                            dir.to_path_buf()
                        };
                        vec![base.join(p)]
                    } else {
                        vec![dir.join(format!("{name}.rs")), dir.join(&name).join("mod.rs")]
                    };
                    if let Some(c) = cands.into_iter().find(|c| c.exists()) {
                        out.push((c, g));
                    }
                }
                Some((_, inner)) => {
                    let sub = match path_attr(&m.attrs) {
                        Some(p) => dir.join(p),
                        None => dir.join(&name),
                    };
                    mod_decls(inner, file, &sub, inline_depth + 1, g, out);
                }
            }
        }
    }
}

/// Crate roots and build scripts are compiled on their own, whoever else includes them.
fn is_root(p: &Path) -> bool {
    let name = p.file_name().and_then(|s| s.to_str()).unwrap_or("");
    let parent = p.parent().and_then(|d| d.file_name()).and_then(|s| s.to_str()).unwrap_or("");
    name == "build.rs" || (parent == "src" && matches!(name, "lib.rs" | "main.rs")) || parent == "bin"
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 3 {
        eprintln!("usage: modsize <repo-root> <scope-dir>...");
        std::process::exit(2);
    }
    let root = PathBuf::from(&args[1]);
    let mut files = Vec::new();
    for s in &args[2..] {
        walk(&root.join(s), &mut files);
    }
    let mut parsed: Vec<(PathBuf, String, Option<syn::File>)> = Vec::new();
    for f in &files {
        let text = fs::read_to_string(f).unwrap_or_default();
        let ast = syn::parse_file(&text).ok();
        parsed.push((f.clone(), text, ast));
    }
    let canon = |p: &Path| fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let mut edges: Vec<(PathBuf, PathBuf, bool)> = Vec::new();
    for (f, _, ast) in &parsed {
        if let Some(ast) = ast {
            let mut out = Vec::new();
            mod_decls(&ast.items, f, &mod_dir(f), 0, gate(&ast.attrs).any, &mut out);
            for (c, g) in out {
                edges.push((canon(f), canon(&c), g));
            }
        }
    }
    // Test-only: every declaration of the file is gated or sits in a test-only file.
    let mut test_only: HashSet<PathBuf> = HashSet::new();
    loop {
        let mut nontest_ref: HashSet<&PathBuf> = HashSet::new();
        let mut test_ref: HashSet<&PathBuf> = HashSet::new();
        for (parent, child, g) in &edges {
            if is_root(child) {
                continue;
            }
            if *g || test_only.contains(parent) {
                test_ref.insert(child);
            } else {
                nontest_ref.insert(child);
            }
        }
        let new: Vec<PathBuf> = test_ref
            .iter()
            .filter(|c| !nontest_ref.contains(*c) && !test_only.contains(**c))
            .map(|c| (*c).clone())
            .collect();
        if new.is_empty() {
            break;
        }
        test_only.extend(new);
    }
    println!("path\tphys_total\tphys\tsloc\tuse_leaves\tuse_leaves_priv\tglobs\tuse_mods\tfn_body_use_leaves\tinline_full\tinline_mod\tfacade\tgenerated\tremoved_cfg_test\tremoved_other_test_gates\tinline_syn_full\tstatus");
    for (f, text, ast) in &parsed {
        let rel = f.strip_prefix(&root).unwrap_or(f).to_string_lossy().replace('\\', "/");
        if test_only.contains(&canon(f)) {
            eprintln!("skipped test-only module file: {rel}");
            continue;
        }
        let Some(ast) = ast else {
            println!("{rel}\t{}\t\t\t\t\t\t\t\t\t\t\t\t\t\t\tparse_error", text.lines().count());
            continue;
        };
        let r = measure(text, ast);
        let status = if r.whole_file_test { "file_cfg_test" } else { "ok" };
        println!(
            "{rel}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{status}",
            r.phys_total,
            r.phys,
            r.sloc,
            r.uses.leaves,
            r.uses.leaves_priv,
            r.uses.globs,
            r.uses.mods.len(),
            r.fn_uses,
            r.inline_full,
            r.inline_mod,
            r.facade as u8,
            r.generated as u8,
            r.removed_exact,
            r.removed_extra,
            r.inline_syn
        );
    }
}
