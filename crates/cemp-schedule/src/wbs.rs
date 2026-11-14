//! Hierarchical Work Breakdown Structure (WBS) domain entity.

use crate::ids::{ProjectId, WbsId};
use crate::schema::ExtensionMap;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Vendor-neutral Work Breakdown Structure node supporting multi-level trees.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WbsElement {
    pub wbs_id: WbsId,
    pub project_id: ProjectId,
    pub wbs_code: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_wbs_id: Option<WbsId>,
    pub display_order: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "ExtensionMap::is_empty")]
    pub adapter_extensions: ExtensionMap,
}
