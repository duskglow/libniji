// The readers (and a bounded one, which is not a reader), as the boundary crate's `strz` module names them.
pub unsafe fn strz<'a>(_p: *const i8) -> &'a [u8] { &[] }
pub unsafe fn strz_opt<'a>(_p: *const i8) -> Option<&'a [u8]> { None }
pub unsafe fn strz_mut_or_empty<'a>(_p: *mut i8) -> &'a mut [u8] { &mut [] }
pub unsafe fn wcsz<'a>(_p: *const i32) -> &'a [i32] { &[] }
pub unsafe fn len(_p: *const i8) -> usize { 0 }
pub unsafe fn strz_n<'a>(_p: *const i8, _n: usize) -> &'a [u8] { &[] }
pub trait TextAt {
    fn text_at(&mut self, addr: usize) -> Option<&[u8]>;
}
pub struct CText;
impl TextAt for CText {
    fn text_at(&mut self, _addr: usize) -> Option<&[u8]> { None }
}
// A use inside the module that defines the readers (xtask leaves the module out; the lint records it).
pub fn composed(p: *const i8) -> usize { unsafe { strz(p).len() } }
