//! Exact schema041 positions shared by temporal coverage and complete-boundary consumers.
use crate::StoreError;
use serde::Deserialize;

/// A source-local cursor; its private PK breaks ties and must never become a public feed ordinal.
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PqsPosition {
    /// Initial active-contract snapshot pages cannot establish a completed live handoff.
    pub snapshot: bool,
    /// Last fully acknowledged source offset.
    pub boundary: i64,
    /// Upper bound of the interval currently being paged.
    pub through: i64,
    /// Offset of the last row processed inside that interval.
    pub offset: i64,
    /// Private tie-breaker; i64::MAX marks completion of all rows at the boundary.
    pub pk: i64,
}
impl PqsPosition {
    /// Decode only the pinned cursor shape; unknown/duplicate fields and oversized text fail closed.
    pub fn decode(text: &str) -> Result<Self, StoreError> {
        if text.len() > 4096 {
            return Err(StoreError::TemporalUnavailable);
        }
        let p: Self = serde_json::from_str(text).map_err(|_| StoreError::TemporalUnavailable)?;
        if p.boundary < 0
            || p.through < p.boundary
            || p.offset < p.boundary
            || p.offset > p.through
            || p.pk < 0
            || (p.snapshot && p.boundary != p.through)
            || (!p.snapshot && p.through == p.boundary && p.pk != i64::MAX)
        {
            return Err(StoreError::TemporalUnavailable);
        }
        Ok(p)
    }

    /// Require every effect through B to be acknowledged before anchoring a new baseline/feed pair.
    /// For example, boundary=10, through=20, offset=15 is valid paging but not a complete handoff.
    pub fn complete_boundary(&self) -> Option<i64> {
        (!self.snapshot
            && self.boundary == self.through
            && self.offset == self.boundary
            && self.pk == i64::MAX)
            .then_some(self.boundary)
    }
}

#[cfg(test)]
mod tests;
