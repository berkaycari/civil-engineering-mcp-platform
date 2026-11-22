import React, { useMemo, useState } from "react";
import { Search } from "lucide-react";
import type { ToolCatalogResponse } from "../types/cemp";

interface ToolsScreenProps {
  catalog: ToolCatalogResponse | null;
}

export const ToolsScreen: React.FC<ToolsScreenProps> = ({ catalog }) => {
  const [query, setQuery] = useState("");
  const [expandedTool, setExpandedTool] = useState<string | null>(null);
  const [copiedTool, setCopiedTool] = useState<string | null>(null);

  const tools = catalog?.snapshot.tools ?? [];

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return tools;
    return tools.filter(
      (t) =>
        t.tool_name.toLowerCase().includes(q) ||
        t.summary.toLowerCase().includes(q) ||
        t.description.toLowerCase().includes(q)
    );
  }, [tools, query]);

  const handleCopy = async (name: string) => {
    try {
      await navigator.clipboard.writeText(name);
      setCopiedTool(name);
      setTimeout(() => setCopiedTool(null), 1400);
    } catch {
      // Clipboard may be unavailable in test environments
    }
  };

  return (
    <div className="flex flex-1 flex-col min-h-0">
      <div
        className="px-4 py-2.5 border-b flex items-center justify-between"
        style={{ borderColor: "var(--rule)", backgroundColor: "var(--paper-2)" }}
      >
        <span className="micro-label font-semibold">
          Tools ({filtered.length})
        </span>
        <span
          className="micro-label font-mono-num"
          style={{ color: catalog?.mode === "live" ? "var(--ok)" : "var(--ink-muted)" }}
        >
          {catalog?.mode === "live" ? "LIVE" : "OFFLINE REGISTRY"}
        </span>
      </div>

      <div className="px-4 py-2.5 border-b" style={{ borderColor: "var(--rule)" }}>
        <div className="relative">
          <Search
            className="absolute left-2.5 top-2 h-3.5 w-3.5"
            style={{ color: "var(--ink-muted)" }}
          />
          <input
            type="text"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder="Filter tools…"
            aria-label="Search tools"
            className="w-full border pl-8 pr-2.5 py-1.5 text-xs outline-none"
            style={{
              backgroundColor: "var(--paper)",
              borderColor: "var(--rule)",
              borderRadius: "2px",
              color: "var(--ink)",
            }}
          />
        </div>
      </div>

      <div className="flex-1 overflow-y-auto divide-y" style={{ borderColor: "var(--rule)" }}>
        {filtered.length === 0 ? (
          <div
            className="px-4 py-8 text-center text-xs"
            style={{ color: "var(--ink-muted)" }}
          >
            No matching tools.
          </div>
        ) : (
          filtered.map((tool) => {
            const expanded = expandedTool === tool.tool_name;
            const reqParams = tool.required_parameters.map((p) => p.name);
            return (
              <div
                key={tool.tool_name}
                className="border-b"
                style={{ borderColor: "var(--rule)" }}
              >
                <button
                  type="button"
                  onClick={() =>
                    setExpandedTool(expanded ? null : tool.tool_name)
                  }
                  className="w-full px-4 py-2.5 text-left"
                >
                  <div className="font-mono-num text-xs font-medium truncate">
                    {tool.tool_name}
                  </div>
                  <div
                    className="text-[11px] truncate mt-0.5"
                    style={{ color: "var(--ink-muted)" }}
                  >
                    {tool.summary}
                  </div>
                </button>

                {expanded && (
                  <div
                    className="px-4 pb-3 pt-1 space-y-2 text-xs border-t"
                    style={{
                      borderColor: "var(--rule)",
                      backgroundColor: "var(--paper-2)",
                    }}
                  >
                    <p className="leading-relaxed">{tool.description}</p>
                    <div
                      className="font-mono-num text-[11px]"
                      style={{ color: "var(--ink-muted)" }}
                    >
                      Required:{" "}
                      {reqParams.length > 0 ? reqParams.join(", ") : "none"}
                    </div>
                    <div>
                      <button
                        type="button"
                        onClick={() => void handleCopy(tool.tool_name)}
                        className="border px-2.5 py-1 text-[11px] font-medium"
                        style={{
                          borderColor: "var(--rule)",
                          borderRadius: "2px",
                          color: "var(--ink)",
                        }}
                      >
                        {copiedTool === tool.tool_name ? "Copied" : "Copy name"}
                      </button>
                    </div>
                  </div>
                )}
              </div>
            );
          })
        )}
      </div>
    </div>
  );
};
