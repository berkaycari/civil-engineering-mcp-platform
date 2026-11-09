# Autodesk AutoCAD MCP Server Evaluation (AutoCAD 2027 / R26.0)

**Evaluation Date:** 2026-11-09  
**Target Milestone Context:** M5 AutoCAD Native Integration (Pre-implementation evaluation)  
**Related Documents:** [ADR-004](../adr/ADR-004-autocad-native-worker.md), [AutoCAD Integration Research](../architecture/autocad-integration-research.md), [ROADMAP.md](../../ROADMAP.md)

---

## 1. Environment

The evaluation was performed locally on the developer workstation against the installed Autodesk AutoCAD 2027 environment and the bundled Autodesk AutoCAD MCP Server plugin:

- **Operating System:** Windows x64 (`Windows NT 10.0.26200`)
- **Host Application:** Autodesk AutoCAD 2027 (`D:\Autocad\AutoCAD 2027\acad.exe`, file/product version `R26.0.60.0.0`)
- **AutoCAD Release Series:** `R26.0`
- **Hosted .NET Runtime (`acdbmgd.runtimeconfig.json`):** `.NET 10.0` (`tfm: "net10.0"`, `Microsoft.NETCore.App 10.0.0`, `Microsoft.WindowsDesktop.App 10.0.0`, `Microsoft.AspNetCore.App 10.0.0`)
- **Autodesk AutoCAD MCP Bundle Version:** `26.0.386.3319` (`acmcp.dll` / `acmcpcommon.dll`)
- **Bundle Location:** `C:\Program Files\Autodesk\ApplicationPlugins\AutoCAD-MCP-Server-2027.bundle`

---

## 2. Object Discovery (`discoverAutoCADTypes`)

Executing `discoverAutoCADTypes` against the running AutoCAD 2027 instance successfully discovered the following object and entity schemas:

- `LINE`
- `POLYLINE`
- `CIRCLE`
- `ARC`
- `TEXT`
- `LAYER`
- `BLOCKREFERENCE`
- `DIMENSION`

### Schema Findings

- The discovered schemas exposed geometric and entity metadata properties (such as coordinates, layer, linetype, color, and handle fields).
- For all tested schemas in this bundle version (`26.0.386.3319`), the returned `writableFields` collection was empty (`[]`).
- **Engineering Interpretation:** An empty `writableFields` array only establishes that the discovered schemas exposed by this external Autodesk MCP tool surface did not advertise writable fields for MCP-driven mutation. It does **not** establish or imply that the underlying AutoCAD .NET managed API (`acdbmgd.dll`, `acmgd.dll`, `accoremgd.dll`) lacks write capabilities.

---

## 3. Object Querying (`queryAutoCADObjects`)

Executing `queryAutoCADObjects` against the active drawing successfully returned structured entity records containing:

- **Geometry information** (endpoints, vertices, centers, radii, angles).
- **Entity handles** (persistent hexadecimal database handles).
- **Entity types** (e.g., `line`, `polyline`, `circle`, `arc`).
- **Layer information** (layer name assignment).
- **Linetype information** (e.g., `ByLayer` or explicit linetype).
- **Color information** (e.g., `ByLayer` or explicit color value).

### Coordinate and Unit Semantics

- **Coordinate System:** Coordinates were returned in **WCS** (World Coordinate System).
- **Unit Declarations:** Numeric geometry values were returned as raw drawing numbers **without explicit physical unit declarations** attached to the coordinate payloads.
- **Engineering Integrity Requirement:** Because raw numeric coordinates lack embedded unit metadata, unit interpretation (`$INSUNITS` inspection or an explicit caller-supplied unit override) must be established independently before any CEMP engineering calculation, quantity takeoff, or conversion into canonical SI meters (`cemp_units::LengthMeter`).

---

## 4. Template Comparison (`checkAutoCADObjects`)

The `checkAutoCADObjects` tool was evaluated for template-based drawing verification:

1. **Identical Baseline Comparison:**
   When comparing identical drawings against the reference template, `checkAutoCADObjects` returned:
   - `missingCount: 0`
   - `nonStandardCount: 0`
   - `differentCount: 0`

2. **Modified Drawing Comparison (Single Entity Addition):**
   After adding one `LINE` entity to the current drawing, `checkAutoCADObjects` reported:
   - `missingCount: 0`
   - `nonStandardCount: 1`
   - `differentCount: 0`

   The detected non-standard object was reported with exact metadata:
   - **Handle:** `308`
   - **Type:** `line`
   - **Layer:** `0`
   - **Linetype:** `ByLayer`
   - **Color:** `ByLayer`

This experimentally verified deterministic template-based detection of an additional entity in a live AutoCAD 2027 session.

---

## 5. Canvas Manipulation (`manipulateDrawingCanvas`)

The `manipulateDrawingCanvas` tool was tested using the `showme` action targeting entity handle `308`:

- **Object Selection:** Succeeded (`1` object selected).
- **Zoom to Object:** Succeeded (`1` object zoomed in the active viewport).

---

## 6. Installed Tool Inventory

The tested local installation (`AutoCAD-MCP-Server-2027.bundle`, version `26.0.386.3319`) exposed exactly four MCP tools:

1. `discoverAutoCADTypes`
2. `queryAutoCADObjects`
3. `checkAutoCADObjects`
4. `manipulateDrawingCanvas`

No entity creation, geometry update, entity deletion, or layer-creation MCP tool was exposed in this tested installation.

> **Scope Note:** This tool inventory describes only the tested local installation (`26.0.386.3319` on AutoCAD 2027 `R26.0`) and must not be generalized to every Autodesk MCP build or future release.

---

## 7. Local Dependency Workaround

During initial inspection of `C:\Program Files\Autodesk\ApplicationPlugins\AutoCAD-MCP-Server-2027.bundle\Contents`, the bundle was missing a required managed dependency:

- **Missing Assembly:** `ModelContextProtocol.AspNetCore.dll`

To complete the experimental evaluation of the external Autodesk bundle:

1. `ModelContextProtocol.AspNetCore.dll` from the official NuGet package `ModelContextProtocol.AspNetCore/0.4.0-preview.1` was copied into the bundle's `Contents` directory (`C:\Program Files\Autodesk\ApplicationPlugins\AutoCAD-MCP-Server-2027.bundle\Contents\ModelContextProtocol.AspNetCore.dll`).
2. Its assembly identity and cryptographic hash were verified:
   - **Assembly Full Name:** `ModelContextProtocol.AspNetCore, Version=0.4.0.0, Culture=neutral, PublicKeyToken=cc7b13ffcd2ddd51`
   - **Target Framework:** `.NETCoreApp,Version=v8.0`
   - **SHA-256:** `FC36039BB169020E0869C667794E98645751AAAC6761D7701E07797862998D87`
3. **Zero Original Files Overwritten:** No original Autodesk DLL or signature file (`acmcp.dll`, `acmcpcommon.dll`, `aeccmcp.dll`) was modified or overwritten.

> **Important Distinction:** This step is recorded strictly as a local compatibility workaround used to evaluate the pre-installed Autodesk MCP bundle. It is **not** an official Autodesk fix, and CEMP does not depend on or redistribute any files from `AutoCAD-MCP-Server-2027.bundle`.

---

## 8. Architectural Decision

Based on the verified empirical evidence above:

1. **Classification:** The tested Autodesk AutoCAD MCP installation (`26.0.386.3319`) is classified as an **optional external read/query/comparison/canvas provider**.
2. **Not the CEMP Write Adapter:** Because the tested installation exposes only discovery, querying, template comparison, and viewport selection/zoom (`discoverAutoCADTypes`, `queryAutoCADObjects`, `checkAutoCADObjects`, `manipulateDrawingCanvas`) without CEMP's unit enforcement, drawing-context token binding, project revision preconditions, or transactional mutation capabilities, it cannot serve as the CEMP-owned AutoCAD adapter.
3. **Preservation of Topology C (ADR-004):** The CEMP-owned architecture — comprising the Rust core, the M4 stdio worker shim (`Cemp.AutoCad.Worker`), an authenticated current-user-only named pipe, and the in-process CEMP AutoCAD .NET plugin (`Cemp.AutoCad.Plugin`) — remains the required implementation for deterministic read-only inspection (M5.3) and controlled transactional drawing mutations (M5.4).
4. **Strict Separation:** The optional external Autodesk MCP bundle (`AutoCAD-MCP-Server-2027.bundle`) remains untouched and completely separate from CEMP's own plugin bundle (`CEMP.AutoCad.bundle`).
