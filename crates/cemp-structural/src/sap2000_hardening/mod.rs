//! CSI SAP2000 MCP hardening domain contracts and deterministic workflows (`SAP-H0` .. `SAP-H11`).
//!
//! Keeps engineering validation, capability matrices, session ownership policies,
//! preservation-first edit plans, convergence analysis, design freshness gates,
//! and parametric comparison contracts strictly typed in Rust before any OAPI
//! worker dispatch.

pub mod h0_inventory;
pub mod h10_scale_discovery;
pub mod h11_specialist;
pub mod h1_session;
pub mod h2_files_revisions;
pub mod h3_table_queries;
pub mod h4_preserving_edit;
pub mod h5_authoring_mesh;
pub mod h6_cases_solve;
pub mod h7_results_visual;
pub mod h8_native_design;
pub mod h9_provenance_parametric;

pub use h0_inventory::*;
pub use h10_scale_discovery::*;
pub use h11_specialist::*;
pub use h1_session::*;
pub use h2_files_revisions::*;
pub use h3_table_queries::*;
pub use h4_preserving_edit::*;
pub use h5_authoring_mesh::*;
pub use h6_cases_solve::*;
pub use h7_results_visual::*;
pub use h8_native_design::*;
pub use h9_provenance_parametric::*;
