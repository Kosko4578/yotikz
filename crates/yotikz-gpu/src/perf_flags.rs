//! Native30 GPU options from Mandy 17ed6d0.
use std::sync::OnceLock;

#[inline]
pub(crate) fn env_bool(cell: &OnceLock<bool>, var: &str, label: &str) -> bool {
    *cell.get_or_init(|| {
        let on = flag_on(std::env::var_os(var).as_deref());
        tracing::info!(on, "perf: {label} ({var})");
        on
    })
}

/// Whether a flag's value leaves its optimization on: unset, or anything but
/// `0` / `off`. The value is trimmed first: `set YOTIKZ_OPT_COPY_BATCH=0 ` in a
/// `.cmd` keeps the space, and the switch must still turn the path off.
fn flag_on(value: Option<&std::ffi::OsStr>) -> bool {
    value
        .and_then(|v| v.to_str())
        .map(str::trim)
        .is_none_or(|v| v != "0" && !v.eq_ignore_ascii_case("off"))
}

/// As [`env_bool`], for an optimization that is off until asked for.
fn env_asked(cell: &OnceLock<bool>, var: &str, label: &str) -> bool {
    *cell.get_or_init(|| {
        let on = flag_asked(std::env::var_os(var).as_deref());
        tracing::info!(on, "perf: {label} ({var})");
        on
    })
}

/// As [`env_bool`], for an optimization measured useful and on by default
/// that `0`, `off`, `false` or `no` turns off. The line says whether its
/// state is the default or was set.
fn env_default_on(cell: &OnceLock<bool>, var: &str, label: &str) -> bool {
    *cell.get_or_init(|| {
        let (on, set) = default_on(var);
        tracing::info!(on, source = source(set), "perf: {label} ({var})");
        on
    })
}

/// A switch that is on by default, read from the environment: whether it is
/// on, and whether the variable was set (not unset nor empty). Read again at
/// each call: a caller caches it.
pub(crate) fn default_on(var: &str) -> (bool, bool) {
    default_on_value(std::env::var_os(var).as_deref())
}

/// What the log line says of a switch's state: `default` or `set`.
pub(crate) fn source(set: bool) -> &'static str {
    if set { "set" } else { "default" }
}

/// [`default_on`] of a value already read: unset or empty (spaces aside)
/// is the default, on; `0`, `off`, `false` or `no` turn it off; anything
/// else leaves it on.
fn default_on_value(value: Option<&std::ffi::OsStr>) -> (bool, bool) {
    let Some(raw) = value else { return (true, false) };
    let said = raw.to_string_lossy();
    let said = said.trim();
    if said.is_empty() {
        return (true, false);
    }
    (!["0", "off", "false", "no"].iter().any(|off| said.eq_ignore_ascii_case(off)), true)
}

/// Whether a flag's value turns on an optimization that is off by default:
/// `1`, `on`, `true` or `yes`, spaces around it left out.
fn flag_asked(value: Option<&std::ffi::OsStr>) -> bool {
    value.and_then(|v| v.to_str()).map(str::trim).is_some_and(|v| {
        ["1", "on", "true", "yes"].iter().any(|on| v.eq_ignore_ascii_case(on))
    })
}

#[inline]
pub(crate) fn opt_rt_counters_card() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool(&ON, "YOTIKZ_OPT_RT_COUNTERS_CARD", "ray-tracing counters in the card's memory")
}

pub(crate) fn smart_split() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_default_on(&ON, "YOTIKZ_SMART_SPLIT", "large indirect dispatches in as many parts as the picture needs")
}

pub(crate) fn rt_fast_build_tlas() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_asked(&ON, "YOTIKZ_RT_FAST_BUILD_TLAS", "top levels built for a fast build")
}
