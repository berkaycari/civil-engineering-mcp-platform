//! Deterministic Directed Acyclic Graph (DAG) and topological ordering for CPM.
//!
//! All adjacency lists, ready sets, cycle diagnostics, and component lists use
//! [`BTreeMap`] and [`BTreeSet`] so identical logical schedules produce identical
//! traversal orders regardless of input vector shuffling.

use crate::dependency::{Dependency, LagCalendarBasis, RelationshipType};
use crate::ids::{ActivityId, DependencyId};
use crate::schema::ScheduleModel;
use crate::time::SignedDuration;
use std::collections::{BTreeMap, BTreeSet};
use thiserror::Error;

/// Errors returned while constructing or validating a [`ScheduleDag`].
#[derive(Error, Debug, Clone, PartialEq, Eq)]
pub enum GraphError {
    #[error("Duplicate activity_id '{activity_id}'")]
    DuplicateActivity { activity_id: ActivityId },
    #[error("Duplicate dependency_id '{dependency_id}'")]
    DuplicateDependency { dependency_id: DependencyId },
    #[error("Dependency '{dependency_id}' references unknown {role} activity '{activity_id}'")]
    UnknownActivityReference {
        dependency_id: DependencyId,
        role: &'static str,
        activity_id: ActivityId,
    },
    #[error("Dependency '{dependency_id}' forms a self-loop on activity '{activity_id}'")]
    SelfLoop {
        dependency_id: DependencyId,
        activity_id: ActivityId,
    },
    #[error("Dependency graph contains cyclic dependencies involving: {cycle_summary}")]
    CyclicDependencies {
        cycle_activity_ids: Vec<ActivityId>,
        cycle_summary: String,
    },
}

/// Directed edge stored inside [`ScheduleDag`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DagEdge {
    pub dependency_id: DependencyId,
    pub predecessor_activity_id: ActivityId,
    pub successor_activity_id: ActivityId,
    pub relationship_type: RelationshipType,
    pub lag: SignedDuration,
    pub lag_calendar_basis: LagCalendarBasis,
}

impl From<&Dependency> for DagEdge {
    fn from(dep: &Dependency) -> Self {
        Self {
            dependency_id: dep.dependency_id.clone(),
            predecessor_activity_id: dep.predecessor_activity_id.clone(),
            successor_activity_id: dep.successor_activity_id.clone(),
            relationship_type: dep.relationship_type,
            lag: dep.lag,
            lag_calendar_basis: dep.lag_calendar_basis.clone(),
        }
    }
}

/// Validated, deterministically ordered dependency DAG for a [`ScheduleModel`].
#[derive(Debug, Clone)]
pub struct ScheduleDag {
    node_ids: BTreeSet<ActivityId>,
    outgoing: BTreeMap<ActivityId, Vec<DagEdge>>,
    incoming: BTreeMap<ActivityId, Vec<DagEdge>>,
    topo_order: Vec<ActivityId>,
    roots: Vec<ActivityId>,
    terminals: Vec<ActivityId>,
    components: Vec<Vec<ActivityId>>,
}

impl ScheduleDag {
    /// Builds and validates a deterministic DAG from `model`.
    pub fn build(model: &ScheduleModel) -> Result<Self, GraphError> {
        let mut node_ids = BTreeSet::new();
        for act in &model.activities {
            if !node_ids.insert(act.activity_id.clone()) {
                return Err(GraphError::DuplicateActivity {
                    activity_id: act.activity_id.clone(),
                });
            }
        }

        let mut outgoing: BTreeMap<ActivityId, Vec<DagEdge>> = BTreeMap::new();
        let mut incoming: BTreeMap<ActivityId, Vec<DagEdge>> = BTreeMap::new();
        for id in &node_ids {
            outgoing.insert(id.clone(), Vec::new());
            incoming.insert(id.clone(), Vec::new());
        }

        let mut seen_deps = BTreeSet::new();
        for dep in &model.dependencies {
            if !seen_deps.insert(dep.dependency_id.clone()) {
                return Err(GraphError::DuplicateDependency {
                    dependency_id: dep.dependency_id.clone(),
                });
            }
            if dep.predecessor_activity_id == dep.successor_activity_id {
                return Err(GraphError::SelfLoop {
                    dependency_id: dep.dependency_id.clone(),
                    activity_id: dep.predecessor_activity_id.clone(),
                });
            }
            if !node_ids.contains(&dep.predecessor_activity_id) {
                return Err(GraphError::UnknownActivityReference {
                    dependency_id: dep.dependency_id.clone(),
                    role: "predecessor",
                    activity_id: dep.predecessor_activity_id.clone(),
                });
            }
            if !node_ids.contains(&dep.successor_activity_id) {
                return Err(GraphError::UnknownActivityReference {
                    dependency_id: dep.dependency_id.clone(),
                    role: "successor",
                    activity_id: dep.successor_activity_id.clone(),
                });
            }
            let edge = DagEdge::from(dep);
            outgoing
                .get_mut(&dep.predecessor_activity_id)
                .expect("predecessor node exists")
                .push(edge.clone());
            incoming
                .get_mut(&dep.successor_activity_id)
                .expect("successor node exists")
                .push(edge);
        }

        for edges in outgoing.values_mut() {
            edges.sort_by(|a, b| {
                (&a.successor_activity_id, &a.dependency_id)
                    .cmp(&(&b.successor_activity_id, &b.dependency_id))
            });
        }
        for edges in incoming.values_mut() {
            edges.sort_by(|a, b| {
                (&a.predecessor_activity_id, &a.dependency_id)
                    .cmp(&(&b.predecessor_activity_id, &b.dependency_id))
            });
        }

        // Kahn's topological sort using a BTreeSet min-queue for strict determinism.
        let mut in_deg: BTreeMap<ActivityId, usize> = BTreeMap::new();
        let mut out_deg: BTreeMap<ActivityId, usize> = BTreeMap::new();
        let mut ready = BTreeSet::new();
        for id in &node_ids {
            let ind = incoming[id].len();
            let outd = outgoing[id].len();
            in_deg.insert(id.clone(), ind);
            out_deg.insert(id.clone(), outd);
            if ind == 0 {
                ready.insert(id.clone());
            }
        }

        let mut topo_order = Vec::with_capacity(node_ids.len());
        while let Some(cur) = ready.pop_first() {
            topo_order.push(cur.clone());
            for edge in &outgoing[&cur] {
                let succ = &edge.successor_activity_id;
                let deg = in_deg.get_mut(succ).expect("succ in_deg exists");
                *deg -= 1;
                if *deg == 0 {
                    ready.insert(succ.clone());
                }
            }
        }

        if topo_order.len() != node_ids.len() {
            let cycle_activity_ids =
                extract_cycle_core(&node_ids, &outgoing, &incoming, in_deg, out_deg);
            let cycle_summary = cycle_activity_ids
                .iter()
                .map(|id| id.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            return Err(GraphError::CyclicDependencies {
                cycle_activity_ids,
                cycle_summary,
            });
        }

        let roots: Vec<ActivityId> = node_ids
            .iter()
            .filter(|id| incoming[*id].is_empty())
            .cloned()
            .collect();
        let terminals: Vec<ActivityId> = node_ids
            .iter()
            .filter(|id| outgoing[*id].is_empty())
            .cloned()
            .collect();
        let components = compute_connected_components(&node_ids, &outgoing, &incoming);

        Ok(Self {
            node_ids,
            outgoing,
            incoming,
            topo_order,
            roots,
            terminals,
            components,
        })
    }

    /// Number of activities in the DAG.
    pub fn activity_count(&self) -> usize {
        self.node_ids.len()
    }

    /// Deterministic topological order (all predecessors appear before successors).
    pub fn topological_order(&self) -> &[ActivityId] {
        &self.topo_order
    }

    /// Deterministic reverse topological order.
    pub fn reverse_topological_order(&self) -> impl Iterator<Item = &ActivityId> {
        self.topo_order.iter().rev()
    }

    /// Activities with zero incoming dependencies, sorted deterministically.
    pub fn roots(&self) -> &[ActivityId] {
        &self.roots
    }

    /// Activities with zero outgoing dependencies, sorted deterministically.
    pub fn terminals(&self) -> &[ActivityId] {
        &self.terminals
    }

    /// Incoming dependencies for `activity_id`.
    pub fn incoming(&self, activity_id: &ActivityId) -> &[DagEdge] {
        self.incoming
            .get(activity_id)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    /// Outgoing dependencies for `activity_id`.
    pub fn outgoing(&self, activity_id: &ActivityId) -> &[DagEdge] {
        self.outgoing
            .get(activity_id)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    /// Weakly connected sub-networks, sorted deterministically by smallest activity ID.
    pub fn connected_components(&self) -> &[Vec<ActivityId>] {
        &self.components
    }
}

fn extract_cycle_core(
    node_ids: &BTreeSet<ActivityId>,
    outgoing: &BTreeMap<ActivityId, Vec<DagEdge>>,
    incoming: &BTreeMap<ActivityId, Vec<DagEdge>>,
    mut in_deg: BTreeMap<ActivityId, usize>,
    mut out_deg: BTreeMap<ActivityId, usize>,
) -> Vec<ActivityId> {
    // Remaining nodes already exclude acyclic sources; peel sinks as well so non-cyclic
    // downstream branches are excluded from the reported cycle set.
    let mut alive: BTreeSet<ActivityId> = node_ids
        .iter()
        .filter(|id| in_deg[*id] > 0)
        .cloned()
        .collect();

    // Recompute degrees restricted to `alive`.
    for id in &alive {
        let ind = incoming[id]
            .iter()
            .filter(|e| alive.contains(&e.predecessor_activity_id))
            .count();
        let outd = outgoing[id]
            .iter()
            .filter(|e| alive.contains(&e.successor_activity_id))
            .count();
        in_deg.insert(id.clone(), ind);
        out_deg.insert(id.clone(), outd);
    }

    let mut sink_queue: BTreeSet<ActivityId> = alive
        .iter()
        .filter(|id| out_deg[*id] == 0)
        .cloned()
        .collect();

    while let Some(sink) = sink_queue.pop_first() {
        if !alive.remove(&sink) {
            continue;
        }
        for edge in &incoming[&sink] {
            let pred = &edge.predecessor_activity_id;
            if alive.contains(pred) {
                let d = out_deg.get_mut(pred).expect("pred out_deg exists");
                *d = d.saturating_sub(1);
                if *d == 0 {
                    sink_queue.insert(pred.clone());
                }
            }
        }
    }

    alive.into_iter().collect()
}

fn compute_connected_components(
    node_ids: &BTreeSet<ActivityId>,
    outgoing: &BTreeMap<ActivityId, Vec<DagEdge>>,
    incoming: &BTreeMap<ActivityId, Vec<DagEdge>>,
) -> Vec<Vec<ActivityId>> {
    let mut visited = BTreeSet::new();
    let mut components = Vec::new();

    for start in node_ids {
        if !visited.insert(start.clone()) {
            continue;
        }
        let mut queue = BTreeSet::new();
        let mut component = Vec::new();
        queue.insert(start.clone());

        while let Some(cur) = queue.pop_first() {
            component.push(cur.clone());
            for e in &outgoing[&cur] {
                if visited.insert(e.successor_activity_id.clone()) {
                    queue.insert(e.successor_activity_id.clone());
                }
            }
            for e in &incoming[&cur] {
                if visited.insert(e.predecessor_activity_id.clone()) {
                    queue.insert(e.predecessor_activity_id.clone());
                }
            }
        }
        component.sort();
        components.push(component);
    }

    components
}
