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
