use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::BufRead;

/// Explicit audit classification for every entity encountered in a DXF file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DxfEntitySupportClass {
    FullyStructured,
    StructuredWithRawSupplement,
    UnsupportedRawPreserved,
    UnsupportedMutationBlocking,
}

fn default_true() -> bool {
    true
}

/// Summary of DXF entity preservation and mutation eligibility.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DxfPreservationSummary {
    pub format: String,
    pub total_encountered_entities: usize,
    pub fully_structured_count: usize,
    pub raw_preserved_count: usize,
    pub unsupported_blocking_count: usize,
    pub mutation_eligible: bool,
    pub lossless: bool,
    #[serde(default = "default_true")]
    pub order_preserved: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
}

/// Ordered standalone entity slot recorded during a raw ASCII DXF scan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DxfOrderedEntityToken {
    pub sequence_index: usize,
    pub entity_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handle: Option<String>,
    pub support_class: DxfEntitySupportClass,
}

/// Single DXF group code + raw string value pair preserved for lossless entity round-trip.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DxfRawCodePair {
    pub code: i32,
    pub value: String,
}

/// Raw DXF layer table flags missing from `dxf` 0.6.2's `tables::Layer` struct.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RawLayerMeta {
    pub flags: i32,
    pub is_frozen: bool,
    pub is_locked: bool,
    pub color_raw: Option<i16>,
    pub is_on: bool,
    pub linetype: Option<String>,
    pub lineweight_raw: Option<i16>,
}

/// Parsed raw `HATCH` entity extracted from ASCII DXF code pairs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RawHatchEntity {
    pub handle: Option<String>,
    pub layer: String,
    pub color_index: Option<i16>,
    pub pattern_name: String,
    pub solid_fill: bool,
    pub associative: bool,
    pub hatch_style: i32,
    pub angle_deg: f64,
    pub scale_or_spacing: f64,
    pub elevation_raw: f64,
    pub normal: [f64; 3],
    pub boundary_loop_count: usize,
    pub seed_point_count: usize,
    /// Raw coordinate bounds in DXF drawing units (before unit scaling).
    pub raw_bounds: Option<([f64; 3], [f64; 3])>,
    pub in_block_name: Option<String>,
    #[serde(default)]
    pub sequence_index: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prev_entity_handle: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_entity_handle: Option<String>,
    pub raw_pairs: Vec<DxfRawCodePair>,
}

/// Lossless raw record for any entity inside `ENTITIES` or `BLOCKS` that is unsupported
/// or partially handled by `dxf` 0.6.2 / `cemp-dxf` structured builders.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RawPreservedEntity {
    pub entity_type: String,
    pub handle: Option<String>,
    pub layer: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner_handle: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub in_block_name: Option<String>,
    #[serde(default)]
    pub sequence_index: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prev_entity_handle: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_entity_handle: Option<String>,
    pub raw_pairs: Vec<DxfRawCodePair>,
}

/// Result of a single-pass raw DXF scan.
#[derive(Debug, Clone, Default)]
pub struct RawDxfScan {
    pub is_ascii: bool,
    pub is_binary: bool,
    pub layer_flags: BTreeMap<String, RawLayerMeta>,
    pub model_hatches: Vec<RawHatchEntity>,
    pub block_hatches: BTreeMap<String, Vec<RawHatchEntity>>,
    pub model_unsupported: Vec<RawPreservedEntity>,
    pub block_unsupported: BTreeMap<String, Vec<RawPreservedEntity>>,
    pub model_entity_order: Vec<DxfOrderedEntityToken>,
    pub block_entity_order: BTreeMap<String, Vec<DxfOrderedEntityToken>>,
    pub preservation: DxfPreservationSummary,
}

pub fn compute_bytes_sha256(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex::encode(hasher.finalize())
}

/// Deterministic entity support classification used to decide structured modeling vs
/// lossless raw preservation vs mutation blocking.
pub fn classify_dxf_entity(entity_type: &str, is_ascii: bool) -> DxfEntitySupportClass {
    if !is_ascii {
        return DxfEntitySupportClass::UnsupportedMutationBlocking;
    }
    match entity_type.to_ascii_uppercase().as_str() {
        "LINE" | "CIRCLE" | "ARC" | "LWPOLYLINE" | "POLYLINE" | "3DPOLY" | "VERTEX" | "SEQEND"
        | "TEXT" | "MTEXT" | "INSERT" | "ATTRIB" | "ATTDEF" | "POINT" | "RAY" | "XLINE"
        | "SOLID" => DxfEntitySupportClass::FullyStructured,
        "HATCH" | "DIMENSION" | "SPLINE" | "ELLIPSE" | "3DFACE" => {
            DxfEntitySupportClass::StructuredWithRawSupplement
        }
        // Recognized-but-unhandled (3DSOLID, ACAD_PROXY_ENTITY, BODY, REGION, WIPEOUT,
        // LEADER, MLINE, etc.) AND unrecognized (MULTILEADER, AEC custom entities):
        _ => DxfEntitySupportClass::UnsupportedRawPreserved,
    }
}

pub fn scan_raw_dxf_bytes(bytes: &[u8]) -> RawDxfScan {
    if bytes.starts_with(b"AutoCAD Binary DXF") {
        return RawDxfScan {
            is_ascii: false,
            is_binary: true,
            preservation: DxfPreservationSummary {
                format: "binary".to_string(),
                total_encountered_entities: 0,
                fully_structured_count: 0,
                raw_preserved_count: 0,
                unsupported_blocking_count: 1,
                mutation_eligible: false,
                lossless: false,
                order_preserved: false,
                warnings: vec![
                    "Binary DXF detected: raw entity preservation is not implemented for binary DXF; mutation/export is blocked fail-closed to prevent silent data loss.".to_string(),
                ],
            },
            ..Default::default()
        };
    }

    let mut scan = RawDxfScan {
        is_ascii: true,
        is_binary: false,
        preservation: DxfPreservationSummary {
            format: "ascii".to_string(),
            mutation_eligible: true,
            lossless: true,
            order_preserved: true,
            ..Default::default()
        },
        ..Default::default()
    };

    let mut cursor = std::io::Cursor::new(bytes);
    let mut code_line = String::new();
    let mut val_line = String::new();

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Section {
        None,
        Tables,
        Blocks,
        Entities,
        Other,
    }

    let mut section = Section::None;
    let mut in_layer_table = false;
    let mut current_layer: Option<(String, RawLayerMeta)> = None;
    let mut current_block_name: Option<String> = None;
    let mut current_entity_type: Option<String> = None;
    let mut current_entity_pairs: Vec<DxfRawCodePair> = Vec::new();
    let mut expecting_section_name = false;
    let mut expecting_table_name = false;

    let flush_layer = |current: &mut Option<(String, RawLayerMeta)>,
                       map: &mut BTreeMap<String, RawLayerMeta>| {
        if let Some((name, meta)) = current.take() {
            if !name.is_empty() {
                map.insert(name, meta);
            }
        }
    };

    let flush_entity = |section: Section,
                        block_name: &Option<String>,
                        etype: &mut Option<String>,
                        pairs: &mut Vec<DxfRawCodePair>,
                        scan: &mut RawDxfScan| {
        let Some(entity_type) = etype.take() else {
            pairs.clear();
            return;
        };
        let taken_pairs = std::mem::take(pairs);
        let upper = entity_type.to_ascii_uppercase();
        if section != Section::Entities && section != Section::Blocks {
            return;
        }
        // VERTEX/SEQEND/ATTRIB belong to parent POLYLINE/INSERT containers, not standalone entity slots.
        let is_subentity = matches!(upper.as_str(), "VERTEX" | "SEQEND" | "ATTRIB");
        if !matches!(upper.as_str(), "VERTEX" | "SEQEND") {
            scan.preservation.total_encountered_entities += 1;
        }

        let extracted_handle = taken_pairs.iter().find_map(|p| {
            let trimmed = p.value.trim();
            if p.code == 5 && !trimmed.is_empty() {
                let norm = trimmed.trim_start_matches('0');
                Some(if norm.is_empty() {
                    "0".to_string()
                } else {
                    norm.to_ascii_uppercase()
                })
            } else {
                None
            }
        });

        let support_class = classify_dxf_entity(&upper, scan.is_ascii);

        let sequence_index = if !is_subentity {
            if section == Section::Blocks {
                if let Some(ref bname) = block_name {
                    let list = scan.block_entity_order.entry(bname.clone()).or_default();
                    let seq = list.len();
                    list.push(DxfOrderedEntityToken {
                        sequence_index: seq,
                        entity_type: upper.clone(),
                        handle: extracted_handle.clone(),
                        support_class,
                    });
                    seq
                } else {
                    usize::MAX
                }
            } else {
                let seq = scan.model_entity_order.len();
                scan.model_entity_order.push(DxfOrderedEntityToken {
                    sequence_index: seq,
                    entity_type: upper.clone(),
                    handle: extracted_handle.clone(),
                    support_class,
                });
                seq
            }
        } else {
            usize::MAX
        };

        if upper == "HATCH" {
            let mut hatch = parse_raw_hatch(taken_pairs, block_name.clone());
            hatch.sequence_index = sequence_index;
            scan.preservation.raw_preserved_count += 1;
            if section == Section::Blocks {
                if let Some(bname) = block_name {
                    scan.block_hatches
                        .entry(bname.clone())
                        .or_default()
                        .push(hatch);
                }
            } else {
                scan.model_hatches.push(hatch);
            }
            return;
        }

        match support_class {
            DxfEntitySupportClass::FullyStructured
            | DxfEntitySupportClass::StructuredWithRawSupplement => {
                if !matches!(upper.as_str(), "VERTEX" | "SEQEND") {
                    scan.preservation.fully_structured_count += 1;
                }
            }
            DxfEntitySupportClass::UnsupportedRawPreserved => {
                scan.preservation.raw_preserved_count += 1;
                let mut handle = None;
                let mut owner_handle = None;
                let mut layer = "0".to_string();
                for p in &taken_pairs {
                    match p.code {
                        5 if !p.value.is_empty() => handle = Some(p.value.to_ascii_uppercase()),
                        330 if !p.value.is_empty() => {
                            owner_handle = Some(p.value.to_ascii_uppercase())
                        }
                        8 if !p.value.is_empty() => layer = p.value.clone(),
                        _ => {}
                    }
                }
                let preserved = RawPreservedEntity {
                    entity_type: upper,
                    handle,
                    layer,
                    owner_handle,
                    in_block_name: block_name.clone(),
                    sequence_index,
                    prev_entity_handle: None,
                    next_entity_handle: None,
                    raw_pairs: taken_pairs,
                };
                if section == Section::Blocks {
                    if let Some(bname) = block_name {
                        scan.block_unsupported
                            .entry(bname.clone())
                            .or_default()
                            .push(preserved);
                    } else {
                        scan.preservation.unsupported_blocking_count += 1;
                        scan.preservation.lossless = false;
                        scan.preservation.mutation_eligible = false;
                        scan.preservation.warnings.push(
                            "Encountered unsupported entity inside BLOCKS without active block name."
                                .into(),
                        );
                    }
                } else {
                    scan.model_unsupported.push(preserved);
                }
            }
            DxfEntitySupportClass::UnsupportedMutationBlocking => {
                scan.preservation.unsupported_blocking_count += 1;
                scan.preservation.lossless = false;
                scan.preservation.mutation_eligible = false;
            }
        }
    };

    loop {
        code_line.clear();
        let n1 = match cursor.read_line(&mut code_line) {
            Ok(n) => n,
            Err(_) => break,
        };
        if n1 == 0 {
            break;
        }
        val_line.clear();
        let n2 = match cursor.read_line(&mut val_line) {
            Ok(n) => n,
            Err(_) => break,
        };
        if n2 == 0 {
            break;
        }

        let Ok(code) = code_line.trim().parse::<i32>() else {
            continue;
        };
        let val = val_line.trim_end_matches(['\r', '\n']).to_string();

        if code == 0 {
            flush_entity(
                section,
                &current_block_name,
                &mut current_entity_type,
                &mut current_entity_pairs,
                &mut scan,
            );
            flush_layer(&mut current_layer, &mut scan.layer_flags);
            expecting_section_name = false;
            expecting_table_name = false;

            let upper_val = val.trim().to_ascii_uppercase();
            if upper_val == "SECTION" {
                expecting_section_name = true;
                continue;
            }
            if upper_val == "ENDSEC" {
                section = Section::None;
                in_layer_table = false;
                current_block_name = None;
                continue;
            }
            if upper_val == "EOF" {
                break;
            }

            match section {
                Section::Tables => {
                    if upper_val == "TABLE" {
                        in_layer_table = false;
                        expecting_table_name = true;
                    } else if upper_val == "ENDTAB" {
                        in_layer_table = false;
                    } else if in_layer_table && upper_val == "LAYER" {
                        current_layer = Some((
                            String::new(),
                            RawLayerMeta {
                                is_on: true,
                                ..Default::default()
                            },
                        ));
                    }
                }
                Section::Blocks => {
                    if upper_val == "BLOCK" {
                        current_block_name = Some(String::new());
                    } else if upper_val == "ENDBLK" {
                        current_block_name = None;
                    } else {
                        current_entity_type = Some(upper_val);
                    }
                }
                Section::Entities => {
                    current_entity_type = Some(upper_val);
                }
                _ => {}
            }
            continue;
        }

        if expecting_section_name && code == 2 {
            expecting_section_name = false;
            section = match val.trim().to_ascii_uppercase().as_str() {
                "TABLES" => Section::Tables,
                "BLOCKS" => Section::Blocks,
                "ENTITIES" => Section::Entities,
                _ => Section::Other,
            };
            continue;
        }

        if expecting_table_name && code == 2 {
            expecting_table_name = false;
            in_layer_table = val.trim().eq_ignore_ascii_case("LAYER");
            continue;
        }

        if let Some((ref mut layer_name, ref mut meta)) = current_layer {
            match code {
                2 => *layer_name = val.trim().to_string(),
                70 => {
                    if let Ok(flags) = val.trim().parse::<i32>() {
                        meta.flags = flags;
                        meta.is_frozen = (flags & 1) != 0;
                        meta.is_locked = (flags & 4) != 0;
                    }
                }
                62 => {
                    if let Ok(c) = val.trim().parse::<i16>() {
                        meta.color_raw = Some(c);
                        meta.is_on = c >= 0;
                    }
                }
                6 => meta.linetype = Some(val.trim().to_string()),
                370 => {
                    if let Ok(lw) = val.trim().parse::<i16>() {
                        meta.lineweight_raw = Some(lw);
                    }
                }
                _ => {}
            }
            continue;
        }

        if section == Section::Blocks && current_entity_type.is_none() {
            if let Some(ref mut bname) = current_block_name {
                if bname.is_empty() && code == 2 {
                    *bname = val.trim().to_string();
                }
            }
            continue;
        }

        if current_entity_type.is_some() {
            current_entity_pairs.push(DxfRawCodePair { code, value: val });
        }
    }

    flush_entity(
        section,
        &current_block_name,
        &mut current_entity_type,
        &mut current_entity_pairs,
        &mut scan,
    );
    flush_layer(&mut current_layer, &mut scan.layer_flags);

    populate_neighbor_handles(
        &scan.model_entity_order,
        &mut scan.model_hatches,
        &mut scan.model_unsupported,
    );
    for (bname, order) in &scan.block_entity_order {
        let bh = scan.block_hatches.entry(bname.clone()).or_default();
        let bu = scan.block_unsupported.entry(bname.clone()).or_default();
        populate_neighbor_handles(order, bh, bu);
    }

    scan
}

fn populate_neighbor_handles(
    order: &[DxfOrderedEntityToken],
    hatches: &mut [RawHatchEntity],
    unsupported: &mut [RawPreservedEntity],
) {
    let find_neighbors = |seq: usize| -> (Option<String>, Option<String>) {
        if seq == usize::MAX || seq >= order.len() {
            return (None, None);
        }
        let prev = order[..seq].iter().rev().find_map(|tok| tok.handle.clone());
        let next = order[seq + 1..].iter().find_map(|tok| tok.handle.clone());
        (prev, next)
    };
    for h in hatches {
        let (prev, next) = find_neighbors(h.sequence_index);
        h.prev_entity_handle = prev;
        h.next_entity_handle = next;
    }
    for u in unsupported {
        let (prev, next) = find_neighbors(u.sequence_index);
        u.prev_entity_handle = prev;
        u.next_entity_handle = next;
    }
}

fn parse_raw_hatch(pairs: Vec<DxfRawCodePair>, in_block_name: Option<String>) -> RawHatchEntity {
    let mut handle = None;
    let mut layer = "0".to_string();
    let mut color_index = None;
    let mut pattern_name = "SOLID".to_string();
    let mut solid_fill = false;
    let mut associative = false;
    let mut hatch_style = 0;
    let mut angle_deg = 0.0;
    let mut scale_or_spacing = 1.0;
    let mut elevation_raw = 0.0;
    let mut normal = [0.0, 0.0, 1.0];
    let mut boundary_loop_count = 0usize;
    let mut seed_point_count = 0usize;

    let mut cur_x: Option<f64> = None;
    let mut cur_y: Option<f64> = None;
    let mut min_pt = [f64::INFINITY; 3];
    let mut max_pt = [f64::NEG_INFINITY; 3];
    let mut any_pt = false;
    let mut seen_base_elevation = false;

    let record_xy = |x: f64,
                     y: f64,
                     z: f64,
                     min_pt: &mut [f64; 3],
                     max_pt: &mut [f64; 3],
                     any_pt: &mut bool| {
        if x.is_finite() && y.is_finite() && z.is_finite() {
            *any_pt = true;
            min_pt[0] = min_pt[0].min(x);
            min_pt[1] = min_pt[1].min(y);
            min_pt[2] = min_pt[2].min(z);
            max_pt[0] = max_pt[0].max(x);
            max_pt[1] = max_pt[1].max(y);
            max_pt[2] = max_pt[2].max(z);
        }
    };

    for p in &pairs {
        let v = p.value.trim();
        match p.code {
            5 if !v.is_empty() => handle = Some(v.to_ascii_uppercase()),
            8 if !v.is_empty() => layer = v.to_string(),
            62 => {
                if let Ok(c) = v.parse::<i16>() {
                    if c != 256 {
                        color_index = Some(c);
                    }
                }
            }
            2 => pattern_name = v.to_string(),
            70 => {
                if let Ok(flag) = v.parse::<i32>() {
                    solid_fill = flag != 0;
                }
            }
            71 => {
                if let Ok(flag) = v.parse::<i32>() {
                    associative = flag != 0;
                }
            }
            75 => {
                if let Ok(s) = v.parse::<i32>() {
                    hatch_style = s;
                }
            }
            52 => {
                if let Ok(a) = v.parse::<f64>() {
                    if a.is_finite() {
                        angle_deg = a;
                    }
                }
            }
            41 => {
                if let Ok(s) = v.parse::<f64>() {
                    if s.is_finite() {
                        scale_or_spacing = s;
                    }
                }
            }
            91 => {
                if let Ok(n) = v.parse::<usize>() {
                    boundary_loop_count = n;
                }
            }
            98 => {
                if let Ok(n) = v.parse::<usize>() {
                    seed_point_count = n;
                }
            }
            30 => {
                if let Ok(z) = v.parse::<f64>() {
                    if z.is_finite() && !seen_base_elevation {
                        elevation_raw = z;
                        seen_base_elevation = true;
                    }
                }
            }
            210 => {
                if let Ok(nx) = v.parse::<f64>() {
                    if nx.is_finite() {
                        normal[0] = nx;
                    }
                }
            }
            220 => {
                if let Ok(ny) = v.parse::<f64>() {
                    if ny.is_finite() {
                        normal[1] = ny;
                    }
                }
            }
            230 => {
                if let Ok(nz) = v.parse::<f64>() {
                    if nz.is_finite() {
                        normal[2] = nz;
                    }
                }
            }
            10 => {
                if let (Some(x), Some(y)) = (cur_x.take(), cur_y.take()) {
                    record_xy(x, y, elevation_raw, &mut min_pt, &mut max_pt, &mut any_pt);
                }
                if let Ok(x) = v.parse::<f64>() {
                    cur_x = Some(x);
                }
            }
            20 => {
                if let Ok(y) = v.parse::<f64>() {
                    cur_y = Some(y);
                    if let (Some(x), Some(y2)) = (cur_x.take(), cur_y.take()) {
                        record_xy(x, y2, elevation_raw, &mut min_pt, &mut max_pt, &mut any_pt);
                    }
                }
            }
            11 => {
                if let Ok(x) = v.parse::<f64>() {
                    cur_x = Some(x);
                }
            }
            21 => {
                if let Ok(y) = v.parse::<f64>() {
                    if let Some(x) = cur_x.take() {
                        record_xy(x, y, elevation_raw, &mut min_pt, &mut max_pt, &mut any_pt);
                    }
                }
            }
            _ => {}
        }
    }
    if let (Some(x), Some(y)) = (cur_x, cur_y) {
        record_xy(x, y, elevation_raw, &mut min_pt, &mut max_pt, &mut any_pt);
    }

    let raw_bounds = if any_pt && min_pt.iter().all(|v| v.is_finite()) {
        Some((min_pt, max_pt))
    } else {
        None
    };

    RawHatchEntity {
        handle,
        layer,
        color_index,
        pattern_name,
        solid_fill,
        associative,
        hatch_style,
        angle_deg,
        scale_or_spacing,
        elevation_raw,
        normal,
        boundary_loop_count,
        seed_point_count,
        raw_bounds,
        in_block_name,
        sequence_index: 0,
        prev_entity_handle: None,
        next_entity_handle: None,
        raw_pairs: pairs,
    }
}
