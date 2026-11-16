use crate::cad_model::{
    convert_dxf_entity, convert_raw_hatch, expand_block_hierarchy_checked,
    extract_block_definitions, extract_layer_records, resolve_drawing_units, DxfBlockDefinition,
    DxfCadEntity, DxfCadEntityKind, DxfLayerRecord,
};
use crate::error::DxfError;
use crate::raw_scan::{compute_bytes_sha256, scan_raw_dxf_bytes, RawDxfScan, RawPreservedEntity};
use crate::units::DxfDrawingUnits;
use cemp_geometry::GeometricTolerance;
use dxf::Drawing;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Cursor;
use std::path::Path;

pub const DEFAULT_DXF_QUERY_LIMIT: usize = 200;
pub const MAX_DXF_QUERY_LIMIT: usize = 2_000;
pub const MAX_BLOCK_EXPANSION_DEPTH: usize = 64;

/// Axis-aligned bounding box query in SI meters (`Z` bounds optional).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DxfBboxQuery {
    pub min_x_m: f64,
    pub min_y_m: f64,
    pub max_x_m: f64,
    pub max_y_m: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_z_m: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_z_m: Option<f64>,
}

impl DxfBboxQuery {
    pub fn validate(&self) -> Result<(), DxfError> {
        let vals = [self.min_x_m, self.min_y_m, self.max_x_m, self.max_y_m];
        if vals.iter().any(|v| !v.is_finite()) {
            return Err(DxfError::InvalidQuery(
                "bbox coordinates must be finite numbers".into(),
            ));
        }
        if self.min_x_m > self.max_x_m || self.min_y_m > self.max_y_m {
            return Err(DxfError::InvalidQuery(
                "bbox min_x_m/min_y_m cannot exceed max_x_m/max_y_m".into(),
            ));
        }
        if let (Some(z0), Some(z1)) = (self.min_z_m, self.max_z_m) {
            if !z0.is_finite() || !z1.is_finite() || z0 > z1 {
                return Err(DxfError::InvalidQuery(
                    "bbox min_z_m/max_z_m must be finite and min_z_m <= max_z_m".into(),
                ));
            }
        }
        Ok(())
    }
}

/// Optional property-level predicates for DXF entity filtering.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct DxfPropertyFilter {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_contains: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub block_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color_index: Option<i16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hatch_pattern: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_closed: Option<bool>,
}

/// Paginated, filtered read-only DXF query request.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct DxfQueryRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit_override: Option<DxfDrawingUnits>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_drawing_fingerprint: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layer: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layers: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entity_types: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handles: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bbox: Option<DxfBboxQuery>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub property_filters: Option<DxfPropertyFilter>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<usize>,
    #[serde(skip)]
    pub tolerance: GeometricTolerance,
}

impl DxfQueryRequest {
    pub fn validate(&self) -> Result<(usize, usize), DxfError> {
        let offset = self.offset.unwrap_or(0);
        let limit = self.limit.unwrap_or(DEFAULT_DXF_QUERY_LIMIT);
        if limit == 0 || limit > MAX_DXF_QUERY_LIMIT {
            return Err(DxfError::InvalidQuery(format!(
                "query limit must be between 1 and {MAX_DXF_QUERY_LIMIT}, got {limit}"
            )));
        }
        if let Some(ref bbox) = self.bbox {
            bbox.validate()?;
        }
        Ok((offset, limit))
    }
}

/// Paginated, filtered read-only DXF query response.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DxfQueryResponse {
    pub drawing_fingerprint: String,
    pub file_size_bytes: u64,
    pub source_units: DxfDrawingUnits,
    pub coordinate_system: String,
    pub total_entities_in_drawing: usize,
    pub total_matched_entities: usize,
    pub offset: usize,
    pub limit: usize,
    pub returned_count: usize,
    pub has_more: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_offset: Option<usize>,
    pub layers_count: usize,
    pub counts_by_type: BTreeMap<String, usize>,
    pub matched_counts_by_type: BTreeMap<String, usize>,
    pub preservation: crate::raw_scan::DxfPreservationSummary,
    pub entities: Vec<DxfCadEntity>,
}

/// Request parameters for inspecting DXF layers, blocks, attributes, texts, dimensions, and hatches.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct DxfBlocksAndTextRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit_override: Option<DxfDrawingUnits>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_drawing_fingerprint: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layer: Option<String>,
    #[serde(default)]
    pub include_block_entities: bool,
    #[serde(default)]
    pub block_offset: Option<usize>,
    #[serde(default)]
    pub block_limit: Option<usize>,
    #[serde(default)]
    pub layer_offset: Option<usize>,
    #[serde(default)]
    pub layer_limit: Option<usize>,
    #[serde(skip)]
    pub tolerance: GeometricTolerance,
}

/// Structured report covering DXF layers, block definitions, nesting/cycle diagnostics,
/// and annotation/hatch summary counts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DxfBlocksAndTextReport {
    pub drawing_fingerprint: String,
    pub file_size_bytes: u64,
    pub source_units: DxfDrawingUnits,
    pub total_layers: usize,
    pub layers_returned: usize,
    pub layers_has_more: bool,
    pub layers: Vec<DxfLayerRecord>,
    pub total_blocks: usize,
    pub blocks_returned: usize,
    pub blocks_has_more: bool,
    pub blocks: Vec<DxfBlockDefinition>,
    pub cyclic_block_references: Vec<Vec<String>>,
    pub model_annotation_counts: BTreeMap<String, usize>,
}

pub struct LoadedDxfDocument {
    pub bytes: Vec<u8>,
    pub fingerprint: String,
    pub drawing: Drawing,
    pub raw_scan: RawDxfScan,
}

/// Loads a DXF file once, returning both `dxf::Drawing`, lossless `RawDxfScan`, and SHA-256 fingerprint.
pub fn load_dxf_document(path: impl AsRef<Path>) -> Result<LoadedDxfDocument, DxfError> {
    let bytes = fs::read(path.as_ref()).map_err(|e| {
        DxfError::ParseError(format!(
            "failed to read DXF '{}': {e}",
            path.as_ref().display()
        ))
    })?;
    let fingerprint = compute_bytes_sha256(&bytes);
    let raw_scan = scan_raw_dxf_bytes(&bytes);
    let mut cursor = Cursor::new(&bytes);
    let drawing = Drawing::load(&mut cursor)?;
    Ok(LoadedDxfDocument {
        bytes,
        fingerprint,
        drawing,
        raw_scan,
    })
}

fn check_fingerprint(expected: Option<&str>, actual: &str) -> Result<(), DxfError> {
    if let Some(exp) = expected {
        if !exp.eq_ignore_ascii_case(actual) {
            return Err(DxfError::StaleDrawingRevision {
                expected: exp.to_string(),
                actual: actual.to_string(),
            });
        }
    }
    Ok(())
}

/// Executes a bounded, paginated, filtered read-only query against a DXF file on disk.
pub fn query_dxf_entities(
    path: impl AsRef<Path>,
    request: &DxfQueryRequest,
) -> Result<DxfQueryResponse, DxfError> {
    let (offset, limit) = request.validate()?;
    let doc = load_dxf_document(path)?;
    check_fingerprint(
        request.expected_drawing_fingerprint.as_deref(),
        &doc.fingerprint,
    )?;

    let (source_units, scale) = resolve_drawing_units(&doc.drawing, request.unit_override)?;
    let tol = &request.tolerance;

    let layer_filter: Option<BTreeSet<String>> = {
        let mut set = BTreeSet::new();
        if let Some(ref l) = request.layer {
            set.insert(l.clone());
        }
        if let Some(ref ls) = request.layers {
            for l in ls {
                set.insert(l.clone());
            }
        }
        if set.is_empty() {
            None
        } else {
            Some(set)
        }
    };

    let type_filter: Option<BTreeSet<String>> = request.entity_types.as_ref().map(|ts| {
        ts.iter()
            .map(|t| t.trim().to_ascii_uppercase())
            .filter(|t| !t.is_empty())
            .collect()
    });

    let handle_filter: Option<BTreeSet<String>> = request.handles.as_ref().map(|hs| {
        hs.iter()
            .map(|h| {
                h.trim()
                    .trim_start_matches("0x")
                    .trim_start_matches("0X")
                    .to_ascii_uppercase()
            })
            .filter(|h| !h.is_empty())
            .collect()
    });

    let mut total_entities_in_drawing = 0usize;
    let mut total_matched_entities = 0usize;
    let mut counts_by_type: BTreeMap<String, usize> = BTreeMap::new();
    let mut matched_counts_by_type: BTreeMap<String, usize> = BTreeMap::new();
    let mut page_entities: Vec<DxfCadEntity> =
        Vec::with_capacity(limit.min(DEFAULT_DXF_QUERY_LIMIT));

    let layers_count = extract_layer_records(&doc.drawing, &doc.raw_scan).len();

    let mut consider_entity = |cad: DxfCadEntity| {
        total_entities_in_drawing += 1;
        *counts_by_type.entry(cad.entity_type.clone()).or_insert(0) += 1;

        if !matches_filters(
            &cad,
            layer_filter.as_ref(),
            type_filter.as_ref(),
            handle_filter.as_ref(),
            request.bbox.as_ref(),
            request.property_filters.as_ref(),
            tol,
        ) {
            return;
        }

        *matched_counts_by_type
            .entry(cad.entity_type.clone())
            .or_insert(0) += 1;

        let idx = total_matched_entities;
        total_matched_entities += 1;
        if idx >= offset && page_entities.len() < limit {
            page_entities.push(cad);
        }
    };

    for e in doc.drawing.entities() {
        let cad = convert_dxf_entity(e, scale, tol)?;
        if crate::raw_scan::classify_dxf_entity(&cad.entity_type, doc.raw_scan.is_ascii)
            == crate::raw_scan::DxfEntitySupportClass::UnsupportedRawPreserved
        {
            continue;
        }
        consider_entity(cad);
    }

    for h in &doc.raw_scan.model_hatches {
        let cad = convert_raw_hatch(h, scale, tol)?;
        consider_entity(cad);
    }

    for u in &doc.raw_scan.model_unsupported {
        let cad = convert_raw_preserved(u);
        consider_entity(cad);
    }

    let returned_count = page_entities.len();
    let has_more = offset.saturating_add(returned_count) < total_matched_entities;
    let next_offset = if has_more {
        Some(offset + returned_count)
    } else {
        None
    };

    Ok(DxfQueryResponse {
        drawing_fingerprint: doc.fingerprint,
        file_size_bytes: doc.bytes.len() as u64,
        source_units,
        coordinate_system: "SI_meters".to_string(),
        total_entities_in_drawing,
        total_matched_entities,
        offset,
        limit,
        returned_count,
        has_more,
        next_offset,
        layers_count,
        counts_by_type,
        matched_counts_by_type,
        preservation: doc.raw_scan.preservation,
        entities: page_entities,
    })
}

/// Inspects layers (visual & frozen/locked flags), blocks (plus cycle checks), and annotation/hatch summary.
pub fn inspect_dxf_blocks_and_text(
    path: impl AsRef<Path>,
    request: &DxfBlocksAndTextRequest,
) -> Result<DxfBlocksAndTextReport, DxfError> {
    let block_offset = request.block_offset.unwrap_or(0);
    let block_limit = request.block_limit.unwrap_or(200).clamp(1, 2000);
    let layer_offset = request.layer_offset.unwrap_or(0);
    let layer_limit = request.layer_limit.unwrap_or(500).clamp(1, 2000);

    let doc = load_dxf_document(path)?;
    check_fingerprint(
        request.expected_drawing_fingerprint.as_deref(),
        &doc.fingerprint,
    )?;

    let (source_units, scale) = resolve_drawing_units(&doc.drawing, request.unit_override)?;
    let tol = &request.tolerance;

    let all_layers = extract_layer_records(&doc.drawing, &doc.raw_scan);
    let total_layers = all_layers.len();
    let layers: Vec<DxfLayerRecord> = all_layers
        .into_iter()
        .skip(layer_offset)
        .take(layer_limit)
        .collect();
    let layers_returned = layers.len();
    let layers_has_more = layer_offset + layers_returned < total_layers;

    let all_blocks = extract_block_definitions(
        &doc.drawing,
        &doc.raw_scan,
        scale,
        tol,
        request.include_block_entities,
    )?;

    let mut cyclic_block_references = Vec::new();
    for b in &all_blocks {
        if let Err(DxfError::CyclicBlockReference { cycle_path }) =
            expand_block_hierarchy_checked(&all_blocks, &b.name, MAX_BLOCK_EXPANSION_DEPTH)
        {
            if !cyclic_block_references.contains(&cycle_path) {
                cyclic_block_references.push(cycle_path);
            }
        }
    }

    let filtered_blocks: Vec<DxfBlockDefinition> = match request.layer.as_deref() {
        Some(target_layer) => all_blocks
            .into_iter()
            .filter(|b| b.layer == target_layer)
            .collect(),
        None => all_blocks,
    };
    let total_blocks = filtered_blocks.len();
    let blocks: Vec<DxfBlockDefinition> = filtered_blocks
        .into_iter()
        .skip(block_offset)
        .take(block_limit)
        .collect();
    let blocks_returned = blocks.len();
    let blocks_has_more = block_offset + blocks_returned < total_blocks;

    let mut model_annotation_counts: BTreeMap<String, usize> = BTreeMap::new();
    for e in doc.drawing.entities() {
        let layer_ok = request
            .layer
            .as_deref()
            .is_none_or(|l| e.common.layer == l || (e.common.layer.is_empty() && l == "0"));
        if !layer_ok {
            continue;
        }
        let kind_key = match &e.specific {
            dxf::entities::EntityType::Text(_) => Some("TEXT"),
            dxf::entities::EntityType::MText(_) => Some("MTEXT"),
            dxf::entities::EntityType::Insert(_) => Some("INSERT"),
            dxf::entities::EntityType::Attribute(_) => Some("ATTRIB"),
            dxf::entities::EntityType::AttributeDefinition(_) => Some("ATTDEF"),
            dxf::entities::EntityType::RotatedDimension(_)
            | dxf::entities::EntityType::RadialDimension(_)
            | dxf::entities::EntityType::DiameterDimension(_)
            | dxf::entities::EntityType::AngularThreePointDimension(_)
            | dxf::entities::EntityType::OrdinateDimension(_) => Some("DIMENSION"),
            dxf::entities::EntityType::Spline(_) => Some("SPLINE"),
            dxf::entities::EntityType::Ellipse(_) => Some("ELLIPSE"),
            dxf::entities::EntityType::Face3D(_) => Some("3DFACE"),
            dxf::entities::EntityType::Polyline(p) if (p.flags & 8) != 0 => Some("3DPOLY"),
            _ => None,
        };
        if let Some(k) = kind_key {
            *model_annotation_counts.entry(k.to_string()).or_insert(0) += 1;
        }
    }
    let hatch_count = doc
        .raw_scan
        .model_hatches
        .iter()
        .filter(|h| request.layer.as_deref().is_none_or(|l| h.layer == l))
        .count();
    if hatch_count > 0 {
        model_annotation_counts.insert("HATCH".to_string(), hatch_count);
    }

    Ok(DxfBlocksAndTextReport {
        drawing_fingerprint: doc.fingerprint,
        file_size_bytes: doc.bytes.len() as u64,
        source_units,
        total_layers,
        layers_returned,
        layers_has_more,
        layers,
        total_blocks,
        blocks_returned,
        blocks_has_more,
        blocks,
        cyclic_block_references,
        model_annotation_counts,
    })
}

pub(crate) fn convert_raw_preserved(u: &RawPreservedEntity) -> DxfCadEntity {
    DxfCadEntity {
        handle: u.handle.clone(),
        entity_type: u.entity_type.clone(),
        layer: u.layer.clone(),
        color_index: None,
        coordinate_system: "WCS".to_string(),
        bbox: None,
        kind: DxfCadEntityKind::Unsupported {
            entity_type: u.entity_type.clone(),
            reason: format!(
                "Unsupported raw DXF entity '{}' preserved losslessly",
                u.entity_type
            ),
            raw_pairs: u.raw_pairs.clone(),
        },
    }
}

fn matches_filters(
    cad: &DxfCadEntity,
    layer_filter: Option<&BTreeSet<String>>,
    type_filter: Option<&BTreeSet<String>>,
    handle_filter: Option<&BTreeSet<String>>,
    bbox: Option<&DxfBboxQuery>,
    props: Option<&DxfPropertyFilter>,
    tol: &GeometricTolerance,
) -> bool {
    if let Some(lf) = layer_filter {
        if !lf.contains(&cad.layer) {
            return false;
        }
    }
    if let Some(tf) = type_filter {
        if !tf.contains(&cad.entity_type.to_ascii_uppercase()) {
            return false;
        }
    }
    if let Some(hf) = handle_filter {
        match &cad.handle {
            Some(h) if hf.contains(&h.to_ascii_uppercase()) => {}
            _ => return false,
        }
    }
    if let Some(b) = bbox {
        let Some(eb) = cad.bbox else {
            return false;
        };
        if !eb.intersects_xy(b.min_x_m, b.min_y_m, b.max_x_m, b.max_y_m, tol) {
            return false;
        }
        if let Some(min_z) = b.min_z_m {
            if eb.max.z.value() < min_z - tol.linear.value() {
                return false;
            }
        }
        if let Some(max_z) = b.max_z_m {
            if eb.min.z.value() > max_z + tol.linear.value() {
                return false;
            }
        }
    }
    if let Some(p) = props {
        if let Some(c) = p.color_index {
            if cad.color_index != Some(c) {
                return false;
            }
        }
        if let Some(ref bname) = p.block_name {
            match &cad.kind {
                DxfCadEntityKind::Insert { block_name, .. }
                | DxfCadEntityKind::Dimension { block_name, .. }
                    if block_name == bname => {}
                _ => return false,
            }
        }
        if let Some(ref pattern) = p.hatch_pattern {
            match &cad.kind {
                DxfCadEntityKind::Hatch { pattern_name, .. } if pattern_name == pattern => {}
                _ => return false,
            }
        }
        if let Some(closed) = p.is_closed {
            match &cad.kind {
                DxfCadEntityKind::LwPolyline { is_closed, .. }
                | DxfCadEntityKind::Polyline { is_closed, .. }
                | DxfCadEntityKind::Spline { is_closed, .. }
                    if *is_closed == closed => {}
                _ => return false,
            }
        }
        if let Some(ref needle) = p.text_contains {
            let nl = needle.to_ascii_lowercase();
            let hay = match &cad.kind {
                DxfCadEntityKind::Text { value, .. } => value.to_ascii_lowercase(),
                DxfCadEntityKind::MText {
                    raw_text,
                    plain_text,
                    ..
                } => format!("{} {}", raw_text, plain_text).to_ascii_lowercase(),
                DxfCadEntityKind::Attribute { tag, value, .. } => {
                    format!("{} {}", tag, value).to_ascii_lowercase()
                }
                DxfCadEntityKind::Attdef {
                    tag,
                    prompt,
                    default_value,
                    ..
                } => format!("{} {} {}", tag, prompt, default_value).to_ascii_lowercase(),
                DxfCadEntityKind::Dimension { override_text, .. } => {
                    override_text.as_deref().unwrap_or("").to_ascii_lowercase()
                }
                DxfCadEntityKind::Insert { attributes, .. } => attributes
                    .iter()
                    .map(|a| format!("{} {}", a.tag, a.value))
                    .collect::<Vec<_>>()
                    .join(" ")
                    .to_ascii_lowercase(),
                _ => return false,
            };
            if !hay.contains(&nl) {
                return false;
            }
        }
    }
    true
}
