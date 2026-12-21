//! Private receipt journal/outbox; contract lifecycle ownership stays in live::persist_events.
use crate::StoreError;
use cantongrid_core::{config::Plan, exercise::Exercise, lifecycle::Batch};
use cantongrid_postgres::postgres::Transaction;
use std::collections::BTreeSet;

/// Validate one complete forward transaction, or a snapshot delivery without past exercises.
pub(crate) fn validate(
    plan: &Plan,
    batch: &Batch,
    receipts: Option<&Vec<Exercise>>,
) -> Result<Option<serde_json::Value>, StoreError> {
    if plan.includes_exercises() != receipts.is_some() {
        return Err(StoreError::InvalidBatch);
    }
    let Some(receipts) = receipts else {
        return Ok(None);
    };
    if receipts.len() + batch.events.len() > 64 {
        return Err(StoreError::Limit);
    }
    let mut offsets = BTreeSet::new();
    let mut keys = BTreeSet::new();
    let mut transactions = BTreeSet::new();
    let mut snapshots = BTreeSet::new();
    for event in &batch.events {
        let origin = event.origin.as_ref().ok_or(StoreError::InvalidBatch)?;
        snapshots.insert(origin.snapshot_observation);
        if !origin.snapshot_observation {
            offsets.insert(origin.offset);
        }
    }
    for receipt in receipts {
        if !receipt.validate(plan) || !keys.insert((receipt.offset, receipt.node_id)) {
            return Err(StoreError::InvalidBatch);
        }
        offsets.insert(receipt.offset);
        transactions.insert(&receipt.transaction_id);
    }
    if offsets.len() > 1
        || transactions.len() > 1
        || snapshots.len() > 1
        || (snapshots.contains(&true) && !receipts.is_empty())
    {
        return Err(StoreError::InvalidBatch);
    }
    serde_json::to_value(receipts)
        .map(Some)
        .map_err(|_| StoreError::InvalidBatch)
}

/// The caller holds the ordinary stream writer lock and inserts its batch first.
/// Unique receipt keys deliberately reject identity reuse across deliveries, rolling all work back.
pub(crate) fn persist(
    tx: &mut Transaction<'_>,
    stream: &str,
    revision: i64,
    receipts: &serde_json::Value,
) -> Result<(), StoreError> {
    tx.execute(
        "INSERT INTO cantongrid.exercise_pages VALUES($1,$2,$3)",
        &[&stream, &revision, &receipts],
    )?;
    for receipt in receipts.as_array().ok_or(StoreError::InvalidBatch)? {
        let offset = receipt["offset"].as_i64().ok_or(StoreError::InvalidBatch)?;
        let node = i32::try_from(
            receipt["node_id"]
                .as_i64()
                .ok_or(StoreError::InvalidBatch)?,
        )
        .map_err(|_| StoreError::InvalidBatch)?;
        tx.execute(
            "INSERT INTO cantongrid.exercise_events VALUES($1,$2,$3,$4,$5)",
            &[&stream, &offset, &node, &revision, &receipt],
        )?;
        tx.execute("INSERT INTO cantongrid.exercise_outbox(stream_key,source_offset,node_id) VALUES($1,$2,$3)", &[&stream,&offset,&node])?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
