import React from "react";
import { Menu } from "lucide-react";

interface TopBarProps {
  onOpenMenu: () => void;
  toolCount: number | null;
}

export const TopBar: React.FC<TopBarProps> = ({ onOpenMenu, toolCount }) => {
  return (
    <header
      className="flex items-center justify-between px-4 py-3 border-b shrink-0"
      style={{ borderColor: "var(--rule)" }}
    >
      <button
        type="button"
        onClick={onOpenMenu}
        aria-label="Open menu"
        className="flex h-8 w-8 items-center justify-center border"
        style={{
          borderColor: "var(--rule)",
          borderRadius: "2px",
          color: "var(--ink)",
        }}
      >
        <Menu className="h-4 w-4" />
      </button>

      <div className="micro-label font-semibold tracking-[0.26em] text-[12px]">
        CEMP
      </div>

      {/* Dimension-line framed tool count */}
      <div className="flex flex-col items-end">
        <div className="flex items-baseline gap-1.5">
          <span className="font-mono-num text-xl font-semibold leading-none">
            {toolCount !== null ? toolCount : "—"}
          </span>
          <span className="micro-label" style={{ color: "var(--ink-muted)" }}>
            TOOLS
          </span>
        </div>
        <div className="mt-1 flex items-center w-full">
          <span
            className="h-1.5 w-px"
            style={{ backgroundColor: "var(--ink-muted)" }}
          />
          <span
            className="h-px flex-1"
            style={{ backgroundColor: "var(--ink-muted)" }}
          />
          <span
            className="h-1.5 w-px"
            style={{ backgroundColor: "var(--ink-muted)" }}
          />
        </div>
      </div>
    </header>
  );
};
