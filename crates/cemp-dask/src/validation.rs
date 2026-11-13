//! Strict validation of DASK `engineering-v1` schema versions, units, numeric
//! finiteness, geometric constraints, and cross-entity referential integrity.

use crate::error::DaskError;
use crate::schema::{DaskMassEstimate, DaskModel, DaskSchemaVersion};
use std::collections::BTreeSet;

/// Validates a parsed `DaskModel` and returns its verified `DaskSchemaVersion`.
pub fn validate_dask_model(model: &DaskModel) -> Result<DaskSchemaVersion, DaskError> {
    let raw_version = model
        .schema_version
        .as_deref()
        .ok_or(DaskError::MissingSchemaVersion)?;
    let schema_version = DaskSchemaVersion::parse(raw_version)?;

    validate_units_and_coordinates(model)?;
    validate_numeric_finiteness_and_bounds(model)?;

    let level_ids = collect_unique_ids("level", model.levels.iter().map(|l| l.id.as_str()))?;
    let node_ids = collect_unique_ids("node", model.nodes.iter().map(|n| n.id.as_str()))?;
    let section_ids = collect_unique_ids("section", model.sections.iter().map(|s| s.id.as_str()))?;
    let col_line_ids = collect_unique_ids(
        "columnLine",
        model.column_lines.iter().map(|c| c.id.as_str()),
    )?;
    let part_ids = collect_unique_ids("part", model.parts.iter().map(|p| p.id.as_str()))?;
    let joint_ids = collect_unique_ids("joint", model.joints.iter().map(|j| j.id.as_str()))?;
    let stock_ids = collect_unique_ids("stock", model.stocks.iter().map(|s| s.id.as_str()))?;
    let record_ids = collect_unique_ids(
        "inputRecord",
        model.input_records.iter().map(|r| r.id.as_str()),
    )?;
    let _segment_ids = collect_unique_ids(
        "analysisSegment",
        model.analysis_segments.iter().map(|s| s.id.as_str()),
    )?;

    let _wall_ids = if let Some(walls) = &model.wall_assemblies {
        collect_unique_ids("wallAssembly", walls.iter().map(|w| w.id.as_str()))?
    } else {
        BTreeSet::new()
    };

    let plate_ids = if let Some(plates) = &model.floor_plates {
        collect_unique_ids("floorPlate", plates.iter().map(|p| p.id.as_str()))?
    } else {
        BTreeSet::new()
    };

    if let Some(gd) = &model.geometry_details {
        if let Some(base) = &gd.base {
            ensure_non_empty("geometryDetails.base", &base.id)?;
        }
        let _hw_ids = collect_unique_ids(
            "geometryDetails.hardware",
            gd.hardware.iter().map(|h| h.id.as_str()),
        )?;
        let _bridge_ids = collect_unique_ids(
            "geometryDetails.bridges",
            gd.bridges.iter().map(|b| b.id.as_str()),
        )?;
        let _opening_ids = collect_unique_ids(
            "geometryDetails.openings",
            gd.openings.iter().map(|o| o.id.as_str()),
        )?;
    }

    if let Some(drawing) = &model.drawing {
        let _ = collect_unique_ids(
            "drawing.gridAxes",
            drawing.grid_axes.iter().map(|a| a.id.as_str()),
        )?;
        let _ = collect_unique_ids(
            "drawing.sections",
            drawing.sections.iter().map(|s| s.id.as_str()),
        )?;
        let _ = collect_unique_ids(
            "drawing.details",
            drawing.details.iter().map(|d| d.id.as_str()),
        )?;
    }

    if let Some(relations) = &model.design_relations {
        let _ = collect_unique_ids("designRelation", relations.iter().map(|r| r.id.as_str()))?;
    }

    // Referential integrity checks
    for cl in &model.column_lines {
        for pid in &cl.part_ids {
            ensure_exists("columnLine", &cl.id, "part", pid, &part_ids)?;
        }
    }

    for part in &model.parts {
        if let Some(stock_id) = part.stock_id.as_deref() {
            ensure_exists("part", &part.id, "stock", stock_id, &stock_ids)?;
        }
        validate_mass_record("part", &part.id, &part.mass, &record_ids)?;

        match part.kind.as_str() {
            "rod" => {
                let node_a = part
                    .node_a
                    .as_deref()
                    .ok_or_else(|| DaskError::InvalidValue {
                        entity: "part",
                        id: part.id.clone(),
                        field: "nodeA".into(),
                        reason: "rod part requires nodeA".into(),
                    })?;
                let node_b = part
                    .node_b
                    .as_deref()
                    .ok_or_else(|| DaskError::InvalidValue {
                        entity: "part",
                        id: part.id.clone(),
                        field: "nodeB".into(),
                        reason: "rod part requires nodeB".into(),
                    })?;
                if node_a == node_b {
                    return Err(DaskError::InvalidValue {
                        entity: "part",
                        id: part.id.clone(),
                        field: "nodeB".into(),
                        reason: format!("zero-length rod references same node '{node_a}'"),
                    });
                }
                ensure_exists("part", &part.id, "node", node_a, &node_ids)?;
                ensure_exists("part", &part.id, "node", node_b, &node_ids)?;

                let sec_id = part
                    .section_id
                    .as_deref()
                    .ok_or_else(|| DaskError::InvalidValue {
                        entity: "part",
                        id: part.id.clone(),
                        field: "sectionId".into(),
                        reason: "rod part requires sectionId".into(),
                    })?;
                ensure_exists("part", &part.id, "section", sec_id, &section_ids)?;

                if let Some(cl_id) = part.column_line_id.as_deref() {
                    ensure_exists("part", &part.id, "columnLine", cl_id, &col_line_ids)?;
                }
                if let Some(end_a) = &part.end_a {
                    if let Some(jid) = end_a.joint_id.as_deref() {
                        ensure_exists("part", &part.id, "joint", jid, &joint_ids)?;
                    }
                }
                if let Some(end_b) = &part.end_b {
                    if let Some(jid) = end_b.joint_id.as_deref() {
                        ensure_exists("part", &part.id, "joint", jid, &joint_ids)?;
                    }
                }
            }
            "panel" => {
                if part.polygon_node_ids.len() < 3 {
                    return Err(DaskError::InvalidValue {
                        entity: "part",
                        id: part.id.clone(),
                        field: "polygonNodeIds".into(),
                        reason: "panel polygon must contain at least 3 nodes".into(),
                    });
                }
                for nid in &part.polygon_node_ids {
                    ensure_exists("part", &part.id, "node", nid, &node_ids)?;
                }
                for mid in &part.end_member_ids {
                    ensure_exists("part", &part.id, "part", mid, &part_ids)?;
                }
                for ce in &part.connection_edges {
                    ensure_exists("part", &part.id, "joint", &ce.joint_id, &joint_ids)?;
                }
                if let Some(jid) = part.joint_id.as_deref() {
                    ensure_exists("part", &part.id, "joint", jid, &joint_ids)?;
                }
            }
            other => {
                return Err(DaskError::InvalidValue {
                    entity: "part",
                    id: part.id.clone(),
                    field: "kind".into(),
                    reason: format!("unsupported part kind '{other}'"),
                });
            }
        }
    }

    for joint in &model.joints {
        for nid in &joint.node_ids {
            ensure_exists("joint", &joint.id, "node", nid, &node_ids)?;
        }
        for pid in &joint.part_ids {
            ensure_exists("joint", &joint.id, "part", pid, &part_ids)?;
        }
        for rid in &joint.behavior_record_ids {
            ensure_exists("joint", &joint.id, "inputRecord", rid, &record_ids)?;
        }
        validate_mass_record("joint", &joint.id, &joint.adhesive_mass, &record_ids)?;
    }

    for stock in &model.stocks {
        if let Some(rid) = stock.record_id.as_deref() {
            ensure_exists("stock", &stock.id, "inputRecord", rid, &record_ids)?;
        }
        validate_mass_record("stock", &stock.id, &stock.mass, &record_ids)?;
    }

    for seg in &model.analysis_segments {
        ensure_exists(
            "analysisSegment",
            &seg.id,
            "part",
            &seg.physical_part_id,
            &part_ids,
        )?;
    }

    if let Some(walls) = &model.wall_assemblies {
        for wa in walls {
            for pid in &wa.part_ids {
                ensure_exists("wallAssembly", &wa.id, "part", pid, &part_ids)?;
            }
            for jid in &wa.splice_joint_ids {
                ensure_exists("wallAssembly", &wa.id, "joint", jid, &joint_ids)?;
            }
        }
    }

    if let Some(plates) = &model.floor_plates {
        for fp in plates {
            ensure_exists("floorPlate", &fp.id, "level", &fp.level_id, &level_ids)?;
            for nid in &fp.polygon_node_ids {
                ensure_exists("floorPlate", &fp.id, "node", nid, &node_ids)?;
            }
            for mid in &fp.boundary_member_ids {
                ensure_exists("floorPlate", &fp.id, "part", mid, &part_ids)?;
            }
            for (chk_name, chk) in &fp.checks {
                if let Some(rid) = chk.record_id.as_deref() {
                    if !record_ids.contains(rid) {
                        return Err(DaskError::MissingReference {
                            entity: "floorPlate",
                            id: format!("{}.{chk_name}", fp.id),
                            target: "inputRecord",
                            target_id: rid.to_string(),
                        });
                    }
                }
            }
        }
    }

    if let Some(gd) = &model.geometry_details {
        for hw in &gd.hardware {
            if let Some(lid) = hw.level_id.as_deref() {
                ensure_exists("hardware", &hw.id, "level", lid, &level_ids)?;
            }
        }
        for br in &gd.bridges {
            ensure_exists("bridge", &br.id, "level", &br.from_level_id, &level_ids)?;
            ensure_exists("bridge", &br.id, "level", &br.to_level_id, &level_ids)?;
            for pid in &br.part_ids {
                ensure_exists("bridge", &br.id, "part", pid, &part_ids)?;
            }
        }
        for op in &gd.openings {
            ensure_exists(
                "opening",
                &op.id,
                "floorPlate",
                &op.floor_plate_id,
                &plate_ids,
            )?;
        }
    }

    if let Some(drawing) = &model.drawing {
        for detail in &drawing.details {
            for pid in &detail.part_ids {
                ensure_exists("drawing.detail", &detail.id, "part", pid, &part_ids)?;
            }
            if let Some(jid) = detail.joint_id.as_deref() {
                ensure_exists("drawing.detail", &detail.id, "joint", jid, &joint_ids)?;
            }
        }
    }

    if let Some(relations) = &model.design_relations {
        for rel in relations {
            for pid in &rel.scope.part_ids {
                ensure_exists("designRelation", &rel.id, "part", pid, &part_ids)?;
            }
            for clid in &rel.scope.column_line_ids {
                ensure_exists("designRelation", &rel.id, "columnLine", clid, &col_line_ids)?;
            }
            for jid in &rel.scope.joint_ids {
                ensure_exists("designRelation", &rel.id, "joint", jid, &joint_ids)?;
            }
            for lid in &rel.scope.level_ids {
                ensure_exists("designRelation", &rel.id, "level", lid, &level_ids)?;
            }
        }
    }

    Ok(schema_version)
}

fn validate_units_and_coordinates(model: &DaskModel) -> Result<(), DaskError> {
    if model.units.length != "mm" {
        return Err(DaskError::InvalidUnits {
            field: "units.length",
            expected: "mm",
            found: model.units.length.clone(),
        });
    }
    if model.units.mass != "g" {
        return Err(DaskError::InvalidUnits {
            field: "units.mass",
            expected: "g",
            found: model.units.mass.clone(),
        });
    }
    if model.units.angle != "deg" {
        return Err(DaskError::InvalidUnits {
            field: "units.angle",
            expected: "deg",
            found: model.units.angle.clone(),
        });
    }
    if model.coordinates.handedness != "right" {
        return Err(DaskError::InvalidCoordinateSystem {
            reason: format!(
                "expected right-handed coordinate system, found '{}'",
                model.coordinates.handedness
            ),
        });
    }
    if model.coordinates.vertical != "+Z" {
        return Err(DaskError::InvalidCoordinateSystem {
            reason: format!(
                "expected vertical '+Z', found '{}'",
                model.coordinates.vertical
            ),
        });
    }
    check_vec3_finite("coordinates", "root", "origin", model.coordinates.origin)?;
    Ok(())
}

fn validate_numeric_finiteness_and_bounds(model: &DaskModel) -> Result<(), DaskError> {
    for level in &model.levels {
        check_finite("level", &level.id, "zMm", level.z_mm)?;
        if let Some(az) = level.axis_z_mm {
            check_finite("level", &level.id, "axisZMm", az)?;
        }
    }
    for node in &model.nodes {
        check_vec3_finite("node", &node.id, "position", node.position)?;
    }
    for sec in &model.sections {
        check_positive("section", &sec.id, "breadthMm", sec.breadth_mm)?;
        check_positive("section", &sec.id, "depthMm", sec.depth_mm)?;
    }
    for part in &model.parts {
        validate_mass_numeric("part", &part.id, &part.mass)?;
        if let Some(rot) = part.section_rotation_deg {
            check_finite("part", &part.id, "sectionRotationDeg", rot)?;
        }
        if let Some(len) = part.cut_length_mm {
            check_positive("part", &part.id, "cutLengthMm", len)?;
        }
        if let Some(thk) = part.thickness_mm {
            check_positive("part", &part.id, "thicknessMm", thk)?;
        }
        if let Some(axes) = &part.local_axes {
            check_vec3_finite("part", &part.id, "localAxes.u", axes.u)?;
            check_vec3_finite("part", &part.id, "localAxes.v", axes.v)?;
            check_vec3_finite("part", &part.id, "localAxes.n", axes.n)?;
        }
        if let Some(grain) = part.grain_direction {
            check_vec3_finite("part", &part.id, "grainDirection", grain)?;
        }
        for (end_name, end_opt) in [("endA", &part.end_a), ("endB", &part.end_b)] {
            if let Some(end) = end_opt {
                if let Some(cp) = &end.cut_plane {
                    check_vec3_finite("part", &part.id, &format!("{end_name}.point"), cp.point)?;
                    check_vec3_finite("part", &part.id, &format!("{end_name}.normal"), cp.normal)?;
                }
            }
        }
    }
    for joint in &model.joints {
        validate_mass_numeric("joint", &joint.id, &joint.adhesive_mass)?;
    }
    for stock in &model.stocks {
        check_positive("stock", &stock.id, "lengthMm", stock.length_mm)?;
        check_positive("stock", &stock.id, "widthMm", stock.width_mm)?;
        check_positive("stock", &stock.id, "thicknessMm", stock.thickness_mm)?;
        validate_mass_numeric("stock", &stock.id, &stock.mass)?;
    }
    for rec in &model.input_records {
        if let Some(v) = rec.value {
            check_finite("inputRecord", &rec.id, "value", v)?;
        }
        if let Some([low, high]) = rec.range {
            check_finite("inputRecord", &rec.id, "range[0]", low)?;
            check_finite("inputRecord", &rec.id, "range[1]", high)?;
            if low > high {
                return Err(DaskError::InvalidValue {
                    entity: "inputRecord",
                    id: rec.id.clone(),
                    field: "range".into(),
                    reason: format!("lower bound {low} exceeds upper bound {high}"),
                });
            }
        }
    }
    for seg in &model.analysis_segments {
        check_finite("analysisSegment", &seg.id, "t0", seg.t0)?;
        check_finite("analysisSegment", &seg.id, "t1", seg.t1)?;
        if !(0.0..=1.0).contains(&seg.t0) || !(0.0..=1.0).contains(&seg.t1) || seg.t0 >= seg.t1 {
            return Err(DaskError::InvalidValue {
                entity: "analysisSegment",
                id: seg.id.clone(),
                field: "t0/t1".into(),
                reason: format!("requires 0 <= t0 < t1 <= 1, got [{}, {}]", seg.t0, seg.t1),
            });
        }
    }
    if let Some(gd) = &model.geometry_details {
        if let Some(base) = &gd.base {
            validate_physical_box("geometryDetails.base", base)?;
        }
        for hw in &gd.hardware {
            validate_physical_box("hardware", hw)?;
        }
        for op in &gd.openings {
            check_vec3_finite("opening", &op.id, "a", op.a)?;
            check_vec3_finite("opening", &op.id, "b", op.b)?;
            check_positive("opening", &op.id, "heightMm", op.height_mm)?;
        }
    }
    if let Some(drawing) = &model.drawing {
        for ax in &drawing.grid_axes {
            check_finite("drawing.gridAxis", &ax.id, "positionMm", ax.position_mm)?;
        }
        for sec in &drawing.sections {
            check_finite("drawing.section", &sec.id, "positionMm", sec.position_mm)?;
        }
        for det in &drawing.details {
            check_vec3_finite("drawing.detail", &det.id, "focusMm", det.focus_mm)?;
            check_positive("drawing.detail", &det.id, "windowMm[0]", det.window_mm[0])?;
            check_positive("drawing.detail", &det.id, "windowMm[1]", det.window_mm[1])?;
        }
    }
    Ok(())
}

fn validate_physical_box(
    entity: &'static str,
    box_item: &crate::schema::DaskPhysicalBox,
) -> Result<(), DaskError> {
    check_vec3_finite(entity, &box_item.id, "center", box_item.center)?;
    for (idx, val) in box_item.size_mm.iter().enumerate() {
        check_positive(
            entity,
            &box_item.id,
            match idx {
                0 => "sizeMm[0]",
                1 => "sizeMm[1]",
                _ => "sizeMm[2]",
            },
            *val,
        )?;
    }
    for (idx, row) in box_item.axes.iter().enumerate() {
        check_vec3_finite(
            entity,
            &box_item.id,
            match idx {
                0 => "axes[0]",
                1 => "axes[1]",
                _ => "axes[2]",
            },
            *row,
        )?;
    }
    Ok(())
}

fn validate_mass_numeric(
    entity: &'static str,
    id: &str,
    mass: &DaskMassEstimate,
) -> Result<(), DaskError> {
    if let Some(low) = mass.low_g {
        check_non_negative(entity, id, "mass.lowG", low)?;
    }
    if let Some(high) = mass.high_g {
        check_non_negative(entity, id, "mass.highG", high)?;
    }
    if let (Some(low), Some(high)) = (mass.low_g, mass.high_g) {
        if low > high {
            return Err(DaskError::InvalidValue {
                entity,
                id: id.to_string(),
                field: "mass".into(),
                reason: format!("lowG ({low}) exceeds highG ({high})"),
            });
        }
    }
    Ok(())
}

fn validate_mass_record(
    entity: &'static str,
    id: &str,
    mass: &DaskMassEstimate,
    record_ids: &BTreeSet<String>,
) -> Result<(), DaskError> {
    if let Some(rid) = mass.record_id.as_deref() {
        ensure_exists(entity, id, "inputRecord", rid, record_ids)?;
    }
    Ok(())
}

fn collect_unique_ids<'a>(
    entity: &'static str,
    iter: impl Iterator<Item = &'a str>,
) -> Result<BTreeSet<String>, DaskError> {
    let mut set = BTreeSet::new();
    for raw in iter {
        ensure_non_empty(entity, raw)?;
        if !set.insert(raw.to_string()) {
            return Err(DaskError::DuplicateId {
                entity,
                id: raw.to_string(),
            });
        }
    }
    Ok(set)
}

fn ensure_non_empty(entity: &'static str, id: &str) -> Result<(), DaskError> {
    if id.trim().is_empty() {
        return Err(DaskError::EmptyId { entity });
    }
    Ok(())
}

fn ensure_exists(
    entity: &'static str,
    id: &str,
    target: &'static str,
    target_id: &str,
    valid: &BTreeSet<String>,
) -> Result<(), DaskError> {
    if !valid.contains(target_id) {
        return Err(DaskError::MissingReference {
            entity,
            id: id.to_string(),
            target,
            target_id: target_id.to_string(),
        });
    }
    Ok(())
}

fn check_finite(entity: &'static str, id: &str, field: &str, v: f64) -> Result<(), DaskError> {
    if !v.is_finite() {
        return Err(DaskError::NonFiniteValue {
            entity,
            id: id.to_string(),
            field: field.to_string(),
        });
    }
    Ok(())
}

fn check_positive(entity: &'static str, id: &str, field: &str, v: f64) -> Result<(), DaskError> {
    check_finite(entity, id, field, v)?;
    if v <= 0.0 {
        return Err(DaskError::InvalidValue {
            entity,
            id: id.to_string(),
            field: field.to_string(),
            reason: format!("expected value > 0, got {v}"),
        });
    }
    Ok(())
}

fn check_non_negative(
    entity: &'static str,
    id: &str,
    field: &str,
    v: f64,
) -> Result<(), DaskError> {
    check_finite(entity, id, field, v)?;
    if v < 0.0 {
        return Err(DaskError::InvalidValue {
            entity,
            id: id.to_string(),
            field: field.to_string(),
            reason: format!("expected value >= 0, got {v}"),
        });
    }
    Ok(())
}

fn check_vec3_finite(
    entity: &'static str,
    id: &str,
    field: &str,
    vec3: [f64; 3],
) -> Result<(), DaskError> {
    for v in vec3 {
        check_finite(entity, id, field, v)?;
    }
    Ok(())
}
