# RFEM 6 Capability Matrix

**Document Date:** 2026-11-09
**Target Environment:** Dlubal RFEM 6 (`6.16.0006.370`, Build `93dd93a295a`, Python 3.12.2, `dlubal.api 2.16.6.370`)
**Related Documents:** [RFEM 6 Integration Architecture](rfem-6-integration.md), [ADR-005](../adr/ADR-005-rfem-6-integration-strategy.md), [M6.0 Acceptance Record](../milestones/rfem-integration-architecture-acceptance-m6.0.md)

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
| **Modal Analysis (Natural Periods & Modes)**| **Add-on** | Yes (`rfem.loading.ModalAnalysisSettings`) | Unverified | **Modal Analysis** | **Verified Local** | `loading/modal_analysis_settings.proto` |
| **Response Spectrum (Earthquake Spectrum)**| **Add-on** | Yes (`rfem.dynamic_loads.ResponseSpectrum`) | Unverified | **Response Spectrum** | **Verified Local** | `dynamic_loads/response_spectrum.proto` |
| **Time History Analysis (Accelerograms)**| **Add-on** | Yes (`rfem.dynamic_loads.Accelerogram`, `TimeHistoryAnalysisSettings`)| Unverified | **Time History Analysis** (requires Modal Analysis for modal solver) | **Verified Local** | `dynamic_loads/accelerogram.proto`, `loading/time_history_analysis_settings.proto` |
| **Structural Stability (Buckling)**| **Add-on** | Yes (`rfem.structure_advanced`) | Unverified | **Structure Stability** | **Verified Local** | `structure_modification.proto` |
| **Nonlinear Material Behavior** | **Add-on** | Yes (`rfem.structure_core`) | Unverified | **Nonlinear Material** | **Verified Local** | `structure_core/material.proto` |

> [!NOTE]
> All dynamic and design add-ons listed above are fully defined in the local protobuf contracts on the developer machine (`D:\Dlubal\RFEM 6.16\tools\WebServiceGrpc\proto`). The installed 90-day Trial license on this machine activates all add-ons for evaluation; under student or commercial licenses, these add-ons require explicit entitlements.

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
| **Time History Results (Displacements)**| **Add-on** | Yes (`TIME_HISTORY_ANALYSIS_NODES_*`) | Unverified | **Time History Analysis** | **Verified Local** | `results/results_type.proto` |
| **Time History Results (Accelerations)**| **Add-on** | Yes (`TIME_HISTORY_ANALYSIS_NODES_*_ACCELERATION`)| Unverified | **Time History Analysis** | **Verified Local** | `results/results_type.proto` |
| **Result Filtering & Queries** | Base Program | Yes (`rfem.results.ResultsFilter`, `ResultsQuery`) | Yes | None | **Verified Local** | `Simple-Beam.py:125`, `results/results_query.proto` |
| **Tabular Pandas DataFrames** | Base Program | Yes (`rfem_app.get_results(...).data`) | Yes | None | **Verified Local** | `Simple-Beam.py:136` |
| **Graphic Export (PNG / JPG / PDF)**| Base Program | Yes (`print_graphics_to_file`) | Unverified | None | **Verified Local** | `application.proto:151` |
| **Printout Report Export** | Base Program | Yes (`export_printout_report_to_impl`) | Unverified | None | **Verified Local** | `application.proto:147` |
| **Model Export (DXF / IFC / SAF / STP)**| Base Program | Yes (`export_to_impl`) | Unverified | None | **Verified Local** | `application.proto:144` |
| **Excel Export** | Base Program | Yes (`export_to_impl`, `common.export_to_excel`) | Unverified | None | **Verified Local** | `application.proto:144`, `dlubal/api/common/export_to_excel` |

---

## 6. DASK Maket Competition Suitability Evaluation

Baseline Specification: **DASK 2026 Depreme Dayanıklı Bina Tasarımı Yarışması Teknik Şartnamesi** (`https://binatasarimi.dask.gov.tr/Files/2026-Teknik-Sartname.pdf`). Note that future competition editions (2027+) may introduce modified technical requirements.

| Competition Requirement | Required in Workflow? | Available in RFEM Base? | Add-on Dependency | API Function | CEMP Status |
|---|---|---|---|---|---|
| **3D Multi-story Frame Geometry** | **Essential** | **Yes** | None | `Node`, `Line`, `Member` | Planned M6.3 |
| **Timber/Balsa Elastic Material** | **Essential** | **Yes** | None | `Material(name="...")` | Planned M6.3 |
| **Thin Strips / Custom Cross-Sections** | **Essential** | **Yes** | None | `CrossSection(name="...")` | Planned M6.3 |
| **Fixed Base Plate Anchor Supports** | **Essential** | **Yes** | None | `NodalSupport` | Planned M6.3 |
| **Self-weight & Floor Mass Setup** | **Essential** | **Yes** | None | `LoadCase`, `NodalLoad` | Planned M6.3 |
| **Preliminary Static Lateral Sizing** | **Essential** | **Yes** | None | `MemberLoad` / `NodalLoad` | Planned M6.3 |
| **Linear Static Analysis & Verification**| **Essential** | **Yes** | None | `calculate_all()` | Planned M6.4 |
| **Static Equilibrium Hand Calculations** | **Essential** | **Yes** | None | CEMP verification engine | Completed M6.6 |
| **Natural Frequencies & Mode Shapes** | **Essential** | No | **Modal Analysis** | `rfem.loading.ModalAnalysisSettings` | Planned M6.7 |
| **Accelerogram Definition (KYH1 & KYH2)** | **Essential** | No | **Time History** | `rfem.dynamic_loads.Accelerogram` | Planned M6.7 |
| **Time-Domain Dynamic Solver Run** | **Essential** | No | **Time History** | `rfem.loading.TimeHistoryAnalysisSettings`| Planned M6.7 |
| **Predicted Max Relative Roof Displacement**| **Essential** | No | **Time History** | `get_results(TIME_HISTORY_ANALYSIS_...)` | Planned M6.7 |
| **Predicted Max Absolute Acceleration** | **Essential** | No | **Time History** | `get_results(TIME_HISTORY_ANALYSIS_...)` | Planned M6.7 |

### Engineering Assessment Conclusion
1. **Preliminary Sizing & Static Validation:** 100% executable within the **RFEM 6 Base Program** (frame topology, timber/balsa material, custom thin sections, self-weight, equivalent lateral static forces, static drift, and base shear equilibrium).
2. **Mandatory Competition Behavior Predictions:** Official DASK competition scoring directly benchmarks predicted peak responses under two earthquake levels (KYH1 serviceability and KYH2 design earthquakes) against actual shake-table sensor data. Generating the required **maximum relative roof displacement** and **maximum absolute floor acceleration** time-history predictions requires the **Time History Analysis** and **Modal Analysis** add-ons.
3. **Licensing Status:** These dynamic capabilities are fully available under the installed 90-day RFEM 6 Trial license. For student or commercial deployments, these specific add-ons must be licensed.
4. **Future Rule Changes:** Future competition specifications (e.g. 2027+) must be audited upon release to verify whether displacement or acceleration prediction formulas have changed.
