//! TOOLING-EVAL prototype: the measure-sites check of xtask/src/waste.rs as a dylint late lint. It resolves every
//! path expression and method call to its definition, so a use of a reader is found by what it names, not by text.
//! Each use is appended to the file named by MEASURE_SITES_OUT: location, enclosing item, reader, full path.
#![feature(rustc_private)]
#![allow(unused_extern_crates)]

extern crate rustc_hir;
extern crate rustc_span;

use rustc_hir::{Expr, ExprKind};
use rustc_lint::{LateContext, LateLintPass, LintContext};
use std::io::Write;

dylint_linting::declare_late_lint! {
    /// ### What it does
    /// Records every use of an unbounded string reader (TOOLING-EVAL prototype of measure-sites).
    pub MEASURE_SITES,
    Warn,
    "a use of an unbounded string reader"
}

const READERS: &[&str] = &["strz", "strz_opt", "strz_mut", "strz_mut_z", "strz_mut_or_empty", "wcsz", "wcsz_mut", "text_at"];

impl<'tcx> LateLintPass<'tcx> for MeasureSites {
    fn check_expr(&mut self, cx: &LateContext<'tcx>, e: &'tcx Expr<'tcx>) {
        let def = match &e.kind {
            ExprKind::Path(q) => cx.qpath_res(q, e.hir_id).opt_def_id(),
            ExprKind::MethodCall(..) => cx.typeck_results().type_dependent_def_id(e.hir_id),
            _ => None,
        };
        let Some(def) = def else { return };
        let Some(name) = cx.tcx.opt_item_name(def) else { return };
        let name = name.to_string();
        let path = cx.tcx.def_path_str(def);
        let hit = (READERS.contains(&name.as_str()) && (path.contains("strz") || name == "text_at")) || path.ends_with("strz::len");
        if !hit {
            return;
        }
        let owner = cx.tcx.def_path_str(e.hir_id.owner.to_def_id());
        let loc = cx.sess().source_map().span_to_diagnostic_string(e.span.source_callsite());
        if let Ok(out) = std::env::var("MEASURE_SITES_OUT") {
            if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(out) {
                let _ = writeln!(f, "{loc}\t{owner}\t{name}\t{path}");
            }
        }
    }
}
