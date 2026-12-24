// Copyright (C) 2026 the Kelvaroq contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::OnceLock;

pub(super) fn floor_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = on_unless_zero(std::env::var("KELVAROQ_PIPELINE_MEMORY_FLOOR").ok().as_deref());
        tracing::info!(
            on,
            "host pipeline workers: under {FLOOR_LOW_MB} MB of available memory or of commit margin, those past the \
             least wait before taking a pipeline until both are at {FLOOR_RESUME_MB} MB again \
             (KELVAROQ_PIPELINE_MEMORY_FLOOR, =0 off)"
        );
        on
    })
}
fn on_unless_zero(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

pub(super) const FLOOR_LOW_MB: u64 = 2048;
pub(super) const FLOOR_RESUME_MB: u64 = 3072;

pub(super) fn floor_holds(held: bool, available_mb: u64, margin_mb: u64) -> bool {
    let bar = if held { FLOOR_RESUME_MB } else { FLOOR_LOW_MB };
    available_mb < bar || margin_mb < bar
}

pub(super) fn steady(logical: usize, most: usize) -> usize {
    (logical * 3 / 4).max(2).min(most.max(1))
}
