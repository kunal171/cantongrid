//! Retained-window reconciliation for the installed SQL profile, without payload copying.
use crate::{InspectError, validate_source};
use cantongrid_postgres::{connect_env, postgres::IsolationLevel};

/// PQS-specific participant-local integer bounds. They never become a generic global height.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RetainedWindow {
    after: i64,
    through: i64,
}
impl RetainedWindow {
    /// Require an available, unpruned interval; a gap is an error, never a silent skip.
    pub fn new(
        oldest: i64,
        latest: i64,
        pruned: Option<i64>,
        after: i64,
        through: i64,
    ) -> Result<Self, InspectError> {
        if oldest < 0
            || latest < oldest
            || through < after
            || through > latest
            || after < 0
            || pruned.is_some_and(|p| p < 0 || p > latest)
        {
            return Err(InspectError::Bounds);
        }
        // Treat the pruning boundary itself conservatively until boundary retention is proven.
        if after < oldest || pruned.is_some_and(|p| after <= p) {
            return Err(InspectError::Gap);
        }
        Ok(Self { after, through })
    }
}

/// A set-consistency observation, not proof of concurrent publication safety or current grants.
#[derive(Debug, serde::Serialize)]
pub struct Reconciliation {
    pub after_offset: i64,
    pub through_offset: i64,
    pub baseline_rows: i64,
    pub created_rows: i64,
    pub archived_rows: i64,
    pub observed_active_rows: i64,
    pub missing_rows: i64,
    pub unexpected_rows: i64,
    pub retained_interval_consistent: bool,
    pub concurrent_handoff_verified: bool,
    pub coverage: &'static str,
}

/// Verify active(B1) = (active(B0) union creates(B0,B1]) minus archives(B0,B1].
/// All reads share one SQL snapshot; only aggregate counts leave the restricted source connection.
pub fn reconcile_env(
    variable: &str,
    after: i64,
    through: Option<i64>,
) -> Result<Reconciliation, InspectError> {
    let mut client = connect_env(variable)?;
    let mut tx = client
        .build_transaction()
        .isolation_level(IsolationLevel::RepeatableRead)
        .read_only(true)
        .start()?;
    validate_source(&mut tx)?;
    let bounds = tx.query_one(
        "SELECT public.oldest_offset(),public.latest_offset(),public.pruned_offset()",
        &[],
    )?;
    let oldest: Option<i64> = bounds.get(0);
    let latest: Option<i64> = bounds.get(1);
    let pruned: Option<i64> = bounds.get(2);
    let oldest = oldest.ok_or(InspectError::Bounds)?;
    let latest = latest.ok_or(InspectError::Bounds)?;
    let window = RetainedWindow::new(oldest, latest, pruned, after, through.unwrap_or(latest))?;
    let row = tx.query_one(
        include_str!("handoff.sql"),
        &[&window.after, &window.through],
    )?;
    let missing_rows: i64 = row.get(4);
    let unexpected_rows: i64 = row.get(5);
    let report = Reconciliation {
        after_offset: window.after,
        through_offset: window.through,
        baseline_rows: row.get(0),
        created_rows: row.get(1),
        archived_rows: row.get(2),
        observed_active_rows: row.get(3),
        missing_rows,
        unexpected_rows,
        retained_interval_consistent: missing_rows == 0 && unexpected_rows == 0,
        concurrent_handoff_verified: false,
        coverage: "retained_interval_only",
    };
    tx.commit()?;
    Ok(report)
}

#[cfg(test)]
mod tests;
