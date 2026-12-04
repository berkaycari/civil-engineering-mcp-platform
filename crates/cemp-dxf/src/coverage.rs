//! Scope-aware DXF read coverage report (`WF-02`).
//!
//! Walks Model Space, Paper Space layouts, block definitions, nested/rotated/mirrored
//! block inserts, and XREF dependencies while reconciling exact entity totals by type
//! and coverage status.

use crate::cad_model::resolve_drawing_units;
use crate::error::DxfError;
use crate::raw_scan::{compute_bytes_sha256, scan_raw_dxf_bytes};
use crate::units::DxfDrawingUnits;
use dxf::entities::EntityType;
use dxf::Drawing;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Cursor;
use std::path::Path;

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum DxfCoverageStatus {
    NativeDecoded,
    DisplayGeometryOnly,
    KnownMetadataOnly,
    Unavailable,
    Unreadable,
    ExcludedByFilter,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct DxfNestedOccurrence {
    pub document_hash: String,
    pub layout_name: String,
    pub handle: String,
    pub block_name: String,
    pub insert_path: String,
    pub world_transform_4x4: [f64; 16],
    pub scale_xyz: [f64; 3],
    pub rotation_deg: f64,
    pub is_nonuniform_scale: bool,
    pub is_mirrored: bool,
    pub coverage_status: DxfCoverageStatus,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct DxfXrefDependencyStatus {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dependency_sha256: Option<String>,
    pub resolution_state: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recovery_route: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct DxfCoverageBucket {
    pub entity_type: String,
    pub reason: DxfCoverageStatus,
    pub count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct DxfMissingAssetDiagnostic {
    pub location: String,
    pub asset_kind: String,
    pub reason: String,
    pub recovery_route: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DxfReadCoverageReport {
    pub schema_version: String,
    pub source_sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub units: Option<DxfDrawingUnits>,
    pub unit_source: String,
    pub spaces_walked: Vec<String>,
    pub max_traversal_depth: usize,
    pub truncated_by_depth_or_budget: bool,
    pub total_discovered: usize,
    pub reconciled_total: usize,
    pub counts_by_type_and_reason: Vec<DxfCoverageBucket>,
    pub nested_occurrences: Vec<DxfNestedOccurrence>,
    pub xref_dependencies: Vec<DxfXrefDependencyStatus>,
    pub missing_dependencies_and_proxies: Vec<DxfMissingAssetDiagnostic>,
    pub answer_completeness: String,
}

impl DxfReadCoverageReport {
    /// Returns `true` when `total_discovered` equals `reconciled_total` and the sum of buckets.
    pub fn reconciles(&self) -> bool {
        let sum: usize = self.counts_by_type_and_reason.iter().map(|b| b.count).sum();
        self.total_discovered == self.reconciled_total && self.reconciled_total == sum
    }
}

fn identity_4x4() -> [f64; 16] {
    [
        1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
    ]
}

fn matrix_from_insert(
    dx: f64,
    dy: f64,
    dz: f64,
    sx: f64,
    sy: f64,
    sz: f64,
    rot_deg: f64,
) -> [f64; 16] {
    let rad = rot_deg.to_radians();
    let c = rad.cos();
    let s = rad.sin();
    [
        c * sx,
        -s * sy,
        0.0,
        dx,
        s * sx,
        c * sy,
        0.0,
        dy,
        0.0,
        0.0,
        sz,
        dz,
        0.0,
        0.0,
        0.0,
        1.0,
    ]
}

fn multiply_4x4(a: &[f64; 16], b: &[f64; 16]) -> [f64; 16] {
    let mut r = [0.0f64; 16];
    for row in 0..4 {
        for col in 0..4 {
            let mut sum = 0.0;
            for k in 0..4 {
                sum += a[row * 4 + k] * b[k * 4 + col];
            }
            r[row * 4 + col] = sum;
        }
    }
    r
}

fn det_3x3(m: &[f64; 16]) -> f64 {
    m[0] * (m[5] * m[10] - m[6] * m[9]) - m[1] * (m[4] * m[10] - m[6] * m[8])
        + m[2] * (m[4] * m[9] - m[5] * m[8])
}

#[derive(Clone)]
struct InsertEdge {
    handle: String,
    block_name: String,
    dx: f64,
    dy: f64,
    dz: f64,
    sx: f64,
    sy: f64,
    sz: f64,
    rot_deg: f64,
}

fn classify_entity_coverage(
    ent: &dxf::entities::Entity,
    filter_layers: Option<&BTreeSet<String>>,
) -> (String, DxfCoverageStatus, Option<(String, String)>) {
    let type_name = match &ent.specific {
        EntityType::Line(_) => "LINE",
        EntityType::Circle(_) => "CIRCLE",
        EntityType::Arc(_) => "ARC",
        EntityType::LwPolyline(_) => "LWPOLYLINE",
        EntityType::Polyline(_) => "POLYLINE",
        EntityType::Text(_) => "TEXT",
        EntityType::MText(_) => "MTEXT",
        EntityType::Insert(_) => "INSERT",
        EntityType::RotatedDimension(_)
        | EntityType::RadialDimension(_)
        | EntityType::DiameterDimension(_)
        | EntityType::AngularThreePointDimension(_)
        | EntityType::OrdinateDimension(_) => "DIMENSION",
        EntityType::Solid(_) => "SOLID",
        EntityType::Face3D(_) => "3DFACE",
        EntityType::Solid3D(_) => "3DSOLID",
        EntityType::ProxyEntity(_) => "ACAD_PROXY_ENTITY",
        EntityType::Spline(_) => "SPLINE",
        EntityType::Ellipse(_) => "ELLIPSE",
        EntityType::ModelPoint(_) => "POINT",
        EntityType::Leader(_) => "LEADER",
        EntityType::Attribute(_) => "ATTRIB",
        EntityType::AttributeDefinition(_) => "ATTDEF",
        _ => "OTHER",
    }
    .to_string();

    if let Some(layers) = filter_layers {
        if !layers.contains(&ent.common.layer.to_ascii_lowercase()) {
            return (type_name, DxfCoverageStatus::ExcludedByFilter, None);
        }
    }

    match &ent.specific {
        EntityType::ProxyEntity(_) => (
            type_name,
            DxfCoverageStatus::Unavailable,
            Some((
                "ACAD_PROXY_ENTITY requires the authoring application or Object Enabler."
                    .to_string(),
                "Install the required Autodesk Object Enabler or export a standard representation."
                    .to_string(),
            )),
        ),
        EntityType::Face3D(_) | EntityType::Solid3D(_) => {
            (type_name, DxfCoverageStatus::DisplayGeometryOnly, None)
        }
        _ => (type_name, DxfCoverageStatus::NativeDecoded, None),
    }
}

/// Computes a scope-aware coverage report over DXF bytes, reconciling entities,
/// nested/rotated/mirrored block inserts, and XREF dependencies.
pub fn analyze_dxf_read_coverage(
    bytes: &[u8],
    base_dir: Option<&Path>,
    max_depth: usize,
    max_occurrences: usize,
    filter_layers: Option<&[String]>,
) -> Result<DxfReadCoverageReport, DxfError> {
    let source_sha256 = compute_bytes_sha256(bytes);
    let _raw_scan = scan_raw_dxf_bytes(bytes);
    let drawing = Drawing::load(&mut Cursor::new(bytes))
        .map_err(|e| DxfError::ParseError(format!("Failed to parse DXF for coverage: {e}")))?;

    let (units, unit_source) = match resolve_drawing_units(&drawing, None) {
        Ok((u, _)) => (Some(u), "INSUNITS".to_string()),
        Err(_) => (None, "unresolved".to_string()),
    };
    let layer_filter_set: Option<BTreeSet<String>> =
        filter_layers.map(|ls| ls.iter().map(|s| s.to_ascii_lowercase()).collect());

    let mut buckets: BTreeMap<(String, DxfCoverageStatus), usize> = BTreeMap::new();
    let mut missing_assets = Vec::new();
    let mut spaces_walked = BTreeSet::new();
    let mut total_discovered = 0usize;
    let mut top_inserts: Vec<(String, InsertEdge)> = Vec::new();

    // 1. Walk top-level entities (Model Space and Paper Space)
    for ent in drawing.entities() {
        let layout_name = if ent.common.is_in_paper_space {
            "PaperSpace".to_string()
        } else {
            "Model".to_string()
        };
        spaces_walked.insert(layout_name.clone());

        let (type_name, status, diag) = classify_entity_coverage(ent, layer_filter_set.as_ref());
        total_discovered += 1;
        *buckets.entry((type_name.clone(), status)).or_insert(0) += 1;

        let handle_str = format!("{:X}", ent.common.handle.0);
        if let Some((reason, recovery)) = diag {
            missing_assets.push(DxfMissingAssetDiagnostic {
                location: format!("{layout_name}:{handle_str}"),
                asset_kind: type_name,
                reason,
                recovery_route: recovery,
            });
        }

        if status != DxfCoverageStatus::ExcludedByFilter {
            if let EntityType::Insert(ins) = &ent.specific {
                top_inserts.push((
                    layout_name,
                    InsertEdge {
                        handle: handle_str,
                        block_name: ins.name.clone(),
                        dx: ins.location.x,
                        dy: ins.location.y,
                        dz: ins.location.z,
                        sx: ins.x_scale_factor,
                        sy: ins.y_scale_factor,
                        sz: ins.z_scale_factor,
                        rot_deg: ins.rotation,
                    },
                ));
            }
        }
    }
    if spaces_walked.is_empty() {
        spaces_walked.insert("Model".to_string());
    }

    // 2. Index block definitions + XREF dependencies
    let mut block_graph: BTreeMap<String, Vec<InsertEdge>> = BTreeMap::new();
    let mut xref_dependencies = Vec::new();
    for block in drawing.blocks() {
        let mut children = Vec::new();
        for ent in &block.entities {
            if let EntityType::Insert(ins) = &ent.specific {
                children.push(InsertEdge {
                    handle: format!("{:X}", ent.common.handle.0),
                    block_name: ins.name.clone(),
                    dx: ins.location.x,
                    dy: ins.location.y,
                    dz: ins.location.z,
                    sx: ins.x_scale_factor,
                    sy: ins.y_scale_factor,
                    sz: ins.z_scale_factor,
                    rot_deg: ins.rotation,
                });
            }
        }
        block_graph.insert(block.name.clone(), children);

        if !block.xref_path_name.trim().is_empty() {
            let xref_path_str = block.xref_path_name.trim().to_string();
            let resolved_file = base_dir
                .map(|d| d.join(&xref_path_str))
                .filter(|p| p.is_file())
                .or_else(|| {
                    let p = Path::new(&xref_path_str);
                    p.is_file().then(|| p.to_path_buf())
                });
            let (resolution_state, dep_sha, recovery_route) = if let Some(path) = resolved_file {
                let bytes = fs::read(&path).ok();
                let sha = bytes.map(|b| {
                    let d = Sha256::digest(&b);
                    let mut hex = String::with_capacity(64);
                    for byte in d {
                        use std::fmt::Write;
                        let _ = write!(&mut hex, "{byte:02x}");
                    }
                    hex
                });
                ("Resolved".to_string(), sha, None)
            } else {
                missing_assets.push(DxfMissingAssetDiagnostic {
                    location: format!("XREF:{}", block.name),
                    asset_kind: "xref".to_string(),
                    reason: format!("Referenced XREF '{}' could not be resolved at '{}'.", block.name, xref_path_str),
                    recovery_route: "Provide or repath the missing external reference DWG/DXF inside the workspace.".to_string(),
                });
                (
                    "Unresolved".to_string(),
                    None,
                    Some(
                        "Attach or repath the missing external reference file in the workspace."
                            .to_string(),
                    ),
                )
            };
            xref_dependencies.push(DxfXrefDependencyStatus {
                name: block.name.clone(),
                path: Some(xref_path_str),
                dependency_sha256: dep_sha,
                resolution_state,
                recovery_route,
            });
        }
    }

    // 3. Walk nested block hierarchy with transform composition & cycle protection
    let mut nested_occurrences = Vec::new();
    let mut truncated = false;

    #[allow(clippy::too_many_arguments)]
    fn walk_insert(
        doc_hash: &str,
        layout: &str,
        node: &InsertEdge,
        parent_world: &[f64; 16],
        parent_path: &str,
        depth: usize,
        max_depth: usize,
        max_occurrences: usize,
        block_graph: &BTreeMap<String, Vec<InsertEdge>>,
        stack: &mut BTreeSet<String>,
        out: &mut Vec<DxfNestedOccurrence>,
        missing: &mut Vec<DxfMissingAssetDiagnostic>,
        truncated: &mut bool,
    ) {
        if depth > max_depth || out.len() >= max_occurrences {
            *truncated = true;
            return;
        }
        if !stack.insert(node.block_name.clone()) {
            missing.push(DxfMissingAssetDiagnostic {
                location: format!("{layout}:{}", node.handle),
                asset_kind: "circular_block_ref".to_string(),
                reason: format!(
                    "Circular block reference detected on '{}'.",
                    node.block_name
                ),
                recovery_route: "Break the recursive block cycle in CAD.".to_string(),
            });
            return;
        }

        let local = matrix_from_insert(
            node.dx,
            node.dy,
            node.dz,
            node.sx,
            node.sy,
            node.sz,
            node.rot_deg,
        );
        let world = multiply_4x4(parent_world, &local);
        let mirrored = det_3x3(&world) < -1e-9;
        let nonuniform = (node.sx.abs() - node.sy.abs()).abs() > 1e-6
            || (node.sy.abs() - node.sz.abs()).abs() > 1e-6;
        let insert_path = if parent_path.is_empty() {
            format!("{}#{}", node.block_name, node.handle)
        } else {
            format!("{parent_path}/{}#{}", node.block_name, node.handle)
        };

        out.push(DxfNestedOccurrence {
            document_hash: doc_hash.to_string(),
            layout_name: layout.to_string(),
            handle: node.handle.clone(),
            block_name: node.block_name.clone(),
            insert_path: insert_path.clone(),
            world_transform_4x4: world,
            scale_xyz: [node.sx, node.sy, node.sz],
            rotation_deg: node.rot_deg,
            is_nonuniform_scale: nonuniform,
            is_mirrored: mirrored,
            coverage_status: DxfCoverageStatus::NativeDecoded,
        });

        if let Some(children) = block_graph.get(&node.block_name) {
            for child in children {
                walk_insert(
                    doc_hash,
                    layout,
                    child,
                    &world,
                    &insert_path,
                    depth + 1,
                    max_depth,
                    max_occurrences,
                    block_graph,
                    stack,
                    out,
                    missing,
                    truncated,
                );
            }
        }
        stack.remove(&node.block_name);
    }

    for (layout, insert) in &top_inserts {
        let mut stack = BTreeSet::new();
        walk_insert(
            &source_sha256,
            layout,
            insert,
            &identity_4x4(),
            "",
            1,
            max_depth,
            max_occurrences,
            &block_graph,
            &mut stack,
            &mut nested_occurrences,
            &mut missing_assets,
            &mut truncated,
        );
    }

    let counts_by_type_and_reason: Vec<DxfCoverageBucket> = buckets
        .into_iter()
        .map(|((entity_type, reason), count)| DxfCoverageBucket {
            entity_type,
            reason,
            count,
        })
        .collect();
    let reconciled_total: usize = counts_by_type_and_reason.iter().map(|b| b.count).sum();
    let has_gaps = truncated
        || !missing_assets.is_empty()
        || units.is_none()
        || counts_by_type_and_reason
            .iter()
            .any(|b| b.reason != DxfCoverageStatus::NativeDecoded);

    Ok(DxfReadCoverageReport {
        schema_version: "cemp.dxf.coverage_report.v1".to_string(),
        source_sha256,
        units,
        unit_source,
        spaces_walked: spaces_walked.into_iter().collect(),
        max_traversal_depth: max_depth,
        truncated_by_depth_or_budget: truncated,
        total_discovered,
        reconciled_total,
        counts_by_type_and_reason,
        nested_occurrences,
        xref_dependencies,
        missing_dependencies_and_proxies: missing_assets,
        answer_completeness: if has_gaps {
            "partial_with_omissions".to_string()
        } else {
            "exact".to_string()
        },
    })
}
