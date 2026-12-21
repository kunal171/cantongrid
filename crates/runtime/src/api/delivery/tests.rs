//! Distinguish recovery signals available to an authorized consumer from private storage failures.
use super::*;
use cantongrid_storage::StoreError;

#[test]
fn only_recoverable_coverage_failures_return_a_public_coverage_code() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    for (error, status, coverage) in [
        (StoreError::DeliveryGap, StatusCode::CONFLICT, Some("gap")),
        (
            StoreError::TemporalUnavailable,
            StatusCode::CONFLICT,
            Some("unavailable"),
        ),
        (StoreError::BootstrapConflict, StatusCode::CONFLICT, None),
        (
            StoreError::DeliveryBackpressure,
            StatusCode::TOO_MANY_REQUESTS,
            None,
        ),
        (
            StoreError::SubscriptionUnavailable,
            StatusCode::NOT_FOUND,
            None,
        ),
        (StoreError::ModelQuery, StatusCode::BAD_REQUEST, None),
        (
            StoreError::DeliveryStale,
            StatusCode::SERVICE_UNAVAILABLE,
            None,
        ),
        (
            StoreError::CorruptJournal,
            StatusCode::SERVICE_UNAVAILABLE,
            None,
        ),
    ] {
        let response = Failure::storage(error).response();
        assert_eq!(response.status(), status, "{error:?}");
        let bytes = runtime
            .block_on(axum::body::to_bytes(response.into_body(), 1024))
            .unwrap();
        let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(body["coverage"].as_str(), coverage, "{error:?}");
        if coverage.is_none() {
            assert_eq!(
                body,
                serde_json::json!({"error":"request unavailable"}),
                "{error:?}"
            );
        }
    }
}
