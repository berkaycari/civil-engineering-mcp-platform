import React, { useEffect, useMemo, useRef, useState } from "react";
import { Check, ChevronDown, ChevronUp, Copy, Search } from "lucide-react";
import type { TranslationDict } from "../i18n/translations";
import type { CatalogToolDetail, ToolCatalogResponse } from "../types/cemp";

interface ToolsScreenProps {
  catalog: ToolCatalogResponse | null;
  t: TranslationDict;
}

type CategoryKey = "all" | "structural" | "cad" | "excel" | "schedule" | "system";

function classifyTool(tool: CatalogToolDetail): CategoryKey {
  const n = tool.tool_name.toLowerCase();
  if (
    n.includes("sap2000") ||
    n.includes("rfem") ||
    n.includes("structural") ||
    n.includes("dask")
  ) {
    return "structural";
  }
  if (n.includes("autocad") || n.includes("dxf")) {
    return "cad";
  }
  if (n.includes("excel")) {
    return "excel";
  }
  if (n.includes("schedule") || n.includes("primavera")) {
    return "schedule";
  }
  return "system";
}

export const ToolsScreen: React.FC<ToolsScreenProps> = ({ catalog, t }) => {
  const [query, setQuery] = useState("");
  const [category, setCategory] = useState<CategoryKey>("all");
  const [expandedTool, setExpandedTool] = useState<string | null>(null);
  const [copiedTool, setCopiedTool] = useState<string | null>(null);

  const chipsRef = useRef<HTMLDivElement>(null);
  const dragRef = useRef({ active: false, startX: 0, startScroll: 0, moved: false });

  // Mouse wheel scrolls the chip row horizontally (non-passive so the page does not also scroll).
  useEffect(() => {
    const el = chipsRef.current;
    if (!el) return;
    const onWheel = (e: WheelEvent) => {
      if (el.scrollWidth <= el.clientWidth) return;
      const delta = Math.abs(e.deltaX) > Math.abs(e.deltaY) ? e.deltaX : e.deltaY;
      if (delta === 0) return;
      e.preventDefault();
      el.scrollLeft += delta;
    };
    el.addEventListener("wheel", onWheel, { passive: false });
    return () => el.removeEventListener("wheel", onWheel);
  }, []);

  const tools = catalog?.snapshot.tools ?? [];

  const categoryLabels: Record<CategoryKey, string> = {
    all: t.tools.catAll,
    structural: t.tools.catStructural,
    cad: t.tools.catCad,
    excel: t.tools.catExcel,
    schedule: t.tools.catSchedule,
    system: t.tools.catSystem,
  };

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    return tools.filter((tool) => {
      if (category !== "all" && classifyTool(tool) !== category) {
        return false;
      }
      if (!q) return true;
      return (
        tool.tool_name.toLowerCase().includes(q) ||
        tool.summary.toLowerCase().includes(q) ||
        tool.description.toLowerCase().includes(q)
      );
    });
  }, [tools, query, category]);

  const handleCopy = async (name: string) => {
    try {
      await navigator.clipboard.writeText(name);
      setCopiedTool(name);
      setTimeout(() => setCopiedTool(null), 1400);
    } catch {
      // Clipboard may be unavailable in test environments
    }
  };

  const isLive = catalog?.mode === "live";

  return (
    <div className="flex flex-1 flex-col gap-3 pb-4 screen-enter">
      {/* Header */}
      <div className="flex items-center justify-between pt-1">
        <div className="flex items-center gap-2">
          <h1
            className="text-lg font-semibold tracking-tight"
            style={{ color: "var(--on-surface)" }}
          >
            {t.tools.title}
          </h1>
          <span
            className="font-mono-num px-2 py-0.5 rounded-full text-[11px] font-semibold"
            style={{
              backgroundColor: "var(--surface-high)",
              color: "var(--primary)",
            }}
          >
            {filtered.length}
          </span>
        </div>

        <div
          className="flex items-center gap-1.5 px-2.5 py-1 rounded-full"
          style={{ backgroundColor: "var(--surface-low)" }}
        >
          <span
            className={`w-1.5 h-1.5 rounded-full ${isLive ? "pulse-dot" : ""}`}
            style={{
              backgroundColor: isLive ? "var(--tertiary)" : "var(--outline)",
            }}
          />
          <span
            className="font-mono-num text-[11px] font-medium"
            style={{ color: "var(--on-surface-variant)" }}
          >
            {isLive ? t.tools.liveBadge : t.tools.offlineBadge}
          </span>
        </div>
      </div>

      {/* Search */}
      <div className="relative w-full">
        <Search
          className="w-4 h-4 absolute left-3 top-2.5 pointer-events-none"
          style={{ color: "var(--outline)" }}
        />
        <input
          type="text"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          placeholder={t.tools.searchPlaceholder}
          aria-label={t.tools.searchPlaceholder}
          className="w-full pl-9 pr-3 py-2 rounded-lg text-xs outline-none transition-colors"
          style={{
            backgroundColor: "var(--surface-low)",
            color: "var(--on-surface)",
          }}
        />
      </div>

      {/* Category Chips */}
      <div
        ref={chipsRef}
        className="flex items-center gap-1.5 overflow-x-auto pb-1 no-scrollbar min-[480px]:flex-wrap cursor-grab active:cursor-grabbing"
        onMouseDown={(e) => {
          const el = chipsRef.current;
          if (!el) return;
          dragRef.current = {
            active: true,
            startX: e.clientX,
            startScroll: el.scrollLeft,
            moved: false,
          };
        }}
        onMouseMove={(e) => {
          const el = chipsRef.current;
          const d = dragRef.current;
          if (!el || !d.active) return;
          const dx = e.clientX - d.startX;
          if (Math.abs(dx) > 4) d.moved = true;
          el.scrollLeft = d.startScroll - dx;
        }}
        onMouseUp={() => {
          dragRef.current.active = false;
        }}
        onMouseLeave={() => {
          dragRef.current.active = false;
        }}
        onClickCapture={(e) => {
          if (dragRef.current.moved) {
            e.stopPropagation();
            e.preventDefault();
            dragRef.current.moved = false;
          }
        }}
      >
        {(
          ["all", "structural", "cad", "excel", "schedule", "system"] as const
        ).map((key) => {
          const active = category === key;
          return (
            <button
              key={key}
              type="button"
              onClick={() => setCategory(key)}
              className="px-3 py-1 rounded-full font-mono-num text-[11px] shrink-0 transition-all active:scale-95 cursor-pointer"
              style={{
                backgroundColor: active
                  ? "var(--primary-container)"
                  : "var(--surface-low)",
                color: active
                  ? "var(--on-primary-container)"
                  : "var(--outline)",
                fontWeight: active ? 600 : 500,
              }}
            >
              {categoryLabels[key]}
            </button>
          );
        })}
      </div>

      {/* Tool List */}
      <div className="flex flex-col gap-2">
        {filtered.length === 0 ? (
          <div
            className="py-10 text-center text-xs rounded-xl"
            style={{
              backgroundColor: "var(--surface-low)",
              color: "var(--outline)",
            }}
          >
            {t.tools.noMatches}
          </div>
        ) : (
          filtered.map((tool) => {
            const expanded = expandedTool === tool.tool_name;
            const cat = classifyTool(tool);
            const reqParams = tool.required_parameters.map((p) => p.name);
            const isCopied = copiedTool === tool.tool_name;

            return (
              <div
                key={tool.tool_name}
                className="rounded-xl overflow-hidden transition-colors"
                style={{ backgroundColor: "var(--surface-card)" }}
              >
                <button
                  type="button"
                  onClick={() =>
                    setExpandedTool(expanded ? null : tool.tool_name)
                  }
                  className="w-full p-3.5 flex items-center justify-between gap-2 text-left cursor-pointer hover:brightness-110 transition-all"
                >
                  <div className="flex items-center gap-2 min-w-0">
                    <span
                      className="w-1.5 h-1.5 rounded-full shrink-0"
                      style={{
                        backgroundColor: tool.active
                          ? "var(--tertiary)"
                          : "var(--primary-container)",
                      }}
                    />
                    <span
                      className="font-mono-num text-xs font-semibold truncate"
                      style={{ color: "var(--on-surface)" }}
                    >
                      {tool.tool_name}
                    </span>
                    <span
                      className="px-1.5 py-0.5 rounded font-mono-num text-[10px] shrink-0"
                      style={{
                        backgroundColor: "var(--surface-highest)",
                        color: "var(--outline)",
                      }}
                    >
                      {categoryLabels[cat]}
                    </span>
                  </div>
                  {expanded ? (
                    <ChevronUp
                      className="w-4 h-4 shrink-0"
                      style={{ color: "var(--outline)" }}
                    />
                  ) : (
                    <ChevronDown
                      className="w-4 h-4 shrink-0"
                      style={{ color: "var(--outline)" }}
                    />
                  )}
                </button>

                {expanded && (
                  <div className="px-3.5 pb-3.5 space-y-2.5 screen-enter">
                    <p
                      className="text-xs leading-relaxed"
                      style={{ color: "var(--on-surface-variant)" }}
                    >
                      {tool.description}
                    </p>

                    <div
                      className="rounded-lg px-3 py-2 flex items-center justify-between gap-2 font-mono-num text-[11px]"
                      style={{ backgroundColor: "var(--surface-low)" }}
                    >
                      <span style={{ color: "var(--outline)" }}>
                        {t.tools.requiredLabel}
                      </span>
                      <span
                        className="truncate text-right"
                        style={{ color: "var(--on-surface)" }}
                        title={reqParams.join(", ")}
                      >
                        {reqParams.length > 0
                          ? reqParams.join(", ")
                          : t.tools.noneLabel}
                      </span>
                    </div>

                    <div className="flex justify-end">
                      <button
                        type="button"
                        onClick={() => void handleCopy(tool.tool_name)}
                        className="flex items-center gap-1.5 px-3 py-1 rounded-full font-mono-num text-[11px] font-medium transition-all active:scale-95 cursor-pointer"
                        style={{
                          backgroundColor: isCopied
                            ? "var(--tertiary)"
                            : "var(--surface-high)",
                          color: isCopied
                            ? "var(--on-tertiary)"
                            : "var(--on-surface)",
                        }}
                      >
                        {isCopied ? (
                          <Check className="w-3.5 h-3.5" />
                        ) : (
                          <Copy className="w-3.5 h-3.5" />
                        )}
                        <span>
                          {isCopied ? t.tools.copiedBtn : t.tools.copyBtn}
                        </span>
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
