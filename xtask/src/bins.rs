//! LAYOUT-WINDOW-BINS (plan/layout-budget-rethink.md section 3, D-X.103): the window-bin plan of the hot
//! text group. `cargo xtask so` applies the plan (slice 2: section names and alignments, [`Plan::placements`]),
//! writes it to `target/product/<profile>/layout-bins.tsv` and prints its summary.
//!
//! Every grouped section has a **signature**: the `page_faults.c` modes whose trace runs it
//! (`hot-text.signatures`, written by `tools/hottext/regen.sh`). A **bin** holds at most [`BIN`] bytes and,
//! once the plan is applied, starts on a [`BIN`] boundary, so a mode's text count over the group is the
//! number of windows of the bins it touches: a function of the plan alone, which growth inside a bin that
//! still fits, or growth anywhere else, cannot move. The cost of a plan is the sum over modes of the windows
//! each one touches, which is the sum over bins of (modes touching the bin x the bin's windows).
//!
//! The planner takes the groups of the start-up modes first ([`STARTUP_MODES`], D-X.274), then the rest, each from the
//! widest signature down (first touch breaks ties), and puts
//! each group whole into the existing bin it adds the fewest modes to (the first such bin), or else into
//! fresh bins, split only where a bin is full. A group whose signature is inside a bin's modes costs
//! nothing there, so nested signatures share bins. The gap between a bin's end and the next boundary is
//! filled best-fit (largest first) from cold sections of the members every program links; what is left is
//! the residual fill. [`Plan::bound`] is a lower bound per mode (its bytes over [`BIN`], rounded up), so
//! the plan's distance from optimal is printed, not assumed.
//!
//! LAYOUT-WINDOW-BINS-5: the last bin is filled to its boundary too, and libc.a's static anchor ends the group there
//! ([`GROUP_END`]), so a program's own text after the group (the probe's `main`, compiled into `.text`)
//! starts on a window boundary instead of wherever the last bin happens to end: a `main` across that
//! boundary cost every mode a second fault for it (start-up 12 against 11, fast products).
//!
//! LAYOUT-WINDOW-BINS-4: a phase mode counts only the faults after its warm-up, so its signatures carry the
//! warm-up as a mode of its own ([`WARM_UP`]); the planner groups by the modes that count a section
//! ([`counted`]) and charges a phase mode nothing in a bin its warm-up runs in, so the measured phase's
//! sections join the bins the warm-up faulted when they have room. (Placing them there ahead of their
//! turn was tried in LAYOUT-WINDOW-BINS-4: it pushed start-up and printf text out of the head bins.)
//! HEAP-ADDRESS-SPACE-6: a group only measured phases count never joins the head bin, which can lie
//! across two windows ([`head_may_take`]). A group that counts a measured phase besides other modes
//! prefers a later bin to the head bin at equal cost ([`head_takes`], CRT-START-FILES-2), for the same reason.
//! LAYOUT-HEAD-BIN-TAIL (D-X.162): when, in list order, a section a measured phase counts would be linked
//! after the last head-bin section its warm-up runs, the sections measured phases count are linked ahead of
//! the last member every such warm-up runs ([`head_order`]), so no split of the head bin leaves a measured
//! phase's section alone in a window its warm-up did not fault, whichever function happens to sort last.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

/// The fault-around window of the reference hosts (64 KiB), the bin capacity and alignment.
pub const BIN: u64 = 0x10000;
/// The generated signatures list, next to `hot-text.list` (one of [`crate::hotlists::GENERATED`]).
pub const SIGNATURES: &str = "hot-text.signatures";
/// The plan `so` writes next to the lists (never committed).
pub const PLAN: &str = "layout-bins.tsv";
/// The mode every program runs (start-up): its sections' members are linked by every program.
pub const STARTUP_MODE: &str = "true";
/// The prefix of a dynamic trace's mode in libc.so.6's signatures ([`dyn_mode`]).
pub const DYN_PREFIX: &str = "dyn-";
/// The start-up modes, static and dynamic ([`STARTUP_MODE`] and its [`dyn_mode`]): the modes with exact start-up
/// fault rows (`TRUE_BOUND`, `DYN_TRUE_BOUND`). Their groups claim bins first ([`plan`], D-X.274).
pub const STARTUP_MODES: [&str; 2] = [STARTUP_MODE, "dyn-true"];

/// The mode of the dynamic trace of `page_faults` mode `mode` in libc.so.6's signatures.
pub fn dyn_mode(mode: &str) -> String {
    format!("{DYN_PREFIX}{mode}")
}

/// The start-up modes ([`STARTUP_MODES`]) of signature `sig`.
fn startup_of(sig: &BTreeSet<String>) -> BTreeSet<String> {
    sig.iter().filter(|m| STARTUP_MODES.contains(&m.as_str())).cloned().collect()
}

/// One grouped section: its name in the archive, bytes, alignment, list position and signature.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub name: String,
    pub bytes: u64,
    pub align: u64,
    pub pos: usize,
    pub sig: BTreeSet<String>,
}

/// One cold section a bin's gap may take: name, bytes, alignment.
#[derive(Clone, Debug, PartialEq)]
pub struct Cold {
    pub name: String,
    pub bytes: u64,
    pub align: u64,
}

/// One bin: its members (indices into the items, list order) and fillers (indices into the cold pool,
/// in placement order), the members' extent, the end after the fillers, the modes that touch it, and
/// whether what follows it (the next bin, or after the last one the program's text, [`GROUP_END`]) starts
/// on a boundary (a gap to fill; every bin of a plan has one since LAYOUT-WINDOW-BINS-5).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Bin {
    pub members: Vec<usize>,
    pub fillers: Vec<usize>,
    pub used: u64,
    pub end: u64,
    pub modes: BTreeSet<String>,
    pub gap: bool,
    /// Where the fillers must end: the next boundary (less [`HEAD_ROOM`] for the head bin); 0 without a gap.
    pub limit: u64,
}

impl Bin {
    /// The windows the bin's members span from a [`BIN`] boundary (at least one).
    pub fn windows(&self) -> u64 {
        self.used.div_ceil(BIN).max(1)
    }

    /// The bytes from the end to [`Bin::limit`] that no filler took (none without a gap).
    pub fn residual(&self) -> u64 {
        if self.gap { self.limit.saturating_sub(self.end) } else { 0 }
    }
}

/// A plan: the bins in link order.
#[derive(Debug, PartialEq)]
pub struct Plan {
    pub bins: Vec<Bin>,
}

/// Where a section of `bytes` and `align` ends when laid out from offset `off`.
fn place(off: u64, bytes: u64, align: u64) -> u64 {
    off.next_multiple_of(align.max(1)) + bytes
}

/// The extent of `idx` (indices into `items`) laid out in list order from a [`BIN`] boundary.
fn extent(items: &[Item], idx: &[usize]) -> u64 {
    let mut v = idx.to_vec();
    v.sort_by_key(|&i| (items[i].pos, i));
    v.iter().fold(0, |off, &i| place(off, items[i].bytes, items[i].align))
}

/// One section's place under an applied plan ([`Plan::placements`]).
#[derive(Clone, Debug, PartialEq)]
pub struct Placement {
    pub bin: usize,
    pub filler: bool,
    /// Index into the items (a member) or the cold pool (a filler).
    pub index: usize,
    /// The list position (a member; past the previous place where the head bin is not in list order, [`head_order`]) or the
    /// filler's order in its bin.
    pub place: usize,
    /// The alignment to give the section, 0 to keep its own.
    pub align: u64,
}

/// Whether the head bin (the start-up bin, first in the group) starts on a [`BIN`] boundary too
/// (variant i of plan/layout-budget-rethink.md section 3). No: a static program's first text fault maps
/// the 64 KiB from the start of its executable segment, which the group follows by a few bytes (crt1,
/// `.init`, the PLTs), so the head bin is in that first window as long as it fits; anchoring it at the
/// next boundary would put it half in that window and half in the next.
pub const HEAD_ANCHOR: bool = false;

/// The bytes the head bin leaves free in its window when it is not anchored ([`HEAD_ANCHOR`]): room for
/// what a program links ahead of the group (the static probe: 64 bytes), so the head bin and its fillers
/// end inside the first window and the next bin's boundary is the one after it. A program with more
/// ahead of the group (its own `.text.startup`) may see the head bin in two windows: a count fixed by
/// that program and the start file, not by the bins' contents.
pub const HEAD_ROOM: u64 = if HEAD_ANCHOR { 0 } else { 0x400 };

/// The bytes bin `n` may hold: [`BIN`], less [`HEAD_ROOM`] for the head bin.
fn capacity(n: usize) -> u64 {
    if n == 0 { BIN - HEAD_ROOM } else { BIN }
}

/// The highest bin number a section name can carry ([`section`]: two digits).
pub const MAX_BINS: usize = 100;

/// The name of function `f`'s section placed in `bin` (member or filler) at `place`:
/// `.text.sorted.h9<bin, 2 digits><0 member | 1 filler><place, 5 digits>.<f>`. GNU ld's
/// `SORT(.text.sorted.*)` orders them by bin, members before fillers, then by place; the leading 9
/// sorts every bin after a five-digit list position.
pub fn section(bin: usize, filler: bool, place: usize, f: &str) -> String {
    format!(".text.sorted.h9{bin:02}{}{place:05}.{f}", u8::from(filler))
}

/// The empty, [`BIN`]-aligned section libc.a's static anchor (`csys/src/machine/entry.S`) carries to end the
/// group (LAYOUT-WINDOW-BINS-5): its name sorts after every [`section`] name (`z` after any digit), so GNU
/// ld places it after the last bin and starts the program's own `.text` on the next window boundary.
pub const GROUP_END: &str = ".text.sorted.h9z.niji_group_end";

/// The suffix of a phase mode's warm-up mode in the signatures (LAYOUT-WINDOW-BINS-4). A **phase mode** of
/// `page_faults.c` (one that prints `f1 - f0`) counts only the faults of its measured phase, after its
/// warm-up; `tools/hottext/regen.sh` writes the names the warm-up runs (up to the first `getrusage`, the
/// `fault_count()` at f0) as the mode `<mode>.pre`. Every window a warm-up section is in has faulted before the
/// phase starts, so the phase's own sections cost nothing there.
pub const WARM_UP: &str = ".pre";

/// Mode `m`'s warm-up mode.
fn warm_up(m: &str) -> String {
    format!("{m}{WARM_UP}")
}

/// The counted modes of signature `sig`: the modes whose fault count a section of it is in. A warm-up mode
/// counts nothing, and a phase mode whose warm-up runs the section too does not count it.
pub fn counted(sig: &BTreeSet<String>) -> BTreeSet<String> {
    sig.iter().filter(|m| !m.ends_with(WARM_UP) && !sig.contains(&warm_up(m))).cloned().collect()
}

/// The counted modes of `sig` that a bin whose sections run `modes` would newly charge: those that run
/// nothing there yet. A bin its warm-up runs in charges a phase mode nothing, and needs no test of its own
/// here: the warm-up is a prefix of the mode's trace, so every signature holding `<m>.pre` holds `m`.
fn added(sig: &BTreeSet<String>, modes: &BTreeSet<String>) -> usize {
    sig.difference(modes).count()
}

/// STARTUP-ALIGN-16 (D-4.33 as amended by the owner's ruling of 2026-12-10, #9954: "The point is to avoid
/// page faults and keep to memory alignment, not to use memory unnecessarily"): the alignment a grouped
/// member keeps when it is start-up text ([`startup_only`]) and holds no exported entry. 16 bytes is the
/// compilers' own alignment of loop heads inside a function, so no code in such a section asks for more;
/// what the 64-byte entry alignment bought there was padding in the start-up windows (5.8 KB in the release
/// layout's bins 0 and 2). Exported entries and the hot library paths keep their 64.
pub const STARTUP_ALIGN: u64 = 16;

/// Whether a member of signature `sig` is start-up text: some mode counts it and no measured phase (`phases`: the modes
/// with a warm-up) does. A member a measured phase counts is a hot library path and keeps its alignment.
pub fn startup_only(sig: &BTreeSet<String>, phases: &BTreeSet<String>) -> bool {
    let c = counted(sig);
    !c.is_empty() && c.is_disjoint(phases)
}

/// STARTUP-ALIGN-16: lowers to [`STARTUP_ALIGN`] the alignment of every item that is start-up text
/// ([`startup_only`]) and that `lowerable` allows (the caller's knowledge of the object: no exported entry in
/// the section, and a compiler, not hand-written assembly, chose its alignment). Before the plan, so the
/// planner packs the bins with the alignments the link will see. Returns the indices lowered.
pub fn lower_startup(items: &mut [Item], lowerable: impl Fn(usize) -> bool) -> BTreeSet<usize> {
    let ph = phases(items);
    let mut out = BTreeSet::new();
    for (i, it) in items.iter_mut().enumerate() {
        if it.align > STARTUP_ALIGN && startup_only(&it.sig, &ph) && lowerable(i) {
            it.align = STARTUP_ALIGN;
            out.insert(i);
        }
    }
    out
}

/// The phase modes of `items`: the modes whose warm-up ([`WARM_UP`]) some signature holds.
fn phases(items: &[Item]) -> BTreeSet<String> {
    items.iter().flat_map(|it| it.sig.iter()).filter_map(|m| m.strip_suffix(WARM_UP)).map(String::from).collect()
}

/// HEAP-ADDRESS-SPACE-6: whether a group of counted signature `sig` may join the head bin. Not when only
/// measured phases count it (its sections first run inside a zero-fault measurement): the head bin is not
/// anchored ([`HEAD_ANCHOR`]), so a program with more than [`HEAD_ROOM`] ahead of the group puts the
/// head bin's tail, where such late sections sort, alone in a second window that nothing faulted before
/// the phase (`page_faults` rebind with a 0x800 pad: 1 fault). A later bin starts on a boundary, so the
/// warm-up's fault there covers them whatever precedes the group.
fn head_may_take(sig: &BTreeSet<String>, phases: &BTreeSet<String>) -> bool {
    sig.is_empty() || !sig.is_subset(phases)
}

/// The extent of `idx` laid out in the given order from a [`BIN`] boundary ([`extent`] lays out in list order).
fn ordered_extent(items: &[Item], idx: &[usize]) -> u64 {
    idx.iter().fold(0, |off, &i| place(off, items[i].bytes, items[i].align))
}

/// The phase modes (of `phases`) that bin `b`'s members, in their link order, leave exposed: a member
/// with bytes that the mode counts is linked after the last member with bytes its warm-up runs. Only the
/// head bin can show it in the program ([`head_order`]); for another bin it is harmless.
fn exposed(items: &[Item], b: &Bin, phases: &BTreeSet<String>) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for m in phases {
        let pre = warm_up(m);
        let ran = |i: usize| items[i].bytes > 0 && items[i].sig.contains(m.as_str());
        if b.members.iter().rev().copied().find(|&i| ran(i) || (items[i].bytes > 0 && items[i].sig.contains(&pre))).is_some_and(|i| !items[i].sig.contains(&pre)) {
            out.insert(m.clone());
        }
    }
    out
}

/// LAYOUT-HEAD-BIN-TAIL: the head bin's link order, when list order leaves a phase mode exposed. The head
/// bin is the one bin not on a window boundary ([`HEAD_ANCHOR`]): with more than [`HEAD_ROOM`] ahead of the
/// group, a suffix of it lies in a second window, whose first byte can be anywhere in the bin. A phase
/// mode's measured phase takes no fault there only if a section its warm-up runs is linked at or after its
/// own last section in the bin ([`exposed`]). List order (first touch) puts the measured phases' own
/// sections last, so whether that held depended on which warm-up function happened to sort after them
/// (PRINTF-NO-HEAP-3: with printf's `pair_s` inlined, the strings phase faulted on `resolve_fold_slow` at
/// a 0x2000 text pad). The **cover** is the last member with bytes that the warm-up of every phase mode
/// the bin counts runs; every member after it that some phase mode counts is linked just ahead of it, in
/// list order, so the cover is linked after all of them. The cover stays where it is otherwise: moving it
/// to the end instead would stretch every mode that runs it (start-up, when the cover is a start-up
/// function) over the whole bin. The bins, their modes and the planned windows stay. None when nothing is
/// exposed (list order stays), when no member is a cover, or when the order's places would not fit the
/// five digits of [`section`] or its alignment padding would overfill the bin.
fn head_order(items: &[Item], b: &Bin, phases: &BTreeSet<String>) -> Option<Vec<usize>> {
    if exposed(items, b, phases).is_empty() {
        return None;
    }
    let need: BTreeSet<String> = phases.iter().filter(|m| b.members.iter().any(|&i| counted(&items[i].sig).contains(*m))).map(|m| warm_up(m)).collect();
    let top = b.members.iter().map(|&i| items[i].pos).max()?;
    if top + b.members.len() >= MAX_PLACE {
        return None;
    }
    let at = b.members.iter().rposition(|&i| items[i].bytes > 0 && need.is_subset(&items[i].sig))?;
    let measured = |i: usize| !counted(&items[i].sig).is_disjoint(phases);
    let (moved, rest): (Vec<usize>, Vec<usize>) = b.members[at + 1..].iter().partition(|&&i| measured(i));
    let order: Vec<usize> = [&b.members[..at], &moved, &[b.members[at]], &rest].concat();
    (ordered_extent(items, &order) <= capacity(0)).then_some(order)
}

/// One past the highest place [`section`] can name (five digits).
const MAX_PLACE: usize = 100_000;

/// Whether bin `n` can take the sections `rest` besides its members.
fn fits(items: &[Item], b: &Bin, n: usize, rest: &[usize]) -> bool {
    extent(items, &[b.members.as_slice(), rest].concat()) <= capacity(n)
}

/// Moves `rest` into bin `b`, whose modes then include every mode of their signatures (warm-ups too).
fn join(items: &[Item], b: &mut Bin, rest: &mut Vec<usize>) {
    for &i in rest.iter() {
        b.modes.extend(items[i].sig.iter().cloned());
    }
    b.members.append(rest);
}

/// Whether a group of counted signature `sig` takes the head bin on a tie: not when it counts a phase mode
/// (one of `phases`, a mode with a warm-up). The head bin is the one bin that does not start on a window
/// boundary ([`HEAD_ANCHOR`]): text a program or its start file links ahead of the group beyond
/// [`HEAD_ROOM`] pushes a suffix of the head bin into a window of its own, and the next bin moves to the
/// boundary after it. A section of that suffix the warm-up runs faults the window before the phase; a
/// section only the measured phase runs, with no warm-up section after it in the bin, is the phase's first
/// touch there: one fault the plan does not show (CRT-START-FILES-2: a start file padded by 0x800 bytes,
/// rebind 1 fault from its 6 measured-only sections at the end of the head bin). In any later bin the
/// warm-up's windows stay the phase's, so such a group goes to a later bin that charges it no more modes
/// than the head bin; the plan's cost per mode is the same either way. A group only measured phases count
/// never gets that far ([`head_may_take`]); this tie-break covers the groups other modes count too.
fn head_takes(sig: &BTreeSet<String>, phases: &BTreeSet<String>) -> bool {
    sig.is_disjoint(phases)
}

/// Places the group `rest` of counted signature `sig`. When no existing bin holds it whole, or the best one would
/// add a window to a mode of `sig`, it is first spread across the bins that already count every mode of `sig`
/// ([`spread`]), so the group adds no window to any mode. Otherwise it goes whole into the existing bin it
/// charges the fewest start-up modes ([`STARTUP_MODES`]), then the fewest modes (the first such; a later bin
/// before the head bin unless `tie`, [`head_takes`]), or else into fresh bins, the longest prefix (list order)
/// that fits each. The head bin only when `head` ([`head_may_take`]).
fn put(items: &[Item], bins: &mut Vec<Bin>, sig: &BTreeSet<String>, head: bool, tie: bool, mut rest: Vec<usize>) {
    let startup = startup_of(sig);
    while !rest.is_empty() {
        let best = bins
            .iter()
            .enumerate()
            .filter(|(n, b)| (head || *n > 0) && fits(items, b, *n, &rest))
            .min_by_key(|(n, b)| (added(&startup, &b.modes), added(sig, &b.modes), !tie && *n == 0, *n))
            .map(|(n, _)| n);
        if best.is_none_or(|n| added(sig, &bins[n].modes) > 0) && spread(items, bins, sig, head, &mut rest) {
            return;
        }
        if let Some(n) = best {
            join(items, &mut bins[n], &mut rest);
            return;
        }
        let mut off = 0;
        let mut take = 0;
        let cap = capacity(bins.len());
        while take < rest.len() {
            let next = place(off, items[rest[take]].bytes, items[rest[take]].align);
            if next > cap && take > 0 {
                break;
            }
            off = next;
            take += 1;
        }
        let mut b = Bin::default();
        join(items, &mut b, &mut rest.drain(..take).collect());
        bins.push(b);
    }
}

/// Places the whole of `rest` across bins that already count every mode of `sig` (each takes the longest prefix, in
/// list order, that fits), so a group no single such bin holds adds no window to any mode. All or nothing: `false`
/// (nothing moved) when those bins together cannot hold it, or one of them holds it whole (the caller's fit).
fn spread(items: &[Item], bins: &mut [Bin], sig: &BTreeSet<String>, head: bool, rest: &mut Vec<usize>) -> bool {
    let mut parts: Vec<(usize, usize)> = Vec::new();
    let mut at = 0;
    for (n, b) in bins.iter().enumerate() {
        if (n == 0 && !head) || added(sig, &b.modes) > 0 {
            continue;
        }
        let k = (1..=rest.len() - at).rev().find(|&k| fits(items, b, n, &rest[at..at + k])).unwrap_or(0);
        if k > 0 {
            parts.push((n, k));
            at += k;
        }
        if at == rest.len() {
            break;
        }
    }
    if at != rest.len() || parts.len() < 2 {
        return false;
    }
    for (n, k) in parts {
        let mut part: Vec<usize> = rest.drain(..k).collect();
        join(items, &mut bins[n], &mut part);
    }
    true
}

/// What a program links of the laid-out image, which orders each bin's members ([`plan`]).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Take {
    /// Every section (libc.so.6): members in list order.
    All,
    /// Only the sections its references reach (the split libc.a, D-X.242). A bin's boundary alignment rides on its
    /// first member, so the members a traced mode runs go first: the aligned one is then in the probe's link.
    Reached,
}

/// The window-bin plan of `items` with fillers from `cold` (see the module comment), members ordered for `take`. Groups are the
/// sections of one counted signature ([`counted`], LAYOUT-WINDOW-BINS-4): a warm-up section no counted
/// mode measures waits with the unmeasured ones, and a measured phase's sections stay one group whatever
/// other warm-ups run them.
///
/// Start-up first claim (D-X.274): the groups a start-up mode counts ([`STARTUP_MODES`]) are placed before every
/// other group, widest first, and each prefers the bins its start-up modes already touch ([`put`]). Room a
/// later-use group could take is then never the reason a start-up group opens or joins a bin its modes would
/// not otherwise touch, so code-size changes outside start-up text cannot move start-up text ([`Plan::claim_breaches`]).
/// The rest follow, widest first.
pub fn plan(items: &[Item], cold: &[Cold], take: Take) -> Plan {
    let mut groups: BTreeMap<BTreeSet<String>, Vec<usize>> = BTreeMap::new();
    for (i, it) in items.iter().enumerate() {
        groups.entry(counted(&it.sig)).or_default().push(i);
    }
    let mut order: Vec<(BTreeSet<String>, Vec<usize>)> = groups
        .into_iter()
        .map(|(s, mut v)| {
            v.sort_by_key(|&i| (items[i].pos, i));
            (s, v)
        })
        .collect();
    order.sort_by_key(|(s, v)| (startup_of(s).is_empty(), Reverse(s.len()), items[v[0]].pos));
    let phases = phases(items);
    let mut bins: Vec<Bin> = Vec::new();
    for (sig, rest) in order {
        let (head, tie) = (head_may_take(&sig, &phases), head_takes(&sig, &phases));
        put(items, &mut bins, &sig, head, tie, rest);
    }
    for b in &mut bins {
        b.members.sort_by_key(|&i| (take == Take::Reached && items[i].sig.is_empty(), items[i].pos, i));
        b.used = extent(items, &b.members);
        b.end = b.used;
    }
    if let Some(b) = bins.first_mut()
        && let Some(order) = head_order(items, b, &phases) {
            b.members = order;
            b.used = ordered_extent(items, &b.members);
            b.end = b.used;
        }
    // Fillers: best fit, largest first, into every gap, the last bin's included: the start file aligns
    // what follows the group to the next boundary ([`GROUP_END`]), so that gap is padding unless filled.
    let mut pool: Vec<usize> = (0..cold.len()).filter(|&c| cold[c].bytes > 0 && cold[c].align <= BIN).collect();
    pool.sort_by(|&a, &b| cold[b].bytes.cmp(&cold[a].bytes).then_with(|| cold[a].name.cmp(&cold[b].name)));
    let mut taken = vec![false; cold.len()];
    for (n, b) in bins.iter_mut().enumerate() {
        b.gap = true;
        let limit = b.used.max(1).next_multiple_of(BIN) - (BIN - capacity(n));
        b.limit = limit;
        while let Some(&c) = pool.iter().find(|&&c| !taken[c] && place(b.end, cold[c].bytes, cold[c].align) <= limit) {
            taken[c] = true;
            b.end = place(b.end, cold[c].bytes, cold[c].align);
            b.fillers.push(c);
        }
    }
    Plan { bins }
}

impl Plan {
    /// Mode -> the windows it is charged under the plan: each bin it touches counts its windows, except,
    /// for a phase mode, a bin its warm-up touches too ([`WARM_UP`]: those faulted before the phase).
    /// Warm-up modes are not listed.
    pub fn windows(&self) -> BTreeMap<String, u64> {
        let mut out = BTreeMap::new();
        for b in &self.bins {
            for m in b.modes.iter().filter(|m| !m.ends_with(WARM_UP)) {
                let w = if b.modes.contains(&warm_up(m)) { 0 } else { b.windows() };
                *out.entry(m.clone()).or_insert(0) += w;
            }
        }
        out
    }

    /// Where the plan puts each section, in link order: (bin, member or filler, index into the items or
    /// the cold pool, place in the bin, alignment to set or 0 to keep its own). The place is the list
    /// position for a member and the filler's order for a filler, so [`section`] names sort into
    /// exactly this order. The first member with bytes of every bin that follows a gap (and of the head
    /// bin when `anchor`) is aligned to [`BIN`]: that bin then starts on a boundary wherever the
    /// program puts the group, so no byte outside it moves its windows. A member [`lower_startup`] lowered
    /// (`lowered`) is given [`STARTUP_ALIGN`] unless it starts a bin.
    pub fn placements(&self, items: &[Item], anchor: bool, lowered: &BTreeSet<usize>) -> Vec<Placement> {
        let mut out = Vec::new();
        for (n, b) in self.bins.iter().enumerate() {
            let aligned = if n == 0 { anchor } else { self.bins[n - 1].gap };
            let head = if aligned { b.members.iter().copied().find(|&i| items[i].bytes > 0) } else { None };
            let mut last: Option<(usize, usize)> = None;
            for &i in &b.members {
                let align = if Some(i) == head && items[i].align < BIN {
                    BIN
                } else if lowered.contains(&i) {
                    STARTUP_ALIGN
                } else {
                    0
                };
                // The list position, or one past the previous place where the head bin's order is not list
                // order ([`head_order`]); a repeated position after an unmoved one keeps it, as before.
                let place = match last {
                    Some((p, q)) if items[i].pos < p || (items[i].pos == p && p != q) => p + 1,
                    _ => items[i].pos,
                };
                last = Some((place, items[i].pos));
                out.push(Placement { bin: n, filler: false, index: i, place, align });
            }
            for (k, &c) in b.fillers.iter().enumerate() {
                out.push(Placement { bin: n, filler: true, index: c, place: k, align: 0 });
            }
        }
        out
    }

    /// Mode -> a lower bound of its windows over the group: the bytes of its sections over [`BIN`],
    /// rounded up (alignment padding left out, so it never exceeds the optimum). A phase mode's bound is
    /// 0: its phase's sections may all share windows its warm-up faulted.
    pub fn bound(items: &[Item]) -> BTreeMap<String, u64> {
        let mut bytes: BTreeMap<String, u64> = BTreeMap::new();
        for it in items {
            for m in it.sig.iter().filter(|m| !m.ends_with(WARM_UP)) {
                *bytes.entry(m.clone()).or_insert(0) += it.bytes;
            }
        }
        let phase: BTreeSet<&str> = items.iter().flat_map(|it| it.sig.iter()).filter_map(|m| m.strip_suffix(WARM_UP)).collect();
        bytes.into_iter().map(|(m, b)| (m.clone(), if phase.contains(m.as_str()) { 0 } else { b.div_ceil(BIN) })).collect()
    }

    /// The plan as `layout-bins.tsv`: `<bin> TAB <section> TAB <bytes> TAB <signature>`, members then
    /// fillers per bin (signature `-` for a member no counted mode runs, `cold` for a filler).
    pub fn tsv(&self, items: &[Item], cold: &[Cold]) -> String {
        let mut out = String::from(
            "# Written by cargo xtask so (LAYOUT-WINDOW-BINS, D-X.103): the window-bin plan of the hot group, as applied.\n\
             # <bin> TAB <section> TAB <bytes> TAB <signature: page_faults modes, comma-separated; - none; cold = a filler>\n",
        );
        for (n, b) in self.bins.iter().enumerate() {
            for &i in &b.members {
                let sig = if items[i].sig.is_empty() { "-".to_string() } else { items[i].sig.iter().cloned().collect::<Vec<_>>().join(",") };
                let _ = writeln!(out, "{n}\t{}\t{}\t{sig}", items[i].name, items[i].bytes);
            }
            for &c in &b.fillers {
                let _ = writeln!(out, "{n}\t{}\t{}\tcold", cold[c].name, cold[c].bytes);
            }
        }
        out
    }

    /// The summary `so` prints: one line per bin, then one per mode (planned windows and the bound).
    pub fn summary(&self, items: &[Item], cold: &[Cold]) -> Vec<String> {
        let mut out = Vec::new();
        let (mut fill, mut residual) = (0, 0);
        for (n, b) in self.bins.iter().enumerate() {
            let filled: u64 = b.fillers.iter().map(|&c| cold[c].bytes).sum();
            fill += filled;
            residual += b.residual();
            out.push(format!(
                "so: window bin {n}: {} sections, {} bytes ({} windows), {} fillers {filled} bytes, residual {} bytes, modes {}",
                b.members.len(),
                b.used,
                b.windows(),
                b.fillers.len(),
                b.residual(),
                b.modes.iter().cloned().collect::<Vec<_>>().join(",")
            ));
        }
        let bound = Plan::bound(items);
        let planned = self.windows();
        let text: Vec<String> = planned.iter().map(|(m, w)| format!("{m} {w}/{}", bound.get(m).copied().unwrap_or(0))).collect();
        out.push(format!(
            "so: window bins (applied): {} bins, {} sections, fillers {fill} bytes, residual {residual} bytes; windows/bound per mode: {}",
            self.bins.len(),
            items.len(),
            text.join(" ")
        ));
        if let Some(b) = self.bins.first() {
            // The cover ([`head_order`]): the first member linked after one of a later list position.
            let cover = b.members.windows(2).find(|w| items[w[1]].pos < items[w[0]].pos).map(|w| w[1]);
            let order = cover.map_or("list order".to_string(), |c| {
                let ahead = b.members.iter().take_while(|&&i| i != c).filter(|&&i| items[i].pos > items[c].pos).count();
                format!("{ahead} measured-phase sections linked ahead of {}", items[c].name)
            });
            let breaches = self.claim_breaches(items);
            out.push(if breaches.is_empty() { "so: start-up first claim: held".to_string() } else { format!("so: start-up first claim: BREACHED: {}", breaches.join("; ")) });
            let left = self.head_exposed(items);
            out.push(format!(
                "so: head bin order: {order}; phase modes exposed: {}",
                if left.is_empty() { "none".to_string() } else { left.into_iter().collect::<Vec<_>>().join(",") }
            ));
        }
        out
    }

    /// D-X.274, the start-up first claim checked on the plan: for each group of a bin (its members of one counted
    /// signature) and each start-up mode `m` of the group that no other member of the bin counts, an earlier bin
    /// that `m` touches with room for the group beside that bin's start-up members (room a later-use member
    /// took counts as free: start-up groups claim first). Such a group costs `m` a window an earlier bin had
    /// room to save. One line per breach: group, bins, mode.
    pub fn claim_breaches(&self, items: &[Item]) -> Vec<String> {
        let ph = phases(items);
        let counts = |i: usize, m: &str| counted(&items[i].sig).contains(m);
        let mut out = Vec::new();
        for (n, b) in self.bins.iter().enumerate().skip(1) {
            let mut groups: BTreeMap<BTreeSet<String>, Vec<usize>> = BTreeMap::new();
            for &i in &b.members {
                groups.entry(counted(&items[i].sig)).or_default().push(i);
            }
            for (sig, g) in &groups {
                for m in startup_of(sig) {
                    if b.members.iter().any(|&i| !g.contains(&i) && counts(i, &m)) {
                        continue;
                    }
                    let room = (0..n).find(|&k| {
                        let earlier = &self.bins[k];
                        let claimed: Vec<usize> = earlier.members.iter().copied().filter(|&i| !startup_of(&counted(&items[i].sig)).is_empty()).collect();
                        (k > 0 || head_may_take(sig, &ph)) && earlier.members.iter().any(|&i| counts(i, &m)) && extent(items, &[claimed.as_slice(), g].concat()) <= capacity(k)
                    });
                    if let Some(k) = room {
                        let first = g.iter().map(|&i| items[i].name.as_str()).next().unwrap_or("-");
                        let modes = sig.iter().cloned().collect::<Vec<_>>().join(",");
                        out.push(format!("group {modes} ({} sections from {first}) in bin {n}, the only {m} text there; bin {k} has room for it", g.len()));
                    }
                }
            }
        }
        out
    }

    /// LAYOUT-HEAD-BIN-TAIL: the phase modes a section of the head bin, in link order, leaves exposed: one
    /// the mode counts lies after the last section its warm-up runs, so a text pad ahead of the group that
    /// puts it alone in a second window costs the measured phase a fault ([`head_order`]). Empty when every
    /// phase mode is covered.
    pub fn head_exposed(&self, items: &[Item]) -> BTreeSet<String> {
        self.bins.first().map_or_else(BTreeSet::new, |b| exposed(items, b, &phases(items)))
    }
}

/// The lines of [`SIGNATURES`]: `<key> TAB <modes>` (comma-separated, `-` for none); `#` comments and blank
/// lines skipped. Errors name the line.
pub fn parse_signatures(text: &str) -> Result<BTreeMap<String, BTreeSet<String>>, String> {
    let mut out = BTreeMap::new();
    for (n, l) in text.lines().enumerate() {
        if l.trim().is_empty() || l.starts_with('#') {
            continue;
        }
        let bad = || format!("{SIGNATURES} line {}: {l:?}: want <key>\\t<modes, comma-separated, or ->", n + 1);
        let [k, m] = l.split('\t').collect::<Vec<_>>()[..] else { return Err(bad()) };
        if k.is_empty() || m.is_empty() {
            return Err(bad());
        }
        let modes: BTreeSet<String> = if m == "-" { BTreeSet::new() } else { m.split(',').map(str::to_string).collect() };
        if modes.iter().any(|x| x.is_empty() || x == "-") {
            return Err(bad());
        }
        out.insert(k.to_string(), modes);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::{parse_signatures, plan, Cold, Item, Plan, Take, BIN, GROUP_END, HEAD_ROOM, section, MAX_BINS};
    use std::collections::BTreeSet;

    fn item(name: &str, bytes: u64, align: u64, pos: usize, sig: &[&str]) -> Item {
        Item { name: name.into(), bytes, align, pos, sig: sig.iter().map(|s| s.to_string()).collect() }
    }

    fn cold(name: &str, bytes: u64, align: u64) -> Cold {
        Cold { name: name.into(), bytes, align }
    }

    fn names(p: &Plan, items: &[Item]) -> Vec<Vec<String>> {
        p.bins.iter().map(|b| b.members.iter().map(|&i| items[i].name.clone()).collect()).collect()
    }

    #[test]
    fn nested_signatures_share_a_bin() {
        // LAYOUT-WINDOW-BINS (no spec clause: build tooling, D-X.103): a section whose modes are inside a
        // bin's modes joins that bin (no mode touches another window), whatever the list order; a
        // disjoint signature that no longer fits goes to its own bin.
        let items = [
            item("a_only", 0x1000, 1, 0, &["a"]),
            item("all", 0x4000, 1, 1, &["a", "b", "true"]),
            item("b_only", 0x1000, 1, 2, &["b"]),
            item("c_big", 0xc000, 1, 3, &["c"]),
            item("c_more", 0x2000, 1, 4, &["c"]),
        ];
        let p = plan(&items, &[], Take::All);
        assert_eq!(names(&p, &items), [vec!["a_only", "all", "b_only"], vec!["c_big", "c_more"]]);
        let w = p.windows();
        assert_eq!((w["a"], w["b"], w["c"], w["true"]), (1, 1, 1, 1));
        assert_eq!(Plan::bound(&items)["c"], 1);
    }

    #[test]
    fn a_group_no_counting_bin_holds_whole_is_spread_over_them() {
        // LOCALE-FILES-TRUST-6 (no spec clause: build tooling): mode `t` is counted by bins 0 and 1, each with
        // 0x2000 bytes left; its two 0x1800-byte functions fit neither whole, and bin 2 (mode `q`) has room for
        // both. Placed there, `t` would count a third window; one function in each counted bin keeps it at two.
        let items = [
            item("a", 0xd000, 1, 0, &["t", "u", "v"]),
            item("b", 0xe000, 1, 1, &["t", "w"]),
            item("q", 0x8000, 1, 2, &["q"]),
            item("t1", 0x1800, 1, 3, &["t"]),
            item("t2", 0x1800, 1, 4, &["t"]),
        ];
        let p = plan(&items, &[], Take::All);
        assert_eq!(p.windows()["t"], 2, "{:?}", names(&p, &items));
        assert_eq!(names(&p, &items), [vec!["a", "t1"], vec!["b", "t2"], vec!["q"]]);
    }

    #[test]
    fn start_up_groups_claim_their_bins_before_later_use_groups() {
        // D-X.274 (no spec clause: build tooling): libc.so.6's dynamic start-up group (`d`, narrower than the
        // tool-only group `t`) joins bin 1, which `dyn-true` already touches, before `t` can take that room;
        // `t` then opens its own bin. Placed by width alone, `t` filled bin 1 first and `d` took a third
        // dyn-true window (TRUST-REPORT-7's head: a code-size change outside start-up text cost a fault).
        let items = [
            item("a", 0xf000, 1, 0, &["dyn-tool", "dyn-true", "locale", "tool", "true"]),
            item("b", 0x2000, 1, 1, &["dyn-tool", "dyn-true", "forkmt", "forkmt-parent"]),
            item("t", 0xd000, 1, 2, &["dyn-tool", "locale", "tool"]),
            item("d", 0x1800, 1, 3, &["dyn-tool", "dyn-true"]),
        ];
        let p = plan(&items, &[], Take::All);
        assert_eq!(names(&p, &items), [vec!["a"], vec!["b", "d"], vec!["t"]]);
        let w = p.windows();
        assert_eq!((w["dyn-true"], w["tool"], w["true"]), (2, 2, 1));
        assert!(p.claim_breaches(&items).is_empty(), "{:?}", p.claim_breaches(&items));
        assert!(p.summary(&items, &[]).iter().any(|l| l == "so: start-up first claim: held"));
        // The width-only order, as the planner had it: the check names the breach.
        let old = Plan { bins: vec![p.bins[0].clone(), bin(&items, &[1, 2]), bin(&items, &[3])] };
        assert_eq!(old.claim_breaches(&items), ["group dyn-tool,dyn-true (1 sections from d) in bin 2, the only dyn-true text there; bin 1 has room for it"]);
        assert_eq!(super::dyn_mode(super::STARTUP_MODE), super::STARTUP_MODES[1]);
    }

    #[test]
    fn a_start_up_group_prefers_a_bin_its_start_up_mode_touches() {
        // D-X.274 (no spec clause: build tooling): `g` adds one mode to bin 1 (dyn-true) and one to bin 2
        // (x); it joins bin 2, where dyn-true already is, so dyn-true keeps two windows, not three.
        let items = [
            item("a", 0xf000, 1, 0, &["dyn-true", "q", "r", "true"]),
            item("h", 0xf000, 1, 1, &["true", "x", "z"]),
            item("bb", 0x2000, 1, 2, &["dyn-true", "w"]),
            item("g", 0x1000, 1, 3, &["dyn-true", "x"]),
        ];
        let p = plan(&items, &[], Take::All);
        assert_eq!(names(&p, &items), [vec!["a"], vec!["h"], vec!["bb", "g"]]);
        assert_eq!(p.windows()["dyn-true"], 2);
    }

    fn bin(items: &[Item], members: &[usize]) -> super::Bin {
        let mut b = super::Bin { members: members.to_vec(), ..Default::default() };
        b.modes = members.iter().flat_map(|&i| items[i].sig.iter().cloned()).collect();
        b
    }

    #[test]
    fn no_plan_breaches_the_start_up_first_claim() {
        // D-X.274 (no spec clause: build tooling): over seeded random sections (sizes, alignments, signatures
        // of start-up, phase and later-use modes), no start-up group sits alone for its mode in a bin while an
        // earlier bin of that mode had room for it beside the start-up sections there.
        const MODES: [&str; 7] = ["true", "dyn-true", "dyn-tool", "tool", "locale", "fork", "fork.pre"];
        let mut x: u64 = 0x9e37_79b9_7f4a_7c15;
        let mut next = move |n: u64| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x % n
        };
        for round in 0..300 {
            let count = 2 + next(40) as usize;
            let items: Vec<Item> = (0..count)
                .map(|pos| {
                    let sig: Vec<&str> = MODES.iter().copied().filter(|_| next(3) == 0).collect();
                    let mut sig = sig;
                    if sig.contains(&"fork.pre") && !sig.contains(&"fork") {
                        sig.push("fork");
                    }
                    item(&format!("s{pos}"), 1 + next(0x6000), [1, 16, 64][next(3) as usize], pos, &sig)
                })
                .collect();
            let p = plan(&items, &[], Take::All);
            assert!(p.claim_breaches(&items).is_empty(), "round {round}: {:?}\n{:?}", p.claim_breaches(&items), names(&p, &items));
        }
    }

    #[test]
    fn a_group_splits_only_where_a_bin_is_full() {
        // LAYOUT-WINDOW-BINS (no spec clause: build tooling, D-X.103): three 0x6000-byte sections of one
        // signature take two bins (two, then one), not three; a later narrower group fills the second
        // bin's room instead of opening a third. Every mode then meets its lower bound.
        let items = [
            item("s0", 0x6000, 1, 0, &["a", "b"]),
            item("s1", 0x6000, 1, 1, &["a", "b"]),
            item("s2", 0x6000, 1, 2, &["a", "b"]),
            item("n0", 0x8000, 1, 3, &["a"]),
        ];
        let p = plan(&items, &[], Take::All);
        assert_eq!(names(&p, &items), [vec!["s0", "s1"], vec!["s2", "n0"]]);
        assert_eq!(p.windows(), Plan::bound(&items));
        assert_eq!(p.bins.iter().map(|b| b.used).collect::<Vec<_>>(), [0xc000, 0xe000]);
    }

    #[test]
    fn alignment_counts_in_a_bin() {
        // LAYOUT-WINDOW-BINS (no spec clause: build tooling, D-X.103): a bin's extent includes the
        // padding its members' alignments ask for, so a pair whose bytes fit but whose aligned extent
        // does not goes to two bins; the extent follows list order, not the order of the input.
        let items = [item("b", 0x7fff, 0x1000, 1, &["a"]), item("a", 0x8001, 1, 0, &["a"])];
        let p = plan(&items, &[], Take::All);
        assert_eq!(p.bins.len(), 2, "{:?}", p.bins);
        let fit = [item("b", 0x7fff, 0x1000, 1, &["a"]), item("a", 0x7000, 1, 0, &["a"])];
        let p = plan(&fit, &[], Take::All);
        assert_eq!(p.bins.len(), 1);
        assert_eq!(p.bins[0].used, 0x7000 + 0x7fff);
        assert_eq!(p.bins[0].members, [1, 0]);
    }

    #[test]
    fn fillers_take_the_gap_best_fit_and_never_twice() {
        // LAYOUT-WINDOW-BINS (no spec clause: build tooling, D-X.103): the gap to the next boundary is
        // filled largest-first with cold sections that fit (alignment included); a cold section fills
        // one gap only. The last bin fills its gap too (LAYOUT-WINDOW-BINS-5: the group ends on a boundary).
        let items = [item("x", 0xec00, 1, 0, &["a"]), item("y", 0xf800, 1, 1, &["b"]), item("z", 0x1100, 1, 2, &["c"])];
        let pool = [cold("big", 0x2000, 1), cold("m", 0x800, 1), cold("s", 0x680, 1), cold("t", 0x100, 0x100), cold("u", 0x80, 1), cold("z0", 0, 1)];
        let p = plan(&items, &pool, Take::All);
        assert_eq!(p.bins.len(), 3);
        assert_eq!(p.bins[0].fillers, [1, 2, 3]);
        assert_eq!(p.bins[0].end, BIN - HEAD_ROOM, "t aligned to 0x100 after m and s; the head bin leaves HEAD_ROOM");
        assert_eq!(p.bins[0].residual(), 0);
        assert_eq!(p.bins[1].fillers, [4], "m would fit bin 1 exactly but already fills bin 0");
        assert_eq!(p.bins[1].residual(), 0x800 - 0x80);
        assert_eq!((p.bins[2].fillers.as_slice(), p.bins[2].limit), (&[0][..], BIN), "big did not fit bins 0 and 1");
        let tsv = p.tsv(&items, &pool);
        assert!(tsv.contains("0\tm\t2048\tcold\n") && tsv.contains("2\tz\t4352\tc\n"), "{tsv}");
    }

    #[test]
    fn every_bin_fills_to_its_boundary_and_the_group_end_sorts_last() {
        // LAYOUT-WINDOW-BINS-5 (no spec clause: build tooling, D-X.103): sections no counted mode runs come
        // after the counted bins; every bin, theirs and the last included, has a gap to its boundary that
        // fillers take, because the start file's GROUP_END starts what follows the group on the next
        // boundary (a probe `main` after an unfilled last bin spanned two windows). GROUP_END sorts after
        // every bin section name, so GNU ld places it last.
        let items = [item("x", 0xf000, 1, 0, &["a"]), item("u0", 0x9000, 1, 1, &[]), item("u1", 0x9000, 1, 2, &[])];
        let pool = [cold("c", 0x800, 1), cold("d", 0x6000, 1)];
        let p = plan(&items, &pool, Take::All);
        assert_eq!(names(&p, &items), [vec!["x"], vec!["u0"], vec!["u1"]]);
        assert!(p.bins.iter().enumerate().all(|(n, b)| b.gap && b.limit == BIN - if n == 0 { HEAD_ROOM } else { 0 }), "{:?}", p.bins);
        let filled: Vec<&[usize]> = p.bins.iter().map(|b| b.fillers.as_slice()).collect();
        assert_eq!(filled, [&[0][..], &[1][..], &[][..]], "the trailing bins take fillers too");
        assert_eq!(p.bins[2].residual(), BIN - 0x9000);
        for s in [section(0, false, 0, "a"), section(MAX_BINS - 1, true, 99_999, "zzz"), ".text.sorted.h99999.zzz".to_string()] {
            assert!(GROUP_END > s.as_str(), "{GROUP_END} sorts before {s}");
        }
        assert!(GROUP_END.starts_with(".text.sorted."));
    }

    #[test]
    fn the_plan_does_not_depend_on_input_order() {
        // LAYOUT-WINDOW-BINS (no spec clause: build tooling, D-X.103): the plan is a function of the
        // sections (signature, list position, size), not of the order the archive lists them in.
        let items = [
            item("p0", 0x9000, 1, 0, &["a", "b", "true"]),
            item("p1", 0x9000, 1, 1, &["a"]),
            item("p2", 0x3000, 1, 2, &["b"]),
            item("p3", 0x5000, 1, 3, &[]),
            item("p4", 0x2000, 1, 4, &["a", "b", "true"]),
        ];
        let mut rev = items.to_vec();
        rev.reverse();
        let (a, b) = (plan(&items, &[], Take::All), plan(&rev, &[], Take::All));
        assert_eq!(names(&a, &items), names(&b, &rev));
        assert_eq!(names(&a, &items), [vec!["p0", "p2", "p4"], vec!["p1", "p3"]]);
    }

    #[test]
    fn placements_name_sections_in_link_order_and_align_each_bin_after_a_gap() {
        // LAYOUT-WINDOW-BINS slice 2 (no spec clause: build tooling, D-X.103): the names sort (as GNU ld's
        // SORT(.text.sorted.*) does) into bin order, members by list position, then the bin's fillers; the
        // first member with bytes of every bin after a gap asks for a 64 KiB start, the head bin's does not
        // (HEAD_ANCHOR); a bin no counted mode touches gets it too (LAYOUT-WINDOW-BINS-5: every bin has a gap).
        let items = [
            item("h0", 0, 1, 0, &["a", "b", "true"]),
            item("h1", 0x8000, 16, 1, &["a", "b", "true"]),
            item("a0", 0, 1, 2, &["a"]),
            item("a1", 0xa000, 64, 3, &["a"]),
            item("b0", 0xb000, 1, 4, &["b"]),
            item("u0", 0xf000, 1, 5, &[]),
        ];
        let pool = [cold("f0", 0x800, 1), cold("f1", 0x400, 1)];
        let p = plan(&items, &pool, Take::All);
        assert_eq!(names(&p, &items), [vec!["h0", "h1"], vec!["a0", "a1"], vec!["b0"], vec!["u0"]]);
        let pl = p.placements(&items, false, &BTreeSet::new());
        let named: Vec<String> = pl.iter().map(|x| section(x.bin, x.filler, x.place, if x.filler { &pool[x.index].name } else { &items[x.index].name })).collect();
        let mut sorted = named.clone();
        sorted.sort();
        assert_eq!(named, sorted, "the plan's order is the name order");
        assert_eq!(named[0], ".text.sorted.h900000000.h0");
        assert!(named.contains(&".text.sorted.h900100000.f0".to_string()) && named.contains(&".text.sorted.h900100001.f1".to_string()), "{named:?}");
        let aligned: Vec<(&str, u64)> = pl.iter().filter(|x| x.align > 0).map(|x| (items[x.index].name.as_str(), x.align)).collect();
        assert_eq!(aligned, [("a1", BIN), ("b0", BIN), ("u0", BIN)], "a zero-byte member never carries the alignment");
        assert!(p.placements(&items, true, &BTreeSet::new()).iter().any(|x| x.index == 1 && !x.filler && x.align == BIN), "an anchored head bin");
        assert!(p.bins.len() <= MAX_BINS);
        // D-X.242: a static link takes only the sections it reaches, so a bin's aligned first member is one a traced
        // mode runs, ahead of an earlier-listed member no mode runs (which a section-granular link may leave out);
        // an image linked whole (libc.so.6) keeps list order in the bin.
        let items = [item("h0", 0xe000, 1, 0, &["true"]), item("u1", 0x4000, 64, 1, &[]), item("a2", 0x8000, 64, 2, &["a"])];
        let whole = plan(&items, &[], Take::All);
        let bin = whole.bins.iter().find(|b| b.members.contains(&2)).expect("a2 in a bin");
        assert_eq!(bin.members, [1, 2], "{:?}", names(&whole, &items));
        let p = plan(&items, &[], Take::Reached);
        let bin = p.bins.iter().find(|b| b.members.contains(&2)).expect("a2 in a bin");
        assert_eq!(bin.members, [2, 1], "{:?}", names(&p, &items));
        let pl = p.placements(&items, false, &BTreeSet::new());
        let named: Vec<String> = pl.iter().map(|x| section(x.bin, x.filler, x.place, &items[x.index].name)).collect();
        let mut sorted = named.clone();
        sorted.sort();
        assert_eq!(named, sorted, "the moved member's name still sorts in link order");
        assert!(pl.iter().any(|x| x.index == 2 && x.align == BIN) && !pl.iter().any(|x| x.index == 1 && x.align > 0), "{named:?}");
    }

    #[test]
    fn startup_text_that_is_no_exported_entry_keeps_16_bytes() {
        // STARTUP-ALIGN-16 (no spec clause: build tooling, D-4.33 as amended 2026-12-10): a member only whole-process
        // modes count (start-up text) is lowered to 16 when the caller allows it (no exported entry); one a measured
        // phase counts (a hot library path), one the caller refuses (an exported entry) and one already at 16 keep
        // their alignment. The planner then packs with 16, and the placements give it, except to a bin's first member.
        let mut items = vec![
            item("s0", 0x40, 64, 0, &["true", "locale", "strings", "strings.pre"]),
            item("e0", 0x40, 64, 1, &["true", "locale", "strings", "strings.pre"]),
            item("p0", 0x40, 64, 2, &["strings"]),
            item("l0", 0x40, 64, 3, &["locale", "strings"]),
            item("s1", 0x30, 16, 4, &["true"]),
            item("s2", 0x41, 64, 5, &["tool"]),
            item("u0", 0x40, 64, 6, &[]),
        ];
        let lowered = super::lower_startup(&mut items, |i| i != 1);
        assert_eq!(lowered, BTreeSet::from([0, 5]), "only start-up text outside exported entries");
        assert_eq!(items.iter().map(|i| i.align).collect::<Vec<_>>(), [16, 64, 64, 64, 16, 16, 64]);
        let p = plan(&items, &[], Take::All);
        let pl = p.placements(&items, false, &lowered);
        let given: Vec<(&str, u64)> = pl.iter().filter(|x| x.align > 0).map(|x| (items[x.index].name.as_str(), x.align)).collect();
        assert!(given.contains(&("s0", super::STARTUP_ALIGN)) && given.contains(&("s2", super::STARTUP_ALIGN)), "{given:?}");
        assert!(!given.iter().any(|g| ["e0", "p0", "l0", "s1"].contains(&g.0) && g.1 == super::STARTUP_ALIGN), "the others keep their own (a bin start aside): {given:?}");
    }

    #[test]
    fn the_head_bin_leaves_room_for_what_precedes_the_group() {
        // LAYOUT-WINDOW-BINS slice 2 (no spec clause: build tooling, D-X.103): an unanchored head bin
        // holds at most BIN - HEAD_ROOM bytes, so it ends inside the first window of a program whose
        // start file and PLTs precede the group; a group that fits a later bin still fills that one whole.
        let items = [item("t0", BIN - HEAD_ROOM, 1, 0, &["true"]), item("t1", 0x10, 1, 1, &["true"]), item("x", BIN, 1, 2, &["a"])];
        let p = plan(&items, &[], Take::All);
        assert_eq!(names(&p, &items), [vec!["t0"], vec!["t1"], vec!["x"]]);
        assert_eq!(p.bins[0].limit, BIN - HEAD_ROOM);
    }

    #[test]
    fn a_section_a_measured_phase_counts_prefers_a_later_bin_on_a_tie() {
        // CRT-START-FILES-2 (no spec clause: build tooling, D-X.144): the head bin does not start on a
        // window boundary, so text ahead of the group beyond HEAD_ROOM pushes its tail into a window of its
        // own. Section `p`, which phase `s` and mode `c` count and which the head bin and bin 1 (where
        // `s.pre` runs `b`) would both take at no cost, goes to bin 1; `v` (`true` and `s`) and `q` (`e` and
        // `s`), which only the head bin takes at no cost, stay there: the tie-break never outweighs a mode
        // (no mode's windows change). LAYOUT-HEAD-BIN-TAIL (D-X.162): `q` would sort after every section the
        // `s` warm-up runs there, so `v` and `q` are linked ahead of `t` (which it runs). Read as whole-process traces (no
        // warm-ups), `s` is no phase mode and `p` takes the first bin, the head bin, in list order.
        let items = [
            item("t", 0x8000, 1, 0, &["true", "c", "e", "s", "s.pre"]),
            item("b", 0x9000, 1, 1, &["c", "d", "s", "s.pre"]),
            item("p", 0x100, 1, 2, &["c", "s"]),
            item("v", 0x100, 1, 3, &["true", "s"]),
            item("q", 0x100, 1, 4, &["e", "s"]),
        ];
        let p = plan(&items, &[], Take::All);
        assert_eq!(names(&p, &items), [vec!["v", "q", "t"], vec!["b", "p"]]);
        let w = p.windows();
        assert_eq!((w["s"], w["c"], w["d"], w["e"], w["true"]), (0, 2, 1, 1, 1), "{w:?}");
        let plain: Vec<Item> = items.iter().map(|it| Item { sig: it.sig.iter().filter(|m| !m.ends_with(".pre")).cloned().collect(), ..it.clone() }).collect();
        assert_eq!(names(&plan(&plain, &[], Take::All), &plain), [vec!["t", "p", "v", "q"], vec!["b"]]);
    }

    #[test]
    fn a_measured_phase_shares_its_warm_up_windows() {
        // LAYOUT-WINDOW-BINS-4 (no spec clause: build tooling, D-X.103): phase mode `s` counts only what
        // runs after its warm-up (`s.pre`). The warm-up's own section `r` is measured by no mode, so it
        // waits; the phase's section `p` joins a bin the warm-up runs in, and `s` is charged no window.
        // HEAP-ADDRESS-SPACE-6: not the head bin, though `p` fits there: only the phase counts `p`, and the
        // head bin's tail is alone in a second window when more than HEAD_ROOM precedes the group, so `p`
        // opens bin 1, where the warm-up's section `r` joins it. Read as whole-process traces (no `s.pre`),
        // `r` and `p` are one group of `s` that no longer fits the head bin: two windows for `s`.
        let items = [
            item("t", 0x8000, 1, 0, &["true", "a", "s", "s.pre"]),
            item("r", 0x7000, 1, 1, &["s", "s.pre"]),
            item("p", 0x2000, 1, 2, &["s"]),
            item("w", 0x6000, 1, 3, &["a"]),
        ];
        let p = plan(&items, &[], Take::All);
        assert_eq!(names(&p, &items), [vec!["t", "w"], vec!["r", "p"]]);
        let w = p.windows();
        assert_eq!((w["s"], w["a"], w["true"]), (0, 1, 1), "{w:?}");
        // A group a non-phase mode counts too still joins the head bin when it fits; `t`, which the `s`
        // warm-up runs, is then linked after it (LAYOUT-HEAD-BIN-TAIL, D-X.162).
        let mixed: Vec<Item> = items.iter().map(|it| if it.name == "p" { item("p", 0x2000, 1, 2, &["s", "a"]) } else { it.clone() }).collect();
        assert_eq!(names(&plan(&mixed, &[], Take::All), &mixed)[0], ["p", "t"]);
        assert!(!w.contains_key("s.pre"), "a warm-up mode is not charged");
        assert_eq!(Plan::bound(&items)["s"], 0);
        let plain: Vec<Item> = items.iter().map(|it| Item { sig: it.sig.iter().filter(|m| *m != "s.pre").cloned().collect(), ..it.clone() }).collect();
        let q = plan(&plain, &[], Take::All);
        assert_eq!(names(&q, &plain), [vec!["t", "w"], vec!["r", "p"]]);
        assert_eq!(q.windows()["s"], 2);
    }

    #[test]
    fn the_start_up_group_takes_the_head_bin_before_wider_groups() {
        // LAYOUT-WINDOW-BINS-4 (no spec clause: build tooling, D-X.103): with phase modes left out of the
        // start-up sections' counted modes, another group can be wider than start-up; start-up still
        // takes the head bin, so `true` stays in one window.
        let items = [item("w", 0x2000, 1, 0, &["a", "b"]), item("t", 0xf000, 1, 1, &["true"])];
        let p = plan(&items, &[], Take::All);
        assert_eq!(names(&p, &items), [vec!["t"], vec!["w"]]);
        assert_eq!(p.windows()["true"], 1);
    }

    #[test]
    fn a_phase_split_by_its_warm_up_is_one_group() {
        // LAYOUT-WINDOW-BINS-4 (no spec clause: build tooling, D-X.103): sections the phase of `f` runs
        // are one group whatever else runs them in a warm-up (`f2.pre`), so they share one fresh bin,
        // and a section of the warm-up only is charged to no mode.
        let items = [
            item("t", 0xf000, 1, 0, &["true", "f2", "f2.pre", "f", "f.pre"]),
            item("x", 0x6000, 1, 1, &["f", "f2", "f2.pre"]),
            item("g", 0x9000, 1, 2, &["g"]),
            item("y", 0x8000, 1, 3, &["f"]),
            item("r", 0x800, 1, 4, &["f2", "f2.pre"]),
        ];
        let p = plan(&items, &[], Take::All);
        assert_eq!(names(&p, &items), [vec!["t", "r"], vec!["x", "y"], vec!["g"]]);
        let w = p.windows();
        assert_eq!((w["f"], w["f2"], w["g"]), (1, 0, 1), "{w:?}");
        assert_eq!(super::counted(&items[4].sig), BTreeSet::new());
    }

    /// The (phase mode, split offset) pairs of `p`'s head bin, laid out in link order from offset 0, where a
    /// second window starting at the split holds bytes of a section the mode's phase counts and none of a
    /// section its warm-up runs: one fault the plan does not show. Every 16-byte split is tried.
    fn head_split_faults(p: &Plan, items: &[Item], phases: &[&str]) -> Vec<(String, u64)> {
        let mut spans = Vec::new();
        let mut off = 0_u64;
        for &i in &p.bins[0].members {
            off = off.next_multiple_of(items[i].align.max(1));
            spans.push((off, off + items[i].bytes, &items[i].sig));
            off += items[i].bytes;
        }
        let mut out = Vec::new();
        for m in phases {
            let pre = format!("{m}.pre");
            for x in (16..off).step_by(16) {
                let after = |want: &dyn Fn(&BTreeSet<String>) -> bool| spans.iter().any(|(_, end, sig)| *end > x && want(sig));
                if after(&|s| s.contains(*m) && !s.contains(&pre)) && !after(&|s| s.contains(&pre)) {
                    out.push((m.to_string(), x));
                }
            }
        }
        out
    }

    #[test]
    fn a_head_bin_split_costs_no_phase_a_fault_whatever_is_inlined() {
        // LAYOUT-HEAD-BIN-TAIL (no spec clause: build tooling, D-X.162), reduced from the release head bin
        // (PRINTF-NO-HEAP-3): the head bin is not on a window boundary, so text ahead of the group beyond
        // HEAD_ROOM puts a suffix of it in a second window, starting anywhere in the bin. `fold` (the
        // strings phase `s` and mktime phase `k` count it; their warm-ups do not run it) sorts after
        // `rusage`, which every warm-up runs. With `pair` (printf's, which the `s` warm-up runs) after it,
        // every split leaves a warm-up section in the second window. Inlining `pair` away (an ordinary
        // codegen change) must not leave `fold` alone there: the plan links `fold` ahead of `rusage`, the
        // last member both warm-ups run, and leaves `equal` (no phase counts it) where it was.
        let items = [
            item("start", 0xc000, 16, 0, &["true", "a", "k", "k.pre", "s", "s.pre"]),
            item("rusage", 0xc0, 16, 1, &["true", "a", "k", "k.pre", "s", "s.pre"]),
            item("fold", 0x3a0, 16, 2, &["a", "k", "s"]),
            item("pair", 0x90, 16, 3, &["a", "s", "s.pre"]),
            item("equal", 0x470, 16, 4, &["a", "k", "k.pre"]),
        ];
        let p = plan(&items, &[], Take::All);
        assert_eq!(names(&p, &items), [vec!["start", "rusage", "fold", "pair", "equal"]], "list order when no phase is exposed");
        assert!(p.head_exposed(&items).is_empty());
        assert_eq!(head_split_faults(&p, &items, &["s", "k"]), []);
        let inlined: Vec<Item> = items.iter().filter(|it| it.name != "pair").cloned().collect();
        let q = plan(&inlined, &[], Take::All);
        assert_eq!(head_split_faults(&q, &inlined, &["s", "k"]), [], "a split after `fold` faults the `s` phase");
        assert!(q.head_exposed(&inlined).is_empty(), "{:?}", q.head_exposed(&inlined));
        assert_eq!(names(&q, &inlined), [vec!["start", "fold", "rusage", "equal"]]);
        assert_eq!(q.windows(), p.windows(), "the tail moves inside the bin: no mode's planned windows change");
        // The section names sort into exactly that link order (GNU ld's SORT), `rusage` after `fold`.
        let mut named: Vec<(String, usize)> = q.placements(&inlined, false, &BTreeSet::new()).iter().map(|x| (section(x.bin, x.filler, x.place, &inlined[x.index].name), x.index)).collect();
        named.sort();
        assert_eq!(named.iter().map(|(_, i)| inlined[*i].name.as_str()).collect::<Vec<_>>(), ["start", "fold", "rusage", "equal"]);
        assert!(q.summary(&inlined, &[]).iter().any(|l| l == "so: head bin order: 1 measured-phase sections linked ahead of rusage; phase modes exposed: none"), "{:#?}", q.summary(&inlined, &[]));
        // No member every exposed warm-up runs: the plan keeps list order and says which phase stays exposed.
        let bare: Vec<Item> = inlined.iter().map(|it| if it.name == "fold" || it.name == "equal" { it.clone() } else { Item { sig: it.sig.iter().filter(|m| *m != "k.pre").cloned().collect(), ..it.clone() } }).collect();
        let r = plan(&bare, &[], Take::All);
        assert_eq!(names(&r, &bare)[0], ["start", "rusage", "fold", "equal"]);
        assert_eq!(r.head_exposed(&bare), BTreeSet::from(["s".to_string()]));
    }

    #[test]
    fn signatures_parse_and_refuse_bad_lines() {
        // LAYOUT-WINDOW-BINS (no spec clause: build tooling, D-X.103): `-` is the empty signature; a line
        // without exactly two fields, an empty mode or `-` among modes is refused by line number.
        let s = parse_signatures("# c\nk1\ttrue,locale\nk2\t-\n").unwrap();
        assert_eq!(s["k1"], ["locale", "true"].iter().map(|x| x.to_string()).collect::<BTreeSet<_>>());
        assert!(s["k2"].is_empty());
        for bad in ["k1\n", "k1\ta\tb\n", "k1\ta,,b\n", "k1\ta,-\n", "\ta\n"] {
            let e = parse_signatures(bad).unwrap_err();
            assert!(e.contains("line 1"), "{bad:?}: {e}");
        }
        assert_eq!(BIN, 0x10000);
    }
}
