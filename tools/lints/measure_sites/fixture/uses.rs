use crate::strz::{self, CText, TextAt};
pub extern "C" fn strspn(s: *const i8) -> usize {
    let t = unsafe { strz::strz(s) };
    // strz(s) in a comment
    let u = "strz::strz(s)";
    let h = unsafe { strz::strz_n(s, 4) };
    fn inner(p: *const i32) { let _ = unsafe { strz::wcsz(p) }; }
    let n = unsafe { crate::strz::len(s) };
    0
}
fn helper(p: *mut i8) -> usize {
    let a = unsafe { strz::strz_mut_or_empty(p) };
    let b = unsafe { strz::strz_opt(p as _) };
    a.len()
}
fn strz(p: *const i8) {}
fn same_name(p: *const i8) { strz(p) }
fn alias(p: *const i8) {
    use crate::strz::strz as whole;
    let _ = unsafe { whole(p) };
}
fn pointer() -> unsafe fn(*const i8) -> &'static [u8] {
    strz::strz
}
macro_rules! make {
    ($($name:ident),*) => { $(pub fn $name(p: *const i8) { let _ = unsafe { crate::strz::strz(p) }; })* };
}
make!(made_a, made_b);
fn methods<T: TextAt>(t: &mut T, c: &mut CText) {
    let _ = t.text_at(0);
    let _ = c.text_at(0);
}
fn closure(p: *const i8) {
    let f = |q: *const i8| unsafe { strz::strz(q) };
    let _ = f(p);
}
fn a(p: *const i8) {
    if cfg!(feature = "selftest") {
        let _ = unsafe { strz::strz(p) };
    } else {
        let _ = unsafe { strz::strz(p) };
    }
    if cfg!(feature = "selftest") { let _ = unsafe { strz::strz(p) }; } else { let _ = unsafe { strz::wcsz(p as _) }; }
    if cfg!(feature = "selftest") || p.is_null() { let _ = unsafe { strz::strz(p) }; }
    if !cfg!(feature = "selftest") { let _ = unsafe { strz::strz(p) }; }
}
#[cfg(feature = "selftest")]
fn b(p: *const i8) {
    let _ = unsafe { strz::strz(p) };
}
#[cfg(not(feature = "selftest"))]
fn c(p: *const i8) {
    let _ = unsafe { strz::strz(p) };
}
#[cfg(test)]
mod tests {
    fn d(p: *const i8) { let _ = unsafe { crate::strz::strz(p) }; }
}
#[cfg_attr(feature = "selftest", allow(dead_code))]
fn f(p: *const i8) { let _ = unsafe { strz::strz(p) }; }
#[cfg(any(feature = "selftest", niji_portable_scan))]
fn g(p: *const i8) { let _ = unsafe { strz::strz(p) }; }
impl CText {
    fn method(&self, p: *const i8) { let _ = unsafe { strz::strz(p) }; }
}
