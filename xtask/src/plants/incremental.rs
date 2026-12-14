//! Incremental builds for a plants copy in RAM (D-X.279, `docs/plants.md`).
//!
//! A plant edits one file and rebuilds its crate, the case incremental compilation is for. A host may turn it off
//! globally (`[build] incremental = false`, to spare a disk), and only `CARGO_INCREMENTAL` overrides that; it does so
//! for every profile of one cargo run, the release profile too. So the override is set per command, on the copy's
//! commands that build in the dev profile only ([`dev_only`]); the product builds never get it, and
//! `so::ProductBuild::command` removes it again under [`MARK_ENV`] for a command that builds the products itself.
//!
//! The data stays in the copy's `target/` as cargo's cache: a warm copy keeps it between runs and the warm copies'
//! budget counts and evicts it with the copy ([`super::fit_budget`]); a cold copy is in the run's `--dir`.

use super::*;

/// Cargo's switch, which overrides a host's `build.incremental` for every profile of the run.
pub(crate) const ENV: &str = "CARGO_INCREMENTAL";
/// Set beside [`ENV`] on a plants command ([`mark`]): the product builds it starts remove [`ENV`].
pub(crate) const MARK_ENV: &str = "NIJI_PLANTS_INCREMENTAL";

/// Whether a copy sets [`ENV`] on its dev-profile commands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Mode {
    /// `CARGO_INCREMENTAL=1`.
    On,
    /// Nothing set, and why: the caller set [`ENV`], or the copy is not in RAM.
    Untouched(String),
}

/// One copy's incremental switch, and the commands already told why they do not get it.
pub(crate) struct Incremental {
    pre: String,
    mode: Mode,
    told: std::cell::RefCell<Vec<String>>,
}

impl Incremental {
    /// The switch for `copy`, from the caller's environment.
    pub(crate) fn start(copy: &Path, pre: &str) -> Incremental {
        Self::start_with(pre, std::env::var_os(ENV), exec::on_ram(copy) == Some(true))
    }

    /// [`Incremental::start`] with the caller's [`ENV`] and whether the copy is in RAM given.
    pub(crate) fn start_with(pre: &str, caller: Option<std::ffi::OsString>, in_ram: bool) -> Incremental {
        let mode = if let Some(v) = caller {
            Mode::Untouched(format!("{ENV}={} is set by the caller", v.to_string_lossy()))
        } else if !in_ram {
            Mode::Untouched("the copy is not in RAM".into())
        } else {
            Mode::On
        };
        let inc = Self::with_mode(pre, mode);
        match inc.mode() {
            Mode::On => println!("{pre} incremental: on for the copy's dev-profile commands ({ENV}=1; the data counts in the warm copies' budget)"),
            Mode::Untouched(why) => println!("{pre} incremental: left as the host builds ({why})"),
        }
        inc
    }

    /// A copy's switch as given (the unit tests).
    pub(crate) fn with_mode(pre: &str, mode: Mode) -> Incremental {
        Incremental { pre: pre.to_string(), mode, told: std::cell::RefCell::new(Vec::new()) }
    }

    pub(crate) fn mode(&self) -> Mode {
        self.mode.clone()
    }

    /// The environment for running `argv` in the copy: [`ENV`] and [`MARK_ENV`] for a dev-only `sh -c` command, else
    /// nothing (a product build, or a command that may build in another profile, which is said once).
    pub(crate) fn env_for(&self, argv: &[String]) -> Vec<(&'static str, String)> {
        let [sh, c, cmd] = argv else { return Vec::new() };
        if sh != "sh" || c != "-c" || self.mode != Mode::On {
            return Vec::new();
        }
        if let Err(why) = dev_only(cmd) {
            if !self.told.borrow().contains(cmd) {
                println!("{} incremental: not set for `{cmd}`: {why}", self.pre);
                self.told.borrow_mut().push(cmd.clone());
            }
            return Vec::new();
        }
        vec![(ENV, "1".into()), (MARK_ENV, mark())]
    }
}

/// [`MARK_ENV`]'s value: this process, so a nested run (a plants test in a plants copy) tells its own from an inherited one.
pub(crate) fn mark() -> String {
    std::process::id().to_string()
}

/// `Ok(())` when every command in `cmd` is a cargo build in the dev (or test) profile, `cargo test|build|check|nextest|
/// clippy`, or `cargo xtask so` (whose product builds remove the override); else why not. Anything else (a script,
/// another xtask command, a release or named profile, a substitution) may start a build in another profile.
pub(crate) fn dev_only(cmd: &str) -> Result<(), String> {
    if builds_release(cmd) {
        return Err("it builds with the release profile".into());
    }
    if cmd.contains(['`', '$', '(', ')', '\n', '<', '>']) {
        return Err("it has a substitution or redirection".into());
    }
    for seg in cmd.split(['&', '|', ';']).map(str::trim).filter(|s| !s.is_empty()) {
        let words: Vec<String> = seg.split_whitespace().map(|w| w.replace(['\'', '"'], "")).collect();
        let mut w = words.iter().map(String::as_str).skip_while(|w| !w.starts_with('-') && w.contains('=')).peekable();
        if w.next() != Some("cargo") {
            return Err(format!("`{seg}` is not a cargo command"));
        }
        while let Some(o) = w.next_if(|o| o.starts_with('+') || o.starts_with('-')) {
            if o == "--config" || o == "-Z" {
                w.next();
            }
        }
        let sub = w.next().unwrap_or_default();
        let rest: Vec<&str> = w.collect();
        let ok = match sub {
            "test" | "t" | "build" | "b" | "check" | "c" | "nextest" | "clippy" => !rest.iter().any(|r| r.starts_with("--profile") || r.starts_with("--cargo-profile")),
            "xtask" => rest.first() == Some(&"so"),
            _ => false,
        };
        if !ok {
            return Err(format!("`cargo {sub}` may build outside the dev profile"));
        }
    }
    Ok(())
}
