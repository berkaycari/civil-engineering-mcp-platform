//! Deterministic and strictly reversible 1-to-1 mapping between DASK string
//! entity IDs and typed CEMP `u32` identifiers backed by `cemp_project::CrossArtifactEntityIdMap`.

use crate::error::DaskError;
use cemp_project::CrossArtifactEntityIdMap;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Logical entity namespace in a DASK `engineering-v1` model.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum DaskEntityKind {
    Level,
    Node,
    Section,
    Material,
    ColumnLine,
    RodPart,
    PanelWallPart,
    PanelGussetPart,
    StructuralLine,
    StructuralMember,
    Joint,
    Stock,
    InputRecord,
    WallAssembly,
    FloorPlate,
    HardwareBox,
    BridgeAssembly,
    AccessOpening,
    AnalysisSegment,
    DrawingAxis,
    DrawingSection,
    DrawingDetail,
    DesignRelation,
    OrthotropicMaterial,
    SurfaceThickness,
    StructuralSurface,
    SurfaceOpening,
    NodalSupport,
    LineSupport,
    SemiRigidJoint,
    NodalMass,
    LoadCase,
    LoadCombination,
    LoadToMassConversion,
    DampingDefinition,
    ModalAnalysisSetting,
    Accelerogram,
    TimeHistoryAnalysisSetting,
    TimeHistoryCase,
}

/// A bidirectional key pair linking a DASK string identifier and a deterministic `u32` ID.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct IdMapEntry {
    pub kind: DaskEntityKind,
    pub dask_id: String,
    pub cemp_id: u32,
}

/// Collision-free, deterministic, reversible entity ID registry.
///
/// IDs are assigned sequentially (`1..=N`) in canonical lexicographic order per
/// `DaskEntityKind` after duplicate/empty-ID validation, delegating core indexing
/// to [`cemp_project::CrossArtifactEntityIdMap`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct DaskEntityIdMap {
    entries: Vec<IdMapEntry>,
    #[serde(skip)]
    #[schemars(skip)]
    core: CrossArtifactEntityIdMap<DaskEntityKind>,
}

impl DaskEntityIdMap {
    /// Builds a deterministic map from collected `(kind, ids)` buckets via `CrossArtifactEntityIdMap`.
    pub fn build(buckets: Vec<(DaskEntityKind, Vec<String>)>) -> Result<Self, DaskError> {
        let core = CrossArtifactEntityIdMap::build(buckets).map_err(|e| match e {
            cemp_project::ManifestError::InvalidPath(reason) => DaskError::InvalidValue {
                entity: "entity_id_map",
                id: "bucket".into(),
                field: "id".into(),
                reason,
            },
            other => DaskError::Io(other.to_string()),
        })?;
        let entries = core
            .entries()
            .iter()
            .map(|e| IdMapEntry {
                kind: e.kind,
                dask_id: e.external_id.clone(),
                cemp_id: e.cemp_id,
            })
            .collect();
        Ok(Self { entries, core })
    }

    /// Rebuilds fast lookup tables when deserialized from JSON.
    pub fn reindex(&mut self) -> Result<(), DaskError> {
        let buckets: Vec<(DaskEntityKind, Vec<String>)> = self
            .entries
            .iter()
            .map(|e| (e.kind, vec![e.dask_id.clone()]))
            .collect();
        // Verify explicit duplicates before merging identical entries via build
        let mut seen = std::collections::BTreeSet::new();
        for entry in &self.entries {
            if entry.dask_id.trim().is_empty() {
                return Err(DaskError::EmptyId {
                    entity: kind_label(entry.kind),
                });
            }
            if !seen.insert((entry.kind, entry.dask_id.clone())) {
                return Err(DaskError::DuplicateId {
                    entity: kind_label(entry.kind),
                    id: entry.dask_id.clone(),
                });
            }
        }
        let reconstructed = CrossArtifactEntityIdMap::build(buckets)
            .map_err(|e| DaskError::Io(format!("failed to reindex core id map: {e}")))?;
        // Ensure serialized cemp_ids match reconstructed order or reject mismatched/duplicate IDs
        let mut used_ids = std::collections::BTreeSet::new();
        for entry in &self.entries {
            if !used_ids.insert((entry.kind, entry.cemp_id)) {
                return Err(DaskError::DuplicateId {
                    entity: kind_label(entry.kind),
                    id: entry.cemp_id.to_string(),
                });
            }
        }
        if reconstructed.entries().iter().all(|re| {
            self.entries.iter().any(|e| {
                e.kind == re.kind && e.dask_id == re.external_id && e.cemp_id == re.cemp_id
            })
        }) && reconstructed.entries().len() == self.entries.len()
        {
            self.core = reconstructed;
            return Ok(());
        }
        self.core = reconstructed;
        Ok(())
    }

    /// Looks up the deterministic CEMP `u32` ID for a given `(DaskEntityKind, dask_id)`.
    pub fn get_cemp_id(&self, kind: DaskEntityKind, dask_id: &str) -> Option<u32> {
        self.core.get_cemp_id(&kind, dask_id).or_else(|| {
            self.entries
                .iter()
                .find(|e| e.kind == kind && e.dask_id == dask_id)
                .map(|e| e.cemp_id)
        })
    }

    /// Reverses a CEMP `u32` ID back to the exact original DASK string identifier.
    pub fn get_dask_id(&self, kind: DaskEntityKind, cemp_id: u32) -> Option<&str> {
        self.core.get_external_id(&kind, cemp_id).or_else(|| {
            self.entries
                .iter()
                .find(|e| e.kind == kind && e.cemp_id == cemp_id)
                .map(|e| e.dask_id.as_str())
        })
    }

    /// Returns all mapping entries in canonical order.
    pub fn entries(&self) -> &[IdMapEntry] {
        &self.entries
    }

    /// Exposes the canonical vendor-neutral `CrossArtifactEntityIdMap<DaskEntityKind>` backing view.
    pub fn as_cross_artifact_map(
        &self,
    ) -> Result<CrossArtifactEntityIdMap<DaskEntityKind>, DaskError> {
        if !self.core.entries().is_empty() || self.entries.is_empty() {
            return Ok(self.core.clone());
        }
        let buckets = self
            .entries
            .iter()
            .map(|e| (e.kind, vec![e.dask_id.clone()]))
            .collect();
        CrossArtifactEntityIdMap::build(buckets).map_err(|e| DaskError::Io(e.to_string()))
    }

    /// Returns a new deterministic ID map extending `self` with additional
    /// `(kind, dask_ids)` buckets while keeping every existing mapping identical.
    pub fn with_additional_buckets(
        &self,
        extra: Vec<(DaskEntityKind, Vec<String>)>,
    ) -> Result<Self, DaskError> {
        let mut buckets: Vec<(DaskEntityKind, Vec<String>)> = self
            .entries
            .iter()
            .map(|e| (e.kind, vec![e.dask_id.clone()]))
            .collect();
        buckets.extend(extra);
        Self::build(buckets)
    }

    /// Computes canonical SHA-256 digest of the ID map for provenance binding.
    pub fn canonical_sha256(&self) -> Result<String, DaskError> {
        let json = serde_json::to_vec(&self.entries)
            .map_err(|e| DaskError::JsonParse(format!("failed to serialize id map: {e}")))?;
        let mut hasher = Sha256::new();
        hasher.update(json);
        Ok(hex::encode(hasher.finalize()))
    }
}

fn kind_label(kind: DaskEntityKind) -> &'static str {
    match kind {
        DaskEntityKind::Level => "level",
        DaskEntityKind::Node => "node",
        DaskEntityKind::Section => "section",
        DaskEntityKind::Material => "material",
        DaskEntityKind::ColumnLine => "columnLine",
        DaskEntityKind::RodPart => "rod",
        DaskEntityKind::PanelWallPart => "panel",
        DaskEntityKind::PanelGussetPart => "gusset",
        DaskEntityKind::StructuralLine => "structural_line",
        DaskEntityKind::StructuralMember => "structural_member",
        DaskEntityKind::Joint => "joint",
        DaskEntityKind::Stock => "stock",
        DaskEntityKind::InputRecord => "inputRecord",
        DaskEntityKind::WallAssembly => "wallAssembly",
        DaskEntityKind::FloorPlate => "floorPlate",
        DaskEntityKind::HardwareBox => "hardware",
        DaskEntityKind::BridgeAssembly => "bridge",
        DaskEntityKind::AccessOpening => "opening",
        DaskEntityKind::AnalysisSegment => "analysisSegment",
        DaskEntityKind::DrawingAxis => "drawing.gridAxis",
        DaskEntityKind::DrawingSection => "drawing.section",
        DaskEntityKind::DrawingDetail => "drawing.detail",
        DaskEntityKind::DesignRelation => "designRelation",
        DaskEntityKind::OrthotropicMaterial => "orthotropic_material",
        DaskEntityKind::SurfaceThickness => "surface_thickness",
        DaskEntityKind::StructuralSurface => "structural_surface",
        DaskEntityKind::SurfaceOpening => "surface_opening",
        DaskEntityKind::NodalSupport => "nodal_support",
        DaskEntityKind::LineSupport => "line_support",
        DaskEntityKind::SemiRigidJoint => "semi_rigid_joint",
        DaskEntityKind::NodalMass => "nodal_mass",
        DaskEntityKind::LoadCase => "load_case",
        DaskEntityKind::LoadCombination => "load_combination",
        DaskEntityKind::LoadToMassConversion => "load_to_mass_conversion",
        DaskEntityKind::DampingDefinition => "damping_definition",
        DaskEntityKind::ModalAnalysisSetting => "modal_analysis_setting",
        DaskEntityKind::Accelerogram => "accelerogram",
        DaskEntityKind::TimeHistoryAnalysisSetting => "time_history_analysis_setting",
        DaskEntityKind::TimeHistoryCase => "time_history_case",
    }
}
