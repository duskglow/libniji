//! The measure-sites lint (DYLINT-MEASURE-SITES; the check is `measure-sites` of `cargo xtask static`,
//! xtask/src/waste.rs): every use of an unbounded reader of `niji-boundary` (a whole-input measure), found by what the
//! use RESOLVES to, not by its text. A path expression (a call, a function pointer taken, a `use ... as` alias) or a
//! method call whose definition is a reader is one site; an alias, a re-export or a macro body cannot hide one.
//!
//! The readers: the functions `strz`, `strz_opt`, `strz_mut`, `strz_mut_z`, `strz_mut_or_empty`, `wcsz`, `wcsz_mut`
//! and `len` of the boundary crate's `strz` module, and the method `TextAt::text_at` (CText's). Each site is one
//! warning of this lint, whose message is a record xtask reads (cargo replays a fresh crate's warnings, so an
//! unchanged crate is not checked again and still reports every site):
//!
//! `measure-site|function|export|reader|written at` (`|`: rustc shows a tab as spaces)
//!
//! - function: the innermost enclosing `fn` (a closure or block is its function's; a function a macro generates is
//!   itself, so the sites of a macro body are one per generated function); `?` outside every function;
//! - export: the innermost enclosing `extern "C" fn`, or `-`;
//! - reader: the kind (`strz`, `strz_opt`, `strz_mut`, `wcsz`, `strz::len`, `text_at`);
//! - written at: where the use's text is (inside a macro body, the body's line), so two uses that one macro call
//!   generates in one function stay two warnings. The warning's own span is the outermost call site (the line a
//!   reader of the source sees).
//!
//! Exempt by construction: code this configuration does not compile (`#[cfg(..)]` false), and the arm of
//! `if cfg!(P) { .. }` when `cfg!(P)` is `false` in this configuration (the condition is the `cfg!` alone; its `else`
//! is compiled code). xtask runs the lint in every configuration a product builds the crate with, so the union of the
//! runs is every site some product compiles.
#![feature(rustc_private)]
#![allow(unused_extern_crates)]

extern crate rustc_abi;
extern crate rustc_ast;
extern crate rustc_errors;
extern crate rustc_hir;
extern crate rustc_middle;
extern crate rustc_span;

use rustc_abi::ExternAbi;
use rustc_ast::LitKind;
use rustc_errors::{Diag, DiagCtxtHandle, Diagnostic, Level};
use rustc_hir::def::DefKind;
use rustc_hir::def_id::DefId;
use rustc_hir::{Expr, ExprKind, HirId, Node};
use rustc_lint::{LateContext, LateLintPass, LintContext};
use rustc_middle::ty::TyCtxt;
use rustc_span::{ExpnKind, Span};

dylint_linting::declare_late_lint! {
    /// ### What it does
    /// Records every use of an unbounded string reader of niji-boundary (xtask measure-sites reads the records).
    pub MEASURE_SITES,
    Warn,
    "a use of an unbounded string reader"
}

/// One site's record: the warning's whole message.
struct Record(String);

impl<'a> Diagnostic<'a> for Record {
    fn into_diag(self, dcx: DiagCtxtHandle<'a>, level: Level) -> Diag<'a> {
        Diag::new(dcx, level, self.0)
    }
}

/// The crate whose readers count, as rustc names it.
const CRATE: &str = "niji_boundary";
/// The readers of the `strz` module by name, and the kind each is recorded as.
const STRZ_READERS: &[(&str, &str)] = &[
    ("strz", "strz"),
    ("strz_opt", "strz_opt"),
    ("strz_mut", "strz_mut"),
    ("strz_mut_z", "strz_mut"),
    ("strz_mut_or_empty", "strz_mut"),
    ("wcsz", "wcsz"),
    ("wcsz_mut", "wcsz"),
    ("len", "strz::len"),
];

/// The reader kind `def` is, if it is one.
fn reader_kind(tcx: TyCtxt<'_>, def: DefId) -> Option<&'static str> {
    let name = tcx.opt_item_name(def)?;
    let parent = tcx.opt_parent(def)?;
    if name.as_str() == "text_at" {
        // The trait method (a call through the trait) or CText's impl of it.
        let owner = match tcx.def_kind(parent) {
            DefKind::Impl { of_trait: true } => tcx.impl_trait_header(parent).trait_ref.skip_binder().def_id,
            _ => parent,
        };
        return (tcx.opt_item_name(owner)?.as_str() == "TextAt").then_some("text_at");
    }
    if tcx.crate_name(def.krate).as_str() != CRATE || tcx.def_kind(parent) != DefKind::Mod || tcx.opt_item_name(parent)?.as_str() != "strz" {
        return None;
    }
    STRZ_READERS.iter().find(|(n, _)| *n == name.as_str()).map(|(_, k)| *k)
}

/// Whether `e` is the expansion of `cfg!(..)` that this configuration makes `false`.
fn false_cfg(e: &Expr<'_>) -> bool {
    let e = match e.kind {
        ExprKind::DropTemps(inner) => inner,
        _ => e,
    };
    let from_cfg = matches!(e.span.ctxt().outer_expn_data().kind, ExpnKind::Macro(_, name) if name.as_str() == "cfg");
    from_cfg && matches!(e.kind, ExprKind::Lit(lit) if matches!(lit.node, LitKind::Bool(false)))
}

/// Whether `id` is inside the arm of an `if cfg!(P)` whose `cfg!(P)` is false here.
fn in_false_cfg_arm(cx: &LateContext<'_>, id: HirId) -> bool {
    let mut child = id;
    for (pid, node) in cx.tcx.hir_parent_iter(id) {
        if let Node::Expr(Expr { kind: ExprKind::If(cond, then, _), .. }) = node {
            if then.hir_id == child && false_cfg(cond) {
                return true;
            }
        }
        child = pid;
    }
    false
}

/// The innermost enclosing function of `id`, and the innermost enclosing `extern "C"` one.
fn enclosing(cx: &LateContext<'_>, id: HirId) -> (String, String) {
    let tcx = cx.tcx;
    let mut func = None;
    let mut export = None;
    let mut d = Some(id.owner.to_def_id());
    while let Some(def) = d {
        if matches!(tcx.def_kind(def), DefKind::Fn | DefKind::AssocFn) {
            let name = tcx.item_name(def).to_string();
            if export.is_none() && matches!(tcx.fn_sig(def).skip_binder().abi(), ExternAbi::C { .. }) {
                export = Some(name.clone());
            }
            func.get_or_insert(name);
        }
        d = tcx.opt_parent(def);
    }
    (func.unwrap_or_else(|| "?".into()), export.unwrap_or_else(|| "-".into()))
}

impl<'tcx> LateLintPass<'tcx> for MeasureSites {
    fn check_expr(&mut self, cx: &LateContext<'tcx>, e: &'tcx Expr<'tcx>) {
        let def = match &e.kind {
            ExprKind::Path(q) => cx.qpath_res(q, e.hir_id).opt_def_id(),
            ExprKind::MethodCall(..) => cx.typeck_results().type_dependent_def_id(e.hir_id),
            _ => None,
        };
        let Some(kind) = def.and_then(|d| reader_kind(cx.tcx, d)) else { return };
        if in_false_cfg_arm(cx, e.hir_id) {
            return;
        }
        let (func, export) = enclosing(cx, e.hir_id);
        let written: Span = e.span;
        let at = cx.sess().source_map().span_to_diagnostic_string(written);
        let msg = format!("measure-site|{func}|{export}|{kind}|{at}");
        cx.emit_span_lint(MEASURE_SITES, e.span.source_callsite(), Record(msg));
    }
}
