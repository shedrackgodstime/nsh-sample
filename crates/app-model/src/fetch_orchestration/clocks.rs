//! Virtual clock domain and restart re-anchoring (design §9,
//! invariant spec I5.2′/I5.2′′). The planner translates all
//! M7-supplied `now_ms` values into the one virtual domain
//! maintained here: between engagements it advances 1:1 with
//! the host monotonic source from the declared origin; at
//! engagement it is re-anchored from durable wall pairs in one
//! plan-store transaction (WP4).

use super::types::{RestartElection, StampClass, StampRecord};

/// Declared refill restart state (I5.2′′ election (ii)): the
/// spec's conservative default, adopted explicitly — shared
/// buckets restart empty (no credit for downtime), while
/// reserved byte-share sub-buckets restart at their declared
/// full share (the floor is re-granted at engagement).
pub const REFILL_RESTART_SHARED_TOKENS: f64 = 0.0;

/// Host-declared clock discipline (design §9 `ClockDecl`).
/// Deviation from WP1: `PlannerConfig` (WP1) carried no clock
/// declaration home, so WP3 adds this field; the per-class
/// elections are persisted at first engagement and immutable
/// thereafter for outstanding stamps.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClockDecl {
    /// Virtual value at first engagement (`virtual_now₀` when
    /// `clock_epoch_id` is `None` — there is no floor yet).
    pub initial_virtual_origin_ms: i64,
    /// Per-class restart elections (TriggerTtl + Refill only),
    /// persisted at first engagement when not already durable.
    pub elections: Vec<(StampClass, RestartElection)>,
}

impl ClockDecl {
    pub fn election(&self, class: StampClass) -> Option<RestartElection> {
        self.elections
            .iter()
            .find(|(c, _)| *c == class)
            .map(|(_, e)| *e)
    }
}

/// Outcome of the pure re-anchor computation (§9/C11).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReanchorOutcome {
    pub now0: i64,
    /// Classes restarted under election (ii) (or forced restart
    /// by floor/VM validation).
    pub restarted_classes: Vec<StampClass>,
    /// `(class, candidate)` for surviving electing-(i) classes.
    pub candidates: Vec<(StampClass, i64)>,
}

/// Most-recent stamp of a class: max `virtual_ms`, tie-break max
/// `wall_ms`; the `(virtual_ms, wall_ms, remaining_ms)` triple is
/// taken atomically from that one record (§9).
pub fn most_recent_stamp<'a>(
    stamps: &'a [StampRecord],
    class: StampClass,
) -> Option<&'a StampRecord> {
    stamps.iter().filter(|s| s.class == class).max_by(|a, b| {
        a.virtual_ms
            .cmp(&b.virtual_ms)
            .then_with(|| a.wall_ms.cmp(&b.wall_ms))
    })
}

/// Pure §9 re-anchor computation.
///
/// - `floor`: durable `last_virtual_ms`; `None` on first
///   engagement (no `clock_epoch_id` yet) ⇒ `now0 = origin`.
/// - Per electing-(i) class with ≥1 durable stamp:
///   `candidate = m_c + clamp(wall_now − wall_c, 0, R_c)`.
///   Negative elapsed (`wall_now < wall_c`) is *not* validated
///   by the clamp alone (VM-restore rule): the class restarts.
/// - Floor validation: the floor is valid iff it exists and
///   `floor ≥ max m_c` over all durable stamps. If invalid,
///   exactly the classes owning a stamp with `virtual_ms >
///   floor` restart under (ii); surviving candidates still
///   contribute, and `now0 = max(floor, min(candidate))`.
/// - No surviving candidate ⇒ `now0 = floor` (delay-only:
///   floor-dominated `now0` cannot fire any stamp before its
///   pre-restart virtual due time).
/// - Electing-(ii) classes always restart.
pub fn compute_reanchor(
    stamps: &[StampRecord],
    elections: &[(StampClass, RestartElection)],
    floor: Option<i64>,
    wall_now: i64,
    origin: i64,
) -> ReanchorOutcome {
    let election_of = |class: StampClass| {
        elections
            .iter()
            .find(|(c, _)| *c == class)
            .map(|(_, e)| *e)
            .unwrap_or(RestartElection::Restart)
    };
    let Some(floor) = floor else {
        // First engagement: no floor, no candidates.
        let restarted = [StampClass::TriggerTtl, StampClass::Refill]
            .into_iter()
            .filter(|c| election_of(*c) == RestartElection::Restart)
            .collect();
        return ReanchorOutcome {
            now0: origin,
            restarted_classes: restarted,
            candidates: Vec::new(),
        };
    };
    let max_virtual = stamps.iter().map(|s| s.virtual_ms).max();
    let floor_valid = max_virtual.is_none_or(|m| floor >= m);

    let mut restarted_classes: Vec<StampClass> = Vec::new();
    let mut candidates: Vec<(StampClass, i64)> = Vec::new();
    for class in [StampClass::TriggerTtl, StampClass::Refill] {
        // Restart-election classes restart under (ii).
        if election_of(class) == RestartElection::Restart {
            restarted_classes.push(class);
            continue;
        }
        let Some(stamp) = most_recent_stamp(stamps, class) else {
            continue; // no pair ⇒ no candidate
        };
        // VM-restore disposition: negative wall elapsed ⇒ the
        // pair cannot be validated ⇒ restart this class.
        if wall_now < stamp.wall_ms {
            restarted_classes.push(class);
            continue;
        }
        // Floor-invalid classes owning a stamp above the floor
        // restart; classes with all stamps ≤ floor re-anchor.
        if !floor_valid
            && stamps
                .iter()
                .any(|s| s.class == class && s.virtual_ms > floor)
        {
            restarted_classes.push(class);
            continue;
        }
        let elapsed = (wall_now - stamp.wall_ms).clamp(0, stamp.remaining_ms.max(0));
        candidates.push((class, stamp.virtual_ms.saturating_add(elapsed)));
    }
    let now0 = match candidates.iter().map(|(_, c)| *c).min() {
        Some(min_candidate) => floor.max(min_candidate),
        None => floor,
    };
    ReanchorOutcome {
        now0,
        restarted_classes,
        candidates,
    }
}

/// Mint the next clock-epoch id (§9): shape
/// `{pid}:{seq}:{nanos}:{persisted_counter}` where the persisted
/// counter is parsed from the previous id's suffix (incremented
/// per mint), so within one plan-store lifetime ids are strictly
/// monotonic in the counter even under repeated pid/seq/nanos.
/// Across a VM restore rolling the store back together with the
/// counter, reuse is possible in exactly the F6 shape — flagged
/// in §9, not claimed away.
pub fn mint_epoch_id(existing: Option<&str>, pid: u32, nanos: u128) -> String {
    let counter = existing
        .and_then(|id| id.rsplit(':').next())
        .and_then(|s| s.parse::<u64>().ok())
        .map(|n| n.saturating_add(1))
        .unwrap_or(1);
    format!("{}:{}:{}:{}", pid, counter, nanos, counter)
}

/// Remaining time to the next whole token due under `params`
/// given the current fractional token balance — the `R_c` a
/// refill stamp records at stamp time (§9: time to next token
/// due under the snapshot params).
pub fn refill_remaining_ms(tokens: f64, capacity: u64, refill_per_ms: f64) -> i64 {
    if refill_per_ms <= 0.0 || capacity == 0 {
        return 0;
    }
    let cap = capacity as f64;
    if tokens >= cap {
        return 0;
    }
    let next_whole = (tokens.floor() + 1.0).min(cap);
    let deficit = (next_whole - tokens).max(0.0);
    (deficit / refill_per_ms).ceil() as i64
}
