//! Offline arithmetic policies do not authenticate inputs, prove completeness or certify ledger state.
mod definition;
mod evaluate;
mod group;
mod grouped;
mod preflight;
mod report;
pub use definition::Policy;
pub use preflight::{GroupedModelPreflight, ModelPreflight};
pub use report::{
    CheckFinding, FixtureResult, GroupedCheckFinding, GroupedReport, PolicyIdentity, Report,
};

#[cfg(test)]
mod definition_tests;

#[cfg(test)]
mod evaluate_tests;

#[cfg(test)]
mod group_tests;

#[cfg(test)]
mod preflight_tests;

#[cfg(test)]
mod grouped_preflight_tests;
