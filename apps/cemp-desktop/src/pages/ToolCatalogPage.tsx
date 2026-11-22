import React, { useMemo, useState } from "react";
import { Check, Copy, Search, ShieldCheck } from "lucide-react";
import type { CatalogToolDetail, ToolCatalogResponse } from "../types/cemp";
import { StatusBadge } from "../components/StatusBadge";
import { SchemaViewer } from "../components/SchemaViewer";

interface ToolCatalogPageProps {
  catalog: ToolCatalogResponse | null;
}

export const ToolCatalogPage: React.FC<ToolCatalogPageProps> = ({ catalog }) => {
  const [search, setSearch] = useState("");
  const [profileFilter, setProfileFilter] = useState("all");
  const [integrationFilter, setIntegrationFilter] = useState("all");
  const [selectedName, setSelectedName] = useState<string | null>(null);
  const [copiedName, setCopiedName] = useState(false);

  const tools = catalog?.snapshot.tools ?? [];

  const profileOptions = useMemo(() => {
    const set = new Set(tools.map((t) => t.profile));
    return ["all", ...Array.from(set).sort()];
  }, [tools]);

  const integrationOptions = useMemo(() => {
    const set = new Set(tools.map((t) => t.integration_id));
    return ["all", ...Array.from(set).sort()];
  }, [tools]);

  const filteredTools = useMemo(() => {
    const q = search.trim().toLowerCase();
    return tools.filter((t) => {
      if (profileFilter !== "all" && t.profile !== profileFilter) return false;
      if (integrationFilter !== "all" && t.integration_id !== integrationFilter) {
        return false;
      }
      if (!q) return true;
      return (
        t.tool_name.toLowerCase().includes(q) ||
        t.description.toLowerCase().includes(q) ||
        t.summary.toLowerCase().includes(q) ||
        t.domain.toLowerCase().includes(q) ||
        t.tags.some((tag) => tag.toLowerCase().includes(q)) ||
        t.operations.some((op) => op.operation_id.toLowerCase().includes(q))
      );
    });
  }, [tools, search, profileFilter, integrationFilter]);

  const selectedTool: CatalogToolDetail | null = useMemo(() => {
    if (filteredTools.length === 0) return null;
    if (selectedName) {
      const found = filteredTools.find((t) => t.tool_name === selectedName);
      if (found) return found;
    }
    return filteredTools[0];
  }, [filteredTools, selectedName]);

  const handleCopyName = async (name: string) => {
    try {
      await navigator.clipboard.writeText(name);
      setCopiedName(true);
      setTimeout(() => setCopiedName(false), 1500);
    } catch {
      // ignore headless clipboard errors
    }
  };

  return (
    <div className="flex h-full flex-col space-y-4">
      {/* Header */}
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <div className="flex items-center gap-2.5">
            <h1 className="text-lg font-bold tracking-tight">Tool Catalog</h1>
            <StatusBadge
              label={
                catalog?.mode === "live"
                  ? "LIVE MCP tools/list"
                  : "OFFLINE CANONICAL REGISTRY"
              }
              tone={catalog?.mode === "live" ? "success" : "info"}
            />
          </div>
          <p className="text-xs" style={{ color: "var(--cemp-text-muted)" }}>
            Showing {filteredTools.length} of {catalog?.snapshot.total_tools ?? 0} registered MCP
            tools ({catalog?.snapshot.total_operations ?? 0} discrete sub-operations).
          </p>
        </div>
      </div>

      {/* Filters */}
      <div className="flex flex-wrap items-center gap-2.5">
        <div className="relative flex-1 min-w-60">
          <Search
            className="absolute left-2.5 top-2 h-3.5 w-3.5"
            style={{ color: "var(--cemp-text-muted)" }}
          />
          <input
            type="text"
            value={search}
            onChange={(e) => setSearch(e.target.value)}
            placeholder="Search tools, descriptions, tags, or sub-operations..."
            aria-label="Search MCP tools"
            className="w-full rounded border pl-8 pr-3 py-1.5 text-xs outline-none"
            style={{
              backgroundColor: "var(--cemp-surface)",
              borderColor: "var(--cemp-border-strong)",
              color: "var(--cemp-text)",
            }}
          />
        </div>

        <select
          aria-label="Filter by profile"
          value={profileFilter}
          onChange={(e) => setProfileFilter(e.target.value)}
          className="rounded border px-2.5 py-1.5 text-xs outline-none"
          style={{
            backgroundColor: "var(--cemp-surface)",
            borderColor: "var(--cemp-border-strong)",
            color: "var(--cemp-text)",
          }}
        >
          {profileOptions.map((p) => (
            <option key={p} value={p}>
              Profile: {p}
            </option>
          ))}
        </select>

        <select
          aria-label="Filter by integration"
          value={integrationFilter}
          onChange={(e) => setIntegrationFilter(e.target.value)}
          className="rounded border px-2.5 py-1.5 text-xs outline-none"
          style={{
            backgroundColor: "var(--cemp-surface)",
            borderColor: "var(--cemp-border-strong)",
            color: "var(--cemp-text)",
          }}
        >
          {integrationOptions.map((i) => (
            <option key={i} value={i}>
              Integration: {i}
            </option>
          ))}
        </select>
      </div>

      {/* Master-Detail Split */}
      <div className="grid flex-1 min-h-0 grid-cols-1 lg:grid-cols-12 gap-4">
        {/* Left List */}
        <div
          className="lg:col-span-5 overflow-y-auto rounded-md border divide-y"
          style={{
            backgroundColor: "var(--cemp-surface)",
            borderColor: "var(--cemp-border)",
          }}
        >
          {filteredTools.length === 0 ? (
            <div
              className="p-6 text-center text-xs"
              style={{ color: "var(--cemp-text-muted)" }}
            >
              No tools matched the current filter criteria.
            </div>
          ) : (
            filteredTools.map((tool) => {
              const selected = selectedTool?.tool_name === tool.tool_name;
              return (
                <button
                  key={tool.tool_name}
                  type="button"
                  onClick={() => setSelectedName(tool.tool_name)}
                  className="w-full text-left px-3.5 py-2.5 transition-colors border-b"
                  style={{
                    borderColor: "var(--cemp-border)",
                    backgroundColor: selected
                      ? "var(--cemp-accent-soft)"
                      : "transparent",
                  }}
                >
                  <div className="flex items-center justify-between gap-2">
                    <span className="font-mono-code text-xs font-semibold truncate">
                      {tool.tool_name}
                    </span>
                    <div className="flex items-center gap-1 shrink-0">
                      <StatusBadge
                        label={tool.risk_code}
                        tone={
                          tool.risk_code === "RO"
                            ? "info"
                            : tool.risk_code === "MUT" || tool.risk_code === "ANL"
                            ? "warning"
                            : "neutral"
                        }
                      />
                      <span
                        className="text-[10.5px] uppercase"
                        style={{ color: "var(--cemp-text-muted)" }}
                      >
                        {tool.profile}
                      </span>
                    </div>
                  </div>
                  <p
                    className="mt-1 line-clamp-2 text-[11.5px]"
                    style={{ color: "var(--cemp-text-secondary)" }}
                  >
                    {tool.description}
                  </p>
                </button>
              );
            })
          )}
        </div>

        {/* Right Detail Panel */}
        <div
          className="lg:col-span-7 overflow-y-auto rounded-md border p-4 space-y-4"
          style={{
            backgroundColor: "var(--cemp-surface)",
            borderColor: "var(--cemp-border)",
          }}
        >
          {!selectedTool ? (
            <div
              className="p-6 text-center text-xs"
              style={{ color: "var(--cemp-text-muted)" }}
            >
              Select an MCP tool from the catalog to inspect its schema and preconditions.
            </div>
          ) : (
            <>
              <div className="flex flex-wrap items-start justify-between gap-2 pb-3 border-b" style={{ borderColor: "var(--cemp-border)" }}>
                <div className="space-y-1">
                  <div className="flex items-center gap-2">
                    <h2 className="font-mono-code text-sm font-bold">
                      {selectedTool.tool_name}
                    </h2>
                    <button
                      type="button"
                      onClick={() => handleCopyName(selectedTool.tool_name)}
                      className="inline-flex items-center gap-1 rounded border px-2 py-0.5 text-[11px] hover:opacity-80"
                      style={{
                        borderColor: "var(--cemp-border)",
                        color: "var(--cemp-text-secondary)",
                      }}
                    >
                      {copiedName ? (
                        <>
                          <Check className="h-3 w-3" />
                          Copied
                        </>
                      ) : (
                        <>
                          <Copy className="h-3 w-3" />
                          Copy Name
                        </>
                      )}
                    </button>
                  </div>
                  <p
                    className="text-xs leading-relaxed"
                    style={{ color: "var(--cemp-text-secondary)" }}
                  >
                    {selectedTool.description}
                  </p>
                </div>

                <div className="flex flex-wrap gap-1.5">
                  <StatusBadge
                    label={selectedTool.active ? "Active in Profile" : "Inactive Profile"}
                    tone={selectedTool.active ? "success" : "neutral"}
                  />
                  <StatusBadge
                    label={selectedTool.integration_id}
                    tone="info"
                  />
                </div>
              </div>

              {/* Governance / Preconditions */}
              <div
                className="grid grid-cols-2 md:grid-cols-4 gap-2 rounded border p-3 text-xs"
                style={{
                  backgroundColor: "var(--cemp-surface-muted)",
                  borderColor: "var(--cemp-border)",
                }}
              >
                <div>
                  <div style={{ color: "var(--cemp-text-muted)" }}>Risk / Scope</div>
                  <div className="font-mono-code font-medium">
                    {selectedTool.risk_code} · {selectedTool.permission_scope}
                  </div>
                </div>
                <div>
                  <div style={{ color: "var(--cemp-text-muted)" }}>Approval Gate</div>
                  <div className="font-medium">
                    {selectedTool.requires_approval ? "Explicit approved=true" : "Not required"}
                  </div>
                </div>
                <div>
                  <div style={{ color: "var(--cemp-text-muted)" }}>Preview Token</div>
                  <div className="font-medium">
                    {selectedTool.requires_preview_token ? "Required" : "No"}
                  </div>
                </div>
                <div>
                  <div style={{ color: "var(--cemp-text-muted)" }}>Max Verification</div>
                  <div className="font-medium flex items-center gap-1">
                    <ShieldCheck className="h-3.5 w-3.5" style={{ color: "var(--cemp-accent)" }} />
                    {selectedTool.max_verification_level}
                  </div>
                </div>
              </div>

              {selectedTool.operations.length > 0 && (
                <div>
                  <h4
                    className="mb-1.5 text-xs font-semibold uppercase tracking-wider"
                    style={{ color: "var(--cemp-text-muted)" }}
                  >
                    Indexed Sub-Operations ({selectedTool.operations.length})
                  </h4>
                  <div className="flex flex-wrap gap-1.5">
                    {selectedTool.operations.slice(0, 24).map((op) => (
                      <span
                        key={op.operation_id}
                        title={op.summary}
                        className="font-mono-code rounded border px-2 py-0.5 text-[11px]"
                        style={{
                          borderColor: "var(--cemp-border)",
                          backgroundColor: "var(--cemp-surface-muted)",
                        }}
                      >
                        {op.operation_id}
                      </span>
                    ))}
                    {selectedTool.operations.length > 24 && (
                      <span
                        className="text-[11px] px-2 py-0.5"
                        style={{ color: "var(--cemp-text-muted)" }}
                      >
                        +{selectedTool.operations.length - 24} more
                      </span>
                    )}
                  </div>
                </div>
              )}

              <SchemaViewer
                requiredParameters={selectedTool.required_parameters}
                optionalParameters={selectedTool.optional_parameters}
                inputSchema={selectedTool.input_schema}
              />
            </>
          )}
        </div>
      </div>
    </div>
  );
};
