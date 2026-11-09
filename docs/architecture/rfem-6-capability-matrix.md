# RFEM 6 Capability Matrix

**Document Date:** 2026-11-09
**Target Environment:** Dlubal RFEM 6 (`6.16.0006.370`, Build `93dd93a295a`, Python 3.12.2, `dlubal.api 2.16.6.370`)
**Related Documents:** [RFEM 6 Integration Architecture](rfem-6-integration.md), [ADR-005](../adr/ADR-005-rfem-6-integration-strategy.md), [M6.0 Acceptance Record](../milestones/M6.0-acceptance-record.md)

---

## 1. Classification & Status Legend

- **RFEM Base:** Included in base RFEM 6 license without separate add-on.
- **Add-on Required:** Requires a separately licensed Dlubal add-on module.
- **API Availability:** Supported by gRPC `dlubal.api` and `.proto` service contracts.
- **MCP Availability:** Supported directly or via high-level tools in `dlubal-mcp`.
- **Verification Status:**
  - `Verified Local`: Confirmed through local inspection of files, protos, or packages on developer workstation.
  - `Verified Doc`: Confirmed through official Dlubal documentation and public release notes.
  - `Unverified`: Documented or theoretically possible, but not verified live.
  - `Not Supported`: Known limitation or not exposed in interface.

---

## 2. Core Modeling & Topology Capabilities

| Feature / Entity | RFEM License Tier | API Availability | MCP Availability | Add-on Dependency | Verification Status | Evidence / Source |
|---|---|---|---|---|---|---|
| **Application Info & Status** | Base Program | Yes (`get_application_info`) | Yes | None | **Verified Local** | `application.proto:61` |
| **Subscription Info & Quota** | Base Program | Yes (`get_subscription_info`) | Unverified | None | **Verified Local** | `application.proto:64`, `common_messages.proto:97` |
| **Model Creation / Deletion** | Base Program | Yes (`create_model`, `close_model`) | Yes | None | **Verified Local** | `application.proto:32-47` |
| **Model Activation / List** | Base Program | Yes (`get_active_model`, `get_model_list`) | Yes | None | **Verified Local** | `application.proto:49-59` |
| **Nodes (Cartesian / Cylindrical)**| Base Program | Yes (`rfem.structure_core.Node`) | Yes | None | **Verified Local** | `structure_core/node.proto`, `Simple-Beam.py:41` |
| **Lines (Straight, Poly, Arc)** | Base Program | Yes (`rfem.structure_core.Line`) | Yes | None | **Verified Local** | `structure_core/line.proto`, `Simple-Beam.py:52` |
| **Members (Beam, Column, Truss)** | Base Program | Yes (`rfem.structure_core.Member`) | Yes | None | **Verified Local** | `structure_core/member.proto`, `Simple-Beam.py:58` |
| **Surfaces (Plane, Quad, Nurbs)** | Base Program | Yes (`rfem.structure_core.Surface`) | Yes | None | **Verified Local** | `structure_core/surface.proto` |
| **Solids (3D Elements)** | Base Program | Yes (`rfem.structure_core.Solid`) | Unverified | None | **Verified Local** | `structure_core/solid.proto` |
| **Materials (Steel, Concrete, Timber)**| Base Program | Yes (`rfem.structure_core.Material`) | Yes | None | **Verified Local** | `structure_core/material.proto`, `material_database.db` |
| **Cross-Sections (Standard Library)**| Base Program | Yes (`rfem.structure_core.CrossSection`) | Yes | None | **Verified Local** | `structure_core/cross_section.proto`, `section_database.db` |
| **Nodal Supports (Springs/Rigid)**| Base Program | Yes (`rfem.types_for_nodes.NodalSupport`) | Yes | None | **Verified Local** | `types_for_nodes/nodal_support.proto` |
| **Member Hinges / Releases** | Base Program | Yes (`rfem.types_for_members.MemberHinge`) | Yes | None | **Verified Local** | `types_for_members/member_hinge.proto` |
| **Member Eccentricities** | Base Program | Yes (`rfem.types_for_members.MemberEccentricity`) | Unverified | None | **Verified Local** | `types_for_members/member_eccentricity.proto` |
| **Surface Supports / Boundaries** | Base Program | Yes (`rfem.types_for_surfaces.SurfaceSupport`) | Unverified | None | **Verified Local** | `types_for_surfaces/surface_support.proto` |
| **Batch Object Creation** | Base Program | Yes (`create_object_list_impl`) | Unverified | None | **Verified Local** | `application.proto:80`, `Simple-Beam.py:119` |
| **Batch Object Update** | Base Program | Yes (`update_object_list_impl`) | Unverified | None | **Verified Local** | `application.proto:83` |
| **Batch Object Deletion** | Base Program | Yes (`delete_object_list_impl`, `delete_all_objects`) | Yes | None | **Verified Local** | `application.proto:86-89` |
| **Model Validation / Plausibility**| Base Program | Yes (`plausibility_check`) | Unverified | None | **Verified Local** | `application.proto:114` |

---

## 3. Loading & Load Combinations

| Feature / Entity | RFEM License Tier | API Availability | MCP Availability | Add-on Dependency | Verification Status | Evidence / Source |
|---|---|---|---|---|---|---|
| **Static Analysis Settings** | Base Program | Yes (`rfem.loading.StaticAnalysisSettings`) | Yes | None | **Verified Local** | `loading/static_analysis_settings.proto` |
| **Load Cases (Dead, Live, Wind)** | Base Program | Yes (`rfem.loading.LoadCase`) | Yes | None | **Verified Local** | `loading/load_case.proto`, `Simple-Beam.py:99` |
| **Load Combinations (Linear/Nonlin)**| Base Program | Yes (`rfem.loading.LoadCombination`) | Yes | None | **Verified Local** | `loading/load_combination.proto` |
| **Automatic Combination Generation**| Base Program | Yes (`generate_combinations`) | Unverified | None | **Verified Local** | `application.proto:125` |
| **Nodal Loads (Forces & Moments)** | Base Program | Yes (`rfem.loads.NodalLoad`) | Yes | None | **Verified Local** | `loads/nodal_load.proto` |
| **Member Loads (Uniform, Point)** | Base Program | Yes (`rfem.loads.MemberLoad`) | Yes | None | **Verified Local** | `loads/member_load.proto`, `Simple-Beam.py:109` |
| **Line Loads / Surface Loads** | Base Program | Yes (`rfem.loads.LineLoad`, `SurfaceLoad`) | Unverified | None | **Verified Local** | `loads/surface_load.proto` |
| **Free Loads (Polygon, Rectangular)**| Base Program | Yes (`rfem.loads.FreePolygonLoad`) | Unverified | None | **Verified Local** | `loads/free_polygon_load.proto` |
| **Moving Loads / Load Wizards** | Base Program / Add-on | Yes (`rfem.load_wizards`) | Unverified | Varies | **Verified Local** | `load_wizards/*.proto` |

---

## 4. Meshing, Analysis & Solver Execution

| Feature / Entity | RFEM License Tier | API Availability | MCP Availability | Add-on Dependency | Verification Status | Evidence / Source |
|---|---|---|---|---|---|---|
| **Mesh Settings & Generation** | Base Program | Yes (`generate_mesh`, `get_mesh_settings`) | Yes | None | **Verified Local** | `application.proto:157-164` |
| **Mesh Statistics & Verification** | Base Program | Yes (`get_mesh_statistics`) | Unverified | None | **Verified Local** | `application.proto:167` |
| **Linear Static Analysis (1st Order)**| Base Program | Yes (`calculate_all`, `calculate_specific`) | Yes | None | **Verified Local** | `application.proto:93-97`, `Simple-Beam.py:121` |
| **P-Delta / 2nd Order Analysis** | Base Program | Yes (`StaticAnalysisSettings.ANALYSIS_TYPE_SECOND_ORDER_P_DELTA`) | Unverified | None | **Verified Local** | `Simple-Beam.py:91` |
| **Large Deformations (3rd Order)** | Base Program | Yes (`ANALYSIS_TYPE_LARGE_DEFORMATIONS`) | Unverified | None | **Verified Local** | `Simple-Beam.py:95` |
| **Calculation Status & HasResults** | Base Program | Yes (`has_results`) | Yes | None | **Verified Local** | `application.proto:101` |
| **Modal Analysis (Eigenmodes)** | **Add-on** | Yes (`rfem.dynamic_loads`) | Unverified | **Modal Analysis** | **Verified Doc** | Official API docs & Proto schemas |
| **Response Spectrum (Earthquake)** | **Add-on** | Yes (`rfem.dynamic_loads`) | Unverified | **Response Spectrum** | **Verified Doc** | Official API docs & Proto schemas |
| **Time History Analysis** | **Add-on** | Yes (`rfem.dynamic_loads`) | Unverified | **Time History** | **Verified Doc** | Official API docs & Proto schemas |
| **Structural Stability (Buckling)**| **Add-on** | Yes (`rfem.structure_advanced`) | Unverified | **Structure Stability** | **Verified Doc** | Official API docs & Proto schemas |
| **Nonlinear Material Behavior** | **Add-on** | Yes (`rfem.structure_core`) | Unverified | **Nonlinear Material** | **Verified Doc** | Official API docs & Proto schemas |

---

## 5. Results Extraction & Output Processing

| Feature / Entity | RFEM License Tier | API Availability | MCP Availability | Add-on Dependency | Verification Status | Evidence / Source |
|---|---|---|---|---|---|---|
| **Nodal Displacements ($u_x, u_y, u_z$)**| Base Program | Yes (`STATIC_ANALYSIS_NODES_GLOBAL_DEFORMATIONS`) | Yes | None | **Verified Local** | `results/result_table.proto`, `Simple-Beam.py:133` |
| **Nodal Rotations ($\phi_x, \phi_y, \phi_z$)**| Base Program | Yes (`results.STATIC_ANALYSIS_NODES_*`) | Yes | None | **Verified Local** | `results/result_table.proto` |
| **Support Reactions ($R_x, R_y, R_z$)**| Base Program | Yes (`STATIC_ANALYSIS_NODES_SUPPORT_REACTIONS`) | Yes | None | **Verified Local** | `results/result_table.proto` |
| **Member Internal Forces ($N, V, M$)**| Base Program | Yes (`STATIC_ANALYSIS_MEMBERS_INTERNAL_FORCES`) | Yes | None | **Verified Local** | `results/result_table.proto`, `Simple-Beam.py:142` |
| **Member Strains & Deformations** | Base Program | Yes (`STATIC_ANALYSIS_MEMBERS_STRAINS`) | Unverified | None | **Verified Local** | `results/result_table.proto`, `Simple-Beam.py:151` |
| **Surface Internal Forces ($m_x, n_x$)**| Base Program | Yes (`STATIC_ANALYSIS_SURFACES_INTERNAL_FORCES`) | Unverified | None | **Verified Local** | `results/result_table.proto` |
| **Result Filtering & Queries** | Base Program | Yes (`rfem.results.ResultsFilter`, `ResultsQuery`) | Yes | None | **Verified Local** | `Simple-Beam.py:125`, `results/results_query.proto` |
| **Tabular Pandas DataFrames** | Base Program | Yes (`rfem_app.get_results(...).data`) | Yes | None | **Verified Local** | `Simple-Beam.py:136` |
| **Graphic Export (PNG / JPG / PDF)**| Base Program | Yes (`print_graphics_to_file`) | Unverified | None | **Verified Local** | `application.proto:151` |
| **Printout Report Export** | Base Program | Yes (`export_printout_report_to_impl`) | Unverified | None | **Verified Local** | `application.proto:147` |
| **Model Export (DXF / IFC / SAF / STP)**| Base Program | Yes (`export_to_impl`) | Unverified | None | **Verified Local** | `application.proto:144` |
| **Excel Export** | Base Program | Yes (`export_to_impl`, `common.export_to_excel`) | Unverified | None | **Verified Local** | `application.proto:144`, `dlubal/api/common/export_to_excel` |

---

## 6. DASK Maket Competition Suitability Evaluation

| Competition Requirement | Required in Workflow? | Available in RFEM Base? | API Function | CEMP Status |
|---|---|---|---|---|
| 3D Multi-story Frame Geometry | **Essential** | **Yes** | `Node`, `Line`, `Member` | Planned M6.3 |
| Timber/Balsa Elastic Material | **Essential** | **Yes** | `Material(name="...")` | Planned M6.3 |
| Thin Strips / Custom Cross-Sections | **Essential** | **Yes** | `CrossSection(name="...")` | Planned M6.3 |
| Fixed Base Plate Anchor Supports | **Essential** | **Yes** | `NodalSupport` | Planned M6.3 |
| Self-weight Calculation | **Essential** | **Yes** | `LoadCase(self_weight=True)` | Planned M6.3 |
| Story Mass / Floor Dead Loads | **Essential** | **Yes** | `NodalLoad` / `MemberLoad` | Planned M6.3 |
| Equivalent Lateral Seismic Forces | **Essential** | **Yes** | `NodalLoad(magnitude=F_i, dir=X)` | Planned M6.3 |
| Linear Static Solver Run | **Essential** | **Yes** | `calculate_all()` | Planned M6.4 |
| Floor Horizontal Displacements | **Essential** | **Yes** | `get_results(STATIC_ANALYSIS_NODES_GLOBAL_DEFORMATIONS)` | Planned M6.5 |
| Base Shear Reaction Equilibrium | **Essential** | **Yes** | `get_results(STATIC_ANALYSIS_NODES_SUPPORT_REACTIONS)` | Planned M6.5 |
| Column Axial & Bending Forces | **Essential** | **Yes** | `get_results(STATIC_ANALYSIS_MEMBERS_INTERNAL_FORCES)` | Planned M6.5 |
| Independent Hand-Calc Verification | **Essential** | **Yes** | CEMP verification engine ($\sum F = 0, \sum M = 0$) | Planned M6.6 |
| Dynamic Response Spectrum Analysis | Optional (Advanced) | Add-on Required | `rfem.dynamic_loads` | Deferred post-M6.6 |
| Physical Shake-table Acceleration | Optional (Advanced) | Add-on Required | `rfem.dynamic_loads.TimeHistory` | Deferred post-M6.6 |

**Conclusion:** 100% of the minimum viable structural workflow for the DASK Maket competition can be executed using the **RFEM 6 Base Program** without requiring any paid add-on licenses.
