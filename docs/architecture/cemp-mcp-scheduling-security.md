# CEMP MCP Scheduling Security Boundaries (`M7.7`)

## 1. Workspace & Path Containment

All file-based inputs and outputs (`schedule_model_file`, `extraction_batch_file`, `human_review_file`, `template.template_file`, `xer_file`, `baseline_model_file`, `target_model_file`, `output_file`) are validated by `apps/cemp-mcp/src/workflows/scheduling/mod.rs` using `cemp_project::manifest::resolve_safe_workspace_path` plus explicit lexical & canonical checks:

- Rejects empty paths, leading/trailing whitespace, NUL bytes, and ASCII control characters.
- Rejects `..` parent traversal segments, Unix/UNC root prefixes (`/` or `\\server\share`), Windows drive prefixes (`C:\...`), and Windows Alternate Data Streams (`path:stream`).
- Canonicalizes both workspace root and target file/parent directory to block symlinks and Windows NTFS junctions pointing outside the workspace root (`workspace_boundary_violation`).
- Uses `cemp_primavera::write_export_artifact_atomic` for exports:
  - Blocks overwriting existing destination files unless `overwrite_authorized: true`.
  - Unconditionally blocks overwriting any protected input/template/review source file (`protected_sources`) even when `overwrite_authorized: true`.
  - Writes to a sibling temporary file, verifies written SHA-256 digest against the exported payload, and atomically renames into `output_file`.

## 2. Input & Resource Exhaustion Controls

Enforced across both the JSON-RPC stdio transport (`apps/cemp-mcp/src/stdio_transport.rs`) and `SchedulingMcpLimits` (`apps/cemp-mcp/src/workflows/scheduling/mod.rs`):

| Layer | Control | Default Limit | Hard Server Ceiling | Error Behavior |
| --- | --- | --- | --- | --- |
| JSON-RPC Stdio (`receive`) | Single-line frame bytes (`MAX_MCP_JSONRPC_LINE_BYTES`) | 16 MiB | 16 MiB | JSON-RPC `-32600` (`InvalidRequest`), connection remains non-panicking |
| JSON-RPC Stdio (`receive`) | Iterative JSON nesting pre-scan (`MAX_MCP_JSONRPC_DEPTH`) | 64 | 64 | JSON-RPC `-32600` before `serde_json` DOM allocation |
| Tool Parameters | `limits.max_request_bytes` | 8 MiB | 64 MiB | `resource_limit_exceeded` |
| Tool Parameters | `limits.max_json_depth` | 32 | 64 | `resource_limit_exceeded` |
| File Reads | `limits.max_file_bytes` | 16 MiB | 64 MiB | `file_too_large` (streamed bounded reader `take(max + 1)`) |
| Model Entities | `max_activities` / `max_wbs` / `max_dependencies` / etc. | 50k / 10k / 200k | Configurable downward | `resource_limit_exceeded` |
| Tool Responses | `limits.max_output_bytes` + `max_detail_items` | 8 MiB / 200 items | 64 MiB / 10,000 items | `MCP_OUTPUT_SIZE_EXCEEDED` bounded error envelope |
| Request Deserialization | `#[serde(deny_unknown_fields)]` across MCP DTOs & domain types | Strict | Strict | Unknown fields rejected deterministically |

## 3. Non-Goals & Disabled Capabilities

- Zero unrestricted shell execution, arbitrary file read/write, or dynamic path templating.
- Zero live Oracle Primavera P6 COM, database, or REST calls (`M7.8` scope).
- Zero Python worker / OCR / external LLM execution (`M8` scope).
- Zero cross-crate coupling to `cemp-structural` or DASK workspace files.
