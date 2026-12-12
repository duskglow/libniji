//! Placement by phase (docs/plans/EFFICIENT-BY-CONSTRUCTION-DESIGN-ANALYSIS.md §7, D-X.243): a static
//! the library writes or reads at start-up, or at the first call of an operation, says so where it is
//! defined. [`phase!`] gives it a section whose name carries the phase,
//! `.data.niji.phase.<tag>.<module path>::<NAME>` (`.bss.` for a `zeroed` one), and `cargo xtask so`
//! (xtask/src/coldbss.rs `move_startup_state`, `move_relocated_data`) places every such section by
//! that name: there is no list to keep beside the code. The products test
//! `init_startup_data_accesses_are_in_the_data1_cluster` names any start-up touch outside the cluster;
//! the fix is a `phase!` around that static.
//!
//! Tags (the order they are linked in; within one, by module path and name, a page-aligned static last):
//! * `startup(<group>)`: what every process's start writes, and what every `fork` touches
//!   (`start.<rank><group>`). The group is the reason the static is there (D-X.231): the event that
//!   first touches it: `cpu` (feature detection), `aux` (auxiliary vector, vDSO, arguments, exit
//!   handlers), `heap` (the first allocation), `thread` (the initial thread, TLS, rseq), `fork` (the
//!   words every `fork` reads and the locks `fork::lock_all` takes when the process has threads, beside
//!   the thread words such a fork writes anyway, D-X.235), `stdio`, `locale` (and name-service state).
//!   Groups touched at different events lie apart, each group together (D-X.243). Other state belongs
//!   in `first_use` or nowhere.
//! * `first_use(<call>)`: the first call of one operation (`use.<rank><call>`), in the first-call
//!   cluster after every start-up object: `setlocale`, `io` (the first close, read or write),
//!   `printf`, `localtime`, `setenv`, `gettext` (last: its catalog state is the largest).
//! * `first_use(getopt)`: placed in libc.so.6 only (`so.getopt`): in libc.a the static probes'
//!   `.data1` bin has no room for it.
//!
//! `zeroed` after the phase is required for a static whose value is all zero bytes (its section is
//! zero-filled); a non-zero value there fails to compile. C and assembler objects use the same
//! section names (`csys/include/niji_csys.h` `NIJI_PHASE_DATA`, `NIJI_PHASE_BSS`).

/// Declares a static with the phase that first touches it; see the [module documentation](self).
///
/// ```ignore
/// niji_kernel::phase! { startup(heap), zeroed;
///     /// The heap's state.
///     static HEAP: Heap = Heap::new();
/// }
/// ```
#[macro_export]
macro_rules! phase {
    (startup(cpu) $(, $z:ident)?; $($i:tt)*) => { $crate::phase!(@place "start.1cpu" $(, $z)?; $($i)*); };
    (startup(aux) $(, $z:ident)?; $($i:tt)*) => { $crate::phase!(@place "start.2aux" $(, $z)?; $($i)*); };
    (startup(heap) $(, $z:ident)?; $($i:tt)*) => { $crate::phase!(@place "start.3heap" $(, $z)?; $($i)*); };
    (startup(thread) $(, $z:ident)?; $($i:tt)*) => { $crate::phase!(@place "start.4thread" $(, $z)?; $($i)*); };
    (startup(fork) $(, $z:ident)?; $($i:tt)*) => { $crate::phase!(@place "start.5fork" $(, $z)?; $($i)*); };
    (startup(stdio) $(, $z:ident)?; $($i:tt)*) => { $crate::phase!(@place "start.6stdio" $(, $z)?; $($i)*); };
    (startup(locale) $(, $z:ident)?; $($i:tt)*) => { $crate::phase!(@place "start.7locale" $(, $z)?; $($i)*); };
    (first_use(setlocale) $(, $z:ident)?; $($i:tt)*) => { $crate::phase!(@place "use.1setlocale" $(, $z)?; $($i)*); };
    (first_use(io) $(, $z:ident)?; $($i:tt)*) => { $crate::phase!(@place "use.2io" $(, $z)?; $($i)*); };
    (first_use(printf) $(, $z:ident)?; $($i:tt)*) => { $crate::phase!(@place "use.3printf" $(, $z)?; $($i)*); };
    (first_use(localtime) $(, $z:ident)?; $($i:tt)*) => { $crate::phase!(@place "use.4localtime" $(, $z)?; $($i)*); };
    (first_use(setenv) $(, $z:ident)?; $($i:tt)*) => { $crate::phase!(@place "use.5setenv" $(, $z)?; $($i)*); };
    (first_use(gettext) $(, $z:ident)?; $($i:tt)*) => { $crate::phase!(@place "use.6gettext" $(, $z)?; $($i)*); };
    (first_use(getopt) $(, $z:ident)?; $($i:tt)*) => { $crate::phase!(@place "so.getopt" $(, $z)?; $($i)*); };
    (@place $tag:literal; $(#[$m:meta])* $v:vis static $n:ident: $t:ty = $e:expr;) => {
        $(#[$m])*
        #[unsafe(link_section = concat!(".data.niji.phase.", $tag, ".", module_path!(), "::", stringify!($n)))]
        $v static $n: $t = $e;
    };
    (@place $tag:literal, zeroed; $(#[$m:meta])* $v:vis static $n:ident: $t:ty = $e:expr;) => {
        $(#[$m])*
        #[unsafe(link_section = concat!(".bss.niji.phase.", $tag, ".", module_path!(), "::", stringify!($n)))]
        $v static $n: $t = $e;
    };
}
