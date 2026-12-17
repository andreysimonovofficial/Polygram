//! Сохраняемая модель производства и артефактов.

use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
};

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ProductionKind {
    CrystalMining,
    CrystalPackaging,
    CrystalStorage,
}

pub(super) fn production_kind_rank(kind: ProductionKind) -> u8 {
    match kind {
        ProductionKind::CrystalMining => 0,
        ProductionKind::CrystalPackaging => 1,
        ProductionKind::CrystalStorage => 2,
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub(crate) struct ProcessBinding {
    pub kind: ProductionKind,
    pub enterprise_id: String,
    pub output_entry: String,
    pub input_process: Option<String>,
    pub input_result_entry: Option<String>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum ArtifactStage {
    RawCrystal,
    BoxedCrystal,
    StoredCrystal,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum ArtifactStatus {
    Available,
    Consumed,
    Failed,
}

pub(super) fn required_input_stage(kind: ProductionKind) -> Option<ArtifactStage> {
    match kind {
        ProductionKind::CrystalMining => None,
        ProductionKind::CrystalPackaging => Some(ArtifactStage::RawCrystal),
        ProductionKind::CrystalStorage => Some(ArtifactStage::BoxedCrystal),
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub(super) struct Artifact {
    pub run_id: String,
    pub stage: ArtifactStage,
    pub producer_process: String,
    pub path: PathBuf,
    pub status: ArtifactStatus,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub(super) struct ActiveRunRecord {
    pub run_id: String,
    pub process_id: String,
    pub operation: String,
    pub output_path: PathBuf,
    pub request_path: PathBuf,
    pub result_path: PathBuf,
    pub input_run_id: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub(crate) struct ProductionSnapshot {
    pub(super) bindings: BTreeMap<String, ProcessBinding>,
    pub(super) output_roots: BTreeMap<String, PathBuf>,
    pub(super) paused: BTreeSet<String>,
    pub(super) single_cycle: BTreeSet<String>,
    pub(super) blocked: BTreeSet<String>,
    pub(super) last_errors: BTreeMap<String, String>,
    pub(super) artifacts: Vec<Artifact>,
    pub(super) active_runs: Vec<ActiveRunRecord>,
    pub(super) next_run: u64,
}
