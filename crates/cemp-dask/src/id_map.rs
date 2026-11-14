//! Deterministic and strictly reversible 1-to-1 mapping between DASK string
//! entity IDs and typed CEMP `u32` identifiers.

use crate::error::DaskError;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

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
/// `DaskEntityKind` after duplicate/empty-ID validation, avoiding hash collisions.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct DaskEntityIdMap {
    entries: Vec<IdMapEntry>,
    #[serde(skip)]
    forward: BTreeMap<(DaskEntityKind, String), u32>,
    #[serde(skip)]
    reverse: BTreeMap<(DaskEntityKind, u32), String>,
}

impl DaskEntityIdMap {
    /// Builds a deterministic map from collected `(kind, ids)` buckets.
    pub fn build(buckets: Vec<(DaskEntityKind, Vec<String>)>) -> Result<Self, DaskError> {
        let mut forward = BTreeMap::new();
        let mut reverse = BTreeMap::new();
        let mut entries = Vec::new();

        // Normalize into ordered unique sets per kind so JSON key/array order cannot
        // cause ID drift while still rejecting duplicates explicitly before mapping.
        let mut by_kind: BTreeMap<DaskEntityKind, Vec<String>> = BTreeMap::new();
        for (kind, ids) in buckets {
            by_kind.entry(kind).or_default().extend(ids);
        }

        for (kind, mut ids) in by_kind {
            ids.sort();
            ids.dedup();
            for (idx, dask_id) in ids.into_iter().enumerate() {
                if dask_id.trim().is_empty() {
                    return Err(DaskError::EmptyId {
                        entity: kind_label(kind),
                    });
                }
                let next_num = u32::try_from(idx + 1).map_err(|_| DaskError::IdOverflow {
                    kind: format!("{kind:?}"),
                })?;
                if forward.insert((kind, dask_id.clone()), next_num).is_some() {
                    return Err(DaskError::DuplicateId {
                        entity: kind_label(kind),
                        id: dask_id,
                    });
                }
                reverse.insert((kind, next_num), dask_id.clone());
                entries.push(IdMapEntry {
                    kind,
                    dask_id,
                    cemp_id: next_num,
                });
            }
        }

        Ok(Self {
            entries,
            forward,
            reverse,
        })
    }

    /// Rebuilds fast lookup tables when deserialized from JSON.
    pub fn reindex(&mut self) -> Result<(), DaskError> {
        self.forward.clear();
        self.reverse.clear();
        for entry in &self.entries {
            if self
                .forward
                .insert((entry.kind, entry.dask_id.clone()), entry.cemp_id)
                .is_some()
            {
                return Err(DaskError::DuplicateId {
                    entity: kind_label(entry.kind),
                    id: entry.dask_id.clone(),
                });
            }
            if self
                .reverse
                .insert((entry.kind, entry.cemp_id), entry.dask_id.clone())
                .is_some()
            {
                return Err(DaskError::DuplicateId {
                    entity: kind_label(entry.kind),
                    id: entry.cemp_id.to_string(),
                });
            }
        }
        Ok(())
    }

    /// Looks up the deterministic CEMP `u32` ID for a given `(DaskEntityKind, dask_id)`.
    pub fn get_cemp_id(&self, kind: DaskEntityKind, dask_id: &str) -> Option<u32> {
        self.forward
            .get(&(kind, dask_id.to_string()))
            .copied()
            .or_else(|| {
                self.entries
                    .iter()
                    .find(|e| e.kind == kind && e.dask_id == dask_id)
                    .map(|e| e.cemp_id)
            })
    }

    /// Reverses a CEMP `u32` ID back to the exact original DASK string identifier.
    pub fn get_dask_id(&self, kind: DaskEntityKind, cemp_id: u32) -> Option<&str> {
        self.reverse
            .get(&(kind, cemp_id))
            .map(String::as_str)
            .or_else(|| {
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

    /// Returns a new deterministic ID map extending `self` with additional
    /// `(kind, dask_ids)` buckets while keeping every existing mapping identical.
    pub fn with_additional_buckets(
        &self,
        extra: Vec<(DaskEntityKind, Vec<String>)>,
    ) -> Result<Self, DaskError> {
        let mut by_kind: BTreeMap<DaskEntityKind, Vec<String>> = BTreeMap::new();
        for entry in &self.entries {
            by_kind
                .entry(entry.kind)
                .or_default()
                .push(entry.dask_id.clone());
        }
        for (kind, ids) in extra {
            by_kind.entry(kind).or_default().extend(ids);
        }
        Self::build(by_kind.into_iter().collect())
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
