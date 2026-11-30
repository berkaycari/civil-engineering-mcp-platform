use crate::converter::DaskIntermediateModel;
use crate::{DaskEntityIdMap, DaskEntityKind, DaskError};
use cemp_structural::{ExcitationAxis, ExtendedStructuralModel};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) fn span_axis(x: f64, y: f64) -> Option<ExcitationAxis> {
    if x > y * 1.15 {
        Some(ExcitationAxis::GlobalX)
    } else if y > x * 1.15 {
        Some(ExcitationAxis::GlobalY)
    } else {
        None
    }
}

pub(crate) fn bridge_excitation_axis(
    inter: &DaskIntermediateModel,
) -> Result<Option<ExcitationAxis>, DaskError> {
    let Some(geometry) = &inter.geometry_details else {
        return Ok(None);
    };
    let rods: BTreeMap<_, _> = inter
        .rods
        .iter()
        .map(|rod| (rod.dask_id.as_str(), rod))
        .collect();
    let nodes: BTreeMap<_, _> = inter
        .nodes
        .iter()
        .map(|node| (node.cemp_id, node.position_m))
        .collect();
    let mut result = None;
    for bridge in &geometry.bridges {
        let mut min = [f64::INFINITY; 2];
        let mut max = [f64::NEG_INFINITY; 2];
        for id in &bridge.part_ids {
            let Some(rod) = rods.get(id.as_str()) else {
                continue;
            };
            for id in [rod.node_a_cemp_id, rod.node_b_cemp_id] {
                for i in 0..2 {
                    let value = nodes[&id][i].value();
                    min[i] = min[i].min(value);
                    max[i] = max[i].max(value);
                }
            }
        }
        let axis = span_axis(max[0] - min[0], max[1] - min[1]);
        if axis.is_none() || result.is_some_and(|existing| Some(existing) != axis) {
            return Err(DaskError::InvalidValue {
                entity: "bridge",
                id: bridge.id.clone(),
                field: "partIds".into(),
                reason:
                    "Bridge geometry must establish a common horizontal SAP2000 excitation axis"
                        .into(),
            });
        }
        result = axis;
    }
    Ok(result)
}

/// Ordered node stations on the source rod axes, including both ends.
pub(crate) fn rod_stations(
    inter: &DaskIntermediateModel,
    ids: &DaskEntityIdMap,
) -> Result<BTreeMap<u32, Vec<(u32, f64)>>, DaskError> {
    let coordinates: BTreeMap<_, _> = inter
        .nodes
        .iter()
        .map(|n| (n.cemp_id, n.position_m.map(|x| x.value())))
        .collect();
    let mut output = BTreeMap::new();
    for rod in &inter.rods {
        let Some(values) = rod.extra_fields.get("analysisStationNodeIds") else {
            continue;
        };
        let invalid = |reason: String| DaskError::InvalidValue {
            entity: "rod",
            id: rod.dask_id.clone(),
            field: "analysisStationNodeIds".into(),
            reason,
        };
        let names: Vec<String> =
            serde_json::from_value(values.clone()).map_err(|e| invalid(e.to_string()))?;
        let a = coordinates[&rod.node_a_cemp_id];
        let b = coordinates[&rod.node_b_cemp_id];
        let direction: [f64; 3] = std::array::from_fn(|i| b[i] - a[i]);
        let length_sq: f64 = direction.iter().map(|x| x * x).sum();
        let mut stations = vec![(rod.node_a_cemp_id, 0.0), (rod.node_b_cemp_id, 1.0)];
        for name in names {
            let node = ids
                .get_cemp_id(DaskEntityKind::Node, &name)
                .ok_or_else(|| invalid(format!("Unknown station '{name}'")))?;
            let point = coordinates[&node];
            let t = (0..3)
                .map(|i| (point[i] - a[i]) * direction[i])
                .sum::<f64>()
                / length_sq;
            let off_axis_sq: f64 = (0..3)
                .map(|i| (point[i] - a[i] - t * direction[i]).powi(2))
                .sum();
            if !(0.0 < t && t < 1.0 && off_axis_sq <= 1e-18) {
                return Err(invalid(format!(
                    "Station '{name}' must be on the open rod axis"
                )));
            }
            stations.push((node, t));
        }
        stations.sort_by(|a, b| a.1.total_cmp(&b.1));
        if stations
            .windows(2)
            .any(|pair| (pair[1].1 - pair[0].1) * length_sq.sqrt() <= 1e-9)
        {
            return Err(invalid(
                "Rod stations coincide or collapse a segment".into(),
            ));
        }
        if stations.len() > 2 {
            output.insert(rod.cemp_member_id, stations);
        }
    }
    Ok(output)
}

pub(crate) fn split_rods(
    stations_by_member: &BTreeMap<u32, Vec<(u32, f64)>>,
    model: &mut ExtendedStructuralModel,
) -> BTreeMap<u32, Vec<u32>> {
    let base = &mut model.base;
    let mut member_id = base.members.iter().map(|m| m.id).max().unwrap_or_default();
    let mut line_id = base.lines.iter().map(|l| l.id).max().unwrap_or_default();
    let line_index: BTreeMap<_, _> = base
        .lines
        .iter()
        .enumerate()
        .map(|(i, l)| (l.id, i))
        .collect();
    let mut extra_members = Vec::new();
    let mut extra_lines = Vec::new();
    let mut segments_by_member = BTreeMap::new();
    for member in &mut base.members {
        let Some(stations) = stations_by_member.get(&member.id) else {
            continue;
        };
        let original = member.clone();
        let line = &mut base.lines[line_index[&member.line_id]];
        let mut ids = vec![member.id];
        line.node_ids = vec![stations[0].0, stations[1].0];
        member.end_hinge_id = None;
        for (i, pair) in stations[1..].windows(2).enumerate() {
            member_id += 1;
            line_id += 1;
            extra_lines.push(cemp_structural::StructuralLine {
                id: line_id,
                node_ids: vec![pair[0].0, pair[1].0],
                ..line.clone()
            });
            extra_members.push(cemp_structural::StructuralMember {
                id: member_id,
                line_id,
                start_hinge_id: None,
                end_hinge_id: if i + 3 == stations.len() {
                    original.end_hinge_id
                } else {
                    None
                },
                ..original.clone()
            });
            ids.push(member_id);
        }
        segments_by_member.insert(member.id, ids);
    }
    base.lines.extend(extra_lines);
    base.members.extend(extra_members);
    segments_by_member
}

fn representative(aliases: &BTreeMap<u32, u32>, mut node: u32) -> u32 {
    while let Some(&existing) = aliases.get(&node) {
        node = existing;
    }
    node
}

/// Collapse only explicitly attested coincident analysis nodes. The original ID
/// map and part geometry are preserved. The returned aliases identify the solver nodes.
pub(crate) fn apply_rigid_contacts(
    inter: &DaskIntermediateModel,
    ids: &DaskEntityIdMap,
    model: &mut ExtendedStructuralModel,
    stations: &BTreeMap<u32, Vec<(u32, f64)>>,
) -> Result<BTreeMap<u32, u32>, DaskError> {
    let mut part_nodes = BTreeMap::new();
    for rod in &inter.rods {
        part_nodes.insert(
            rod.dask_id.as_str(),
            stations
                .get(&rod.cemp_member_id)
                .map(|rows| rows.iter().map(|(node, _)| *node).collect())
                .unwrap_or_else(|| BTreeSet::from([rod.node_a_cemp_id, rod.node_b_cemp_id])),
        );
    }
    for panel in inter.wall_panels.iter().chain(&inter.gusset_panels) {
        part_nodes.insert(
            panel.dask_id.as_str(),
            panel.polygon_node_cemp_ids.iter().copied().collect(),
        );
    }
    let coordinates: BTreeMap<_, _> = model
        .base
        .nodes
        .iter()
        .map(|node| (node.id, [node.x.value(), node.y.value(), node.z.value()]))
        .collect();
    let mut aliases = BTreeMap::<u32, u32>::new();
    let mut offsets = Vec::new();
    for joint in &inter.joints {
        for (field, is_offset) in [("rigidNodePairs", false), ("rigidOffsetNodePairs", true)] {
            let Some(pairs) = joint.extra_fields.get(field) else {
                continue;
            };
            let invalid = |reason: String| DaskError::InvalidValue {
                entity: "joint",
                id: joint.dask_id.clone(),
                field: field.into(),
                reason,
            };
            let pairs: Vec<[String; 2]> =
                serde_json::from_value(pairs.clone()).map_err(|e| invalid(e.to_string()))?;
            if pairs.is_empty() {
                return Err(invalid("At least one pair is required".into()));
            }
            for [left, right] in pairs {
                let find = |source: &str| -> Result<u32, DaskError> {
                    if !joint.node_dask_ids.iter().any(|id| id == source) {
                        return Err(invalid(format!(
                            "Node '{source}' is absent from joint nodeIds"
                        )));
                    }
                    ids.get_cemp_id(DaskEntityKind::Node, source)
                        .filter(|id| coordinates.contains_key(id))
                        .ok_or_else(|| {
                            invalid(format!("'{source}' is not an active analysis node"))
                        })
                };
                let a = find(&left)?;
                let b = find(&right)?;
                let part_nodes = &part_nodes;
                let incident_parts = |node| {
                    joint.part_dask_ids.iter().filter(move |part| {
                        part_nodes
                            .get(part.as_str())
                            .is_some_and(|nodes| nodes.contains(&node))
                    })
                };
                if !incident_parts(a).any(|part| incident_parts(b).any(|other| other != part)) {
                    return Err(invalid(
                        "Each pair must connect nodes on distinct joint parts".into(),
                    ));
                }
                if is_offset {
                    if coordinates[&a] == coordinates[&b] {
                        return Err(invalid(
                            "Coincident contacts belong in rigidNodePairs".into(),
                        ));
                    }
                    offsets.push((a, b));
                    continue;
                }
                if coordinates[&a] != coordinates[&b] {
                    return Err(invalid(format!(
                        "'{left}' and '{right}' require an explicit eccentric connection"
                    )));
                }
                let a = representative(&aliases, a);
                let b = representative(&aliases, b);
                if a != b {
                    aliases.insert(a.max(b), a.min(b));
                }
            }
        }
    }
    let remapped: BTreeMap<_, _> = aliases
        .keys()
        .map(|&id| (id, representative(&aliases, id)))
        .collect();
    let remap = |id: &mut u32| *id = remapped.get(id).copied().unwrap_or(*id);
    for line in &mut model.base.lines {
        line.node_ids.iter_mut().for_each(remap);
    }
    for surface in &mut model.surfaces {
        surface.boundary_node_ids.iter_mut().for_each(remap);
        for opening in &mut surface.openings {
            opening.boundary_node_ids.iter_mut().for_each(remap);
        }
    }
    for support in &mut model.base.nodal_supports {
        support.node_ids.iter_mut().for_each(remap);
        support.node_ids.sort_unstable();
        support.node_ids.dedup();
    }
    for mass in &mut model.nodal_masses {
        remap(&mut mass.node_id);
    }
    for joints in &mut model.semi_rigid_joints {
        remap(&mut joints.node_id);
    }
    model
        .base
        .nodes
        .retain(|node| !remapped.contains_key(&node.id));
    let mut body_nodes = BTreeSet::new();
    let mut body_aliases = BTreeMap::new();
    for (mut a, mut b) in offsets {
        remap(&mut a);
        remap(&mut b);
        body_nodes.extend([a, b]);
        let a = representative(&body_aliases, a);
        let b = representative(&body_aliases, b);
        if a != b {
            body_aliases.insert(a.max(b), a.min(b));
        }
    }
    let mut groups = BTreeMap::<u32, Vec<u32>>::new();
    for node in body_nodes {
        groups
            .entry(representative(&body_aliases, node))
            .or_default()
            .push(node);
    }
    model.rigid_body_node_groups = groups.into_values().collect();
    Ok(remapped)
}

#[derive(Debug, Clone)]
pub(crate) struct PendingFaceOffsetLink {
    pub joint_dask_id: String,
    pub node_i: u32,
    pub node_j: u32,
    pub distance_m: f64,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct FaceOffsetCouplingPlan {
    pub panel_polygons: BTreeMap<String, Vec<u32>>,
    pub pending_links: Vec<PendingFaceOffsetLink>,
    pub coupled_joint_ids: BTreeMap<String, Vec<usize>>,
    pub generated_station_node_count: usize,
}

fn dot3(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn sub3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn add3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn scale3(a: [f64; 3], s: f64) -> [f64; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}

fn dist3(a: [f64; 3], b: [f64; 3]) -> f64 {
    let d = sub3(a, b);
    dot3(d, d).sqrt()
}

pub(crate) fn project_point_onto_segment(
    p: [f64; 3],
    a: [f64; 3],
    b: [f64; 3],
) -> (f64, [f64; 3], f64) {
    let ab = sub3(b, a);
    let len_sq = dot3(ab, ab);
    if len_sq <= 1e-18 {
        return (0.0, a, dist3(p, a));
    }
    let t = (dot3(sub3(p, a), ab) / len_sq).clamp(0.0, 1.0);
    let closest = add3(a, scale3(ab, t));
    (t, closest, dist3(p, closest))
}

/// Closest points between two 3D line segments `[a0, a1]` and `[b0, b1]`.
/// Returns `(t_a, t_b, pt_a, pt_b, distance_m)`.
pub(crate) fn closest_points_segments(
    a0: [f64; 3],
    a1: [f64; 3],
    b0: [f64; 3],
    b1: [f64; 3],
) -> (f64, f64, [f64; 3], [f64; 3], f64) {
    let d1 = sub3(a1, a0);
    let d2 = sub3(b1, b0);
    let r = sub3(a0, b0);
    let a = dot3(d1, d1);
    let e = dot3(d2, d2);
    let f = dot3(d2, r);

    let (s, t) = if a <= 1e-18 && e <= 1e-18 {
        (0.0, 0.0)
    } else if a <= 1e-18 {
        (0.0, (f / e).clamp(0.0, 1.0))
    } else {
        let c = dot3(d1, r);
        if e <= 1e-18 {
            ((-c / a).clamp(0.0, 1.0), 0.0)
        } else {
            let b = dot3(d1, d2);
            let denom = a * e - b * b;
            let mut s = if denom.abs() > 1e-18 {
                ((b * f - c * e) / denom).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let mut t = (b * s + f) / e;
            if t < 0.0 {
                t = 0.0;
                s = (-c / a).clamp(0.0, 1.0);
            } else if t > 1.0 {
                t = 1.0;
                s = ((b - c) / a).clamp(0.0, 1.0);
            }
            (s, t)
        }
    };
    let pa = add3(a0, scale3(d1, s));
    let pb = add3(b0, scale3(d2, t));
    (s, t, pa, pb, dist3(pa, pb))
}

/// Inserts deterministic intermediate station nodes on rods and panel edges for DASK
/// physical face-offset `joints` (`3–6 mm` separations) and collects 2-node glue links.
pub(crate) fn prepare_face_offset_joint_couplings(
    inter: &DaskIntermediateModel,
    base_model: &mut cemp_structural::StructuralModel,
    rod_stations: &mut BTreeMap<u32, Vec<(u32, f64)>>,
    max_face_offset_m: f64,
) -> FaceOffsetCouplingPlan {
    let mut plan = FaceOffsetCouplingPlan::default();
    let mut next_node_id = base_model.nodes.iter().map(|n| n.id).max().unwrap_or(0) + 1;
    let mut coords: BTreeMap<u32, [f64; 3]> = base_model
        .nodes
        .iter()
        .map(|n| (n.id, [n.x.value(), n.y.value(), n.z.value()]))
        .collect();

    for rod in &inter.rods {
        rod_stations
            .entry(rod.cemp_member_id)
            .or_insert_with(|| vec![(rod.node_a_cemp_id, 0.0), (rod.node_b_cemp_id, 1.0)]);
    }

    let rod_by_dask: BTreeMap<&str, &crate::converter::IntermediateRod> =
        inter.rods.iter().map(|r| (r.dask_id.as_str(), r)).collect();
    let mut orig_panel_polys: BTreeMap<&str, &[u32]> = BTreeMap::new();
    for panel in inter.wall_panels.iter().chain(&inter.gusset_panels) {
        orig_panel_polys.insert(
            panel.dask_id.as_str(),
            panel.polygon_node_cemp_ids.as_slice(),
        );
        plan.panel_polygons
            .insert(panel.dask_id.clone(), panel.polygon_node_cemp_ids.clone());
    }

    let station_tol_m = 1.0e-4;
    let mut seen_node_pairs: BTreeSet<(u32, u32)> = BTreeSet::new();

    let alloc_node = |pt: [f64; 3],
                      label: &str,
                      base_model: &mut cemp_structural::StructuralModel,
                      coords: &mut BTreeMap<u32, [f64; 3]>,
                      next_node_id: &mut u32,
                      generated_count: &mut usize|
     -> u32 {
        let nid = *next_node_id;
        *next_node_id += 1;
        *generated_count += 1;
        base_model.nodes.push(cemp_structural::StructuralNode {
            id: nid,
            x: cemp_units::LengthMeter::new(pt[0]),
            y: cemp_units::LengthMeter::new(pt[1]),
            z: cemp_units::LengthMeter::new(pt[2]),
            support_id: None,
            comment: Some(label.to_string()),
        });
        coords.insert(nid, pt);
        nid
    };

    let get_or_insert_rod_node = |rod: &crate::converter::IntermediateRod,
                                  t: f64,
                                  pt: [f64; 3],
                                  rod_stations: &mut BTreeMap<u32, Vec<(u32, f64)>>,
                                  base_model: &mut cemp_structural::StructuralModel,
                                  coords: &mut BTreeMap<u32, [f64; 3]>,
                                  next_node_id: &mut u32,
                                  generated_count: &mut usize|
     -> u32 {
        let stations = rod_stations
            .entry(rod.cemp_member_id)
            .or_insert_with(|| vec![(rod.node_a_cemp_id, 0.0), (rod.node_b_cemp_id, 1.0)]);
        for &(existing_id, _) in stations.iter() {
            if let Some(&ep) = coords.get(&existing_id) {
                if dist3(ep, pt) <= station_tol_m {
                    return existing_id;
                }
            }
        }
        let nid = alloc_node(
            pt,
            &format!("dask_face_station:{}", rod.dask_id),
            base_model,
            coords,
            next_node_id,
            generated_count,
        );
        stations.push((nid, t.clamp(0.0, 1.0)));
        stations.sort_by(|a, b| a.1.total_cmp(&b.1));
        nid
    };

    let get_or_insert_panel_node = |panel_id: &str,
                                    pt: [f64; 3],
                                    panel_polygons: &mut BTreeMap<String, Vec<u32>>,
                                    base_model: &mut cemp_structural::StructuralModel,
                                    coords: &mut BTreeMap<u32, [f64; 3]>,
                                    next_node_id: &mut u32,
                                    generated_count: &mut usize|
     -> Option<u32> {
        let poly = panel_polygons.get_mut(panel_id)?;
        for &vid in poly.iter() {
            if let Some(&vp) = coords.get(&vid) {
                if dist3(vp, pt) <= station_tol_m {
                    return Some(vid);
                }
            }
        }
        let n = poly.len();
        let mut best_edge: Option<(usize, f64)> = None;
        for i in 0..n {
            let va = coords.get(&poly[i])?;
            let vb = coords.get(&poly[(i + 1) % n])?;
            let (t, _, d) = project_point_onto_segment(pt, *va, *vb);
            if d <= station_tol_m
                && t > 1e-4
                && t < 1.0 - 1e-4
                && best_edge.is_none_or(|(_, bd)| d < bd)
            {
                best_edge = Some((i, d));
            }
        }
        let (insert_after, _) = best_edge?;
        let nid = alloc_node(
            pt,
            &format!("dask_face_panel_edge:{panel_id}"),
            base_model,
            coords,
            next_node_id,
            generated_count,
        );
        poly.insert(insert_after + 1, nid);
        Some(nid)
    };

    let mut push_link = |joint_id: &str, na: u32, nb: u32, dist_m: f64| {
        if na == nb {
            return;
        }
        let key = (na.min(nb), na.max(nb));
        if seen_node_pairs.insert(key) {
            let idx = plan.pending_links.len();
            plan.pending_links.push(PendingFaceOffsetLink {
                joint_dask_id: joint_id.to_string(),
                node_i: na,
                node_j: nb,
                distance_m: dist_m,
            });
            plan.coupled_joint_ids
                .entry(joint_id.to_string())
                .or_default()
                .push(idx);
        }
    };

    for joint in &inter.joints {
        if joint.extra_fields.contains_key("rigidNodePairs")
            || joint.extra_fields.contains_key("rigidOffsetNodePairs")
            || joint.part_dask_ids.len() < 2
        {
            continue;
        }

        for i in 0..joint.part_dask_ids.len() {
            for j in (i + 1)..joint.part_dask_ids.len() {
                let pa_id = joint.part_dask_ids[i].as_str();
                let pb_id = joint.part_dask_ids[j].as_str();
                match (
                    rod_by_dask.get(pa_id),
                    rod_by_dask.get(pb_id),
                    orig_panel_polys.get(pa_id),
                    orig_panel_polys.get(pb_id),
                ) {
                    (Some(ra), Some(rb), _, _) => {
                        let a0 = coords[&ra.node_a_cemp_id];
                        let a1 = coords[&ra.node_b_cemp_id];
                        let b0 = coords[&rb.node_a_cemp_id];
                        let b1 = coords[&rb.node_b_cemp_id];
                        let (ta, tb, pta, ptb, d) = closest_points_segments(a0, a1, b0, b1);
                        if d <= max_face_offset_m {
                            let na = get_or_insert_rod_node(
                                ra,
                                ta,
                                pta,
                                rod_stations,
                                base_model,
                                &mut coords,
                                &mut next_node_id,
                                &mut plan.generated_station_node_count,
                            );
                            let nb = get_or_insert_rod_node(
                                rb,
                                tb,
                                ptb,
                                rod_stations,
                                base_model,
                                &mut coords,
                                &mut next_node_id,
                                &mut plan.generated_station_node_count,
                            );
                            push_link(&joint.dask_id, na, nb, d);
                        }
                    }
                    (Some(rod), None, None, Some(poly)) | (None, Some(rod), Some(poly), None) => {
                        let panel_id = if orig_panel_polys.contains_key(pa_id) {
                            pa_id
                        } else {
                            pb_id
                        };
                        let r0 = coords[&rod.node_a_cemp_id];
                        let r1 = coords[&rod.node_b_cemp_id];
                        let r_dir = sub3(r1, r0);
                        let r_len = dot3(r_dir, r_dir).sqrt();
                        let np = poly.len();
                        for k in 0..np {
                            let e0 = coords[&poly[k]];
                            let e1 = coords[&poly[(k + 1) % np]];
                            let e_dir = sub3(e1, e0);
                            let e_len = dot3(e_dir, e_dir).sqrt();
                            let (_te, tr, pe, pr, d) = closest_points_segments(e0, e1, r0, r1);
                            if d > max_face_offset_m {
                                continue;
                            }
                            let parallel = r_len > 1e-9
                                && e_len > 1e-9
                                && (dot3(r_dir, e_dir).abs() / (r_len * e_len)) >= 0.99;
                            if parallel {
                                // Parallel edge-to-column contact: couple vertices, rod ends, and existing rod stations along overlap.
                                for &(ep, _) in &[(e0, 0.0), (e1, 1.0)] {
                                    let (tr_p, pr_p, dp) = project_point_onto_segment(ep, r0, r1);
                                    if dp <= max_face_offset_m {
                                        if let Some(ne) = get_or_insert_panel_node(
                                            panel_id,
                                            ep,
                                            &mut plan.panel_polygons,
                                            base_model,
                                            &mut coords,
                                            &mut next_node_id,
                                            &mut plan.generated_station_node_count,
                                        ) {
                                            let nr = get_or_insert_rod_node(
                                                rod,
                                                tr_p,
                                                pr_p,
                                                rod_stations,
                                                base_model,
                                                &mut coords,
                                                &mut next_node_id,
                                                &mut plan.generated_station_node_count,
                                            );
                                            push_link(&joint.dask_id, ne, nr, dp);
                                        }
                                    }
                                }
                                let station_pts: Vec<(u32, f64, [f64; 3])> = rod_stations
                                    .get(&rod.cemp_member_id)
                                    .into_iter()
                                    .flatten()
                                    .filter_map(|&(nid, t)| coords.get(&nid).map(|&c| (nid, t, c)))
                                    .collect();
                                for (nid, _, rp) in station_pts {
                                    let (_, pe_p, dp) = project_point_onto_segment(rp, e0, e1);
                                    if dp <= max_face_offset_m {
                                        if let Some(ne) = get_or_insert_panel_node(
                                            panel_id,
                                            pe_p,
                                            &mut plan.panel_polygons,
                                            base_model,
                                            &mut coords,
                                            &mut next_node_id,
                                            &mut plan.generated_station_node_count,
                                        ) {
                                            push_link(&joint.dask_id, ne, nid, dp);
                                        }
                                    }
                                }
                            } else if let Some(ne) = get_or_insert_panel_node(
                                panel_id,
                                pe,
                                &mut plan.panel_polygons,
                                base_model,
                                &mut coords,
                                &mut next_node_id,
                                &mut plan.generated_station_node_count,
                            ) {
                                let nr = get_or_insert_rod_node(
                                    rod,
                                    tr,
                                    pr,
                                    rod_stations,
                                    base_model,
                                    &mut coords,
                                    &mut next_node_id,
                                    &mut plan.generated_station_node_count,
                                );
                                push_link(&joint.dask_id, ne, nr, d);
                            }
                        }
                    }
                    (None, None, Some(poly_a), Some(poly_b)) => {
                        for &va in *poly_a {
                            let pa = coords[&va];
                            for k in 0..poly_b.len() {
                                let b0 = coords[&poly_b[k]];
                                let b1 = coords[&poly_b[(k + 1) % poly_b.len()]];
                                let (_, pb, d) = project_point_onto_segment(pa, b0, b1);
                                if d <= max_face_offset_m {
                                    if let Some(nb) = get_or_insert_panel_node(
                                        pb_id,
                                        pb,
                                        &mut plan.panel_polygons,
                                        base_model,
                                        &mut coords,
                                        &mut next_node_id,
                                        &mut plan.generated_station_node_count,
                                    ) {
                                        push_link(&joint.dask_id, va, nb, d);
                                    }
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    plan
}

pub(crate) fn build_story_diaphragm_groups(
    inter: &DaskIntermediateModel,
    model: &ExtendedStructuralModel,
) -> Vec<cemp_structural::StructuralDiaphragmGroup> {
    let mut node_towers: BTreeMap<u32, BTreeSet<String>> = BTreeMap::new();
    let line_map: BTreeMap<u32, &cemp_structural::StructuralLine> =
        model.base.lines.iter().map(|l| (l.id, l)).collect();

    for rod in &inter.rods {
        let Some(tower) = rod.tower.as_ref().filter(|t| !t.trim().is_empty()) else {
            continue;
        };
        for m in &model.base.members {
            let belongs = m.id == rod.cemp_member_id
                || m.comment
                    .as_deref()
                    .is_some_and(|c| c.contains(&format!("dask_id={}", rod.dask_id)));
            if belongs {
                if let Some(line) = line_map.get(&m.line_id) {
                    for &nid in &line.node_ids {
                        node_towers.entry(nid).or_default().insert(tower.clone());
                    }
                }
            }
        }
    }
    for panel in inter.wall_panels.iter().chain(&inter.gusset_panels) {
        let Some(tower) = panel.tower.as_ref().filter(|t| !t.trim().is_empty()) else {
            continue;
        };
        for sf in &model.surfaces {
            if sf
                .comment
                .as_deref()
                .is_some_and(|c| c.contains(&format!("dask_panel={}", panel.dask_id)))
            {
                for &nid in &sf.boundary_node_ids {
                    node_towers.entry(nid).or_default().insert(tower.clone());
                }
            }
        }
    }

    let mut groups = Vec::new();
    let mut sorted_levels: Vec<&crate::converter::IntermediateLevel> =
        inter.levels.iter().collect();
    sorted_levels.sort_by_key(|l| l.index);
    let min_level_idx = sorted_levels.first().map(|l| l.index).unwrap_or(0);
    let mut assigned_nodes = BTreeSet::new();

    for lvl in sorted_levels {
        if lvl.index == min_level_idx {
            continue;
        }
        let z_target = lvl.axis_z_m.unwrap_or(lvl.z_m).value();
        let mut by_tower: BTreeMap<String, Vec<u32>> = BTreeMap::new();
        for node in &model.base.nodes {
            if (node.z.value() - z_target).abs() > 2.0e-3 || assigned_nodes.contains(&node.id) {
                continue;
            }
            if let Some(towers) = node_towers.get(&node.id) {
                if towers.len() == 1 {
                    let tower = towers.iter().next().unwrap().clone();
                    by_tower.entry(tower).or_default().push(node.id);
                }
            }
        }
        for (tower, mut nids) in by_tower {
            nids.sort_unstable();
            nids.dedup();
            if nids.len() >= 2 {
                for &nid in &nids {
                    assigned_nodes.insert(nid);
                }
                groups.push(cemp_structural::StructuralDiaphragmGroup {
                    name: format!("{tower}-DIAPH-{}", lvl.dask_id),
                    node_ids: nids,
                    tower: Some(tower),
                    axis: "Z".to_string(),
                    semi_rigid: false,
                });
            }
        }
    }

    groups
}
