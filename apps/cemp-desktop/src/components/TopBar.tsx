import React from "react";
import type { TranslationDict } from "../i18n/translations";

interface TopBarProps {
  appVersion: string;
  toolCount: number | null;
  serverRunning: boolean;
  t: TranslationDict;
}

export const TopBar: React.FC<TopBarProps> = ({
  appVersion,
  toolCount,
  serverRunning,
  t,
}) => {
  return (
    <header
      className="fixed top-0 left-0 right-0 z-40 h-14 px-4 flex items-center justify-between backdrop-blur-xl"
      style={{
        backgroundColor: "rgba(16, 19, 27, 0.88)",
        boxShadow: "0 1px 8px rgba(0, 0, 0, 0.35)",
      }}
    >
      <div className="flex items-center gap-2.5">
        <div className="flex items-center gap-1.5 pr-1" aria-hidden="true">
          <span
            className="w-2.5 h-2.5 rounded-full"
            style={{ backgroundColor: "rgba(255, 180, 171, 0.78)" }}
          />
          <span
            className="w-2.5 h-2.5 rounded-full"
            style={{ backgroundColor: "rgba(5, 102, 217, 0.8)" }}
          />
          <span
            className="w-2.5 h-2.5 rounded-full"
            style={{ backgroundColor: "rgba(0, 110, 75, 0.85)" }}
          />
        </div>
        <div className="flex items-center gap-1.5">
          <span
            className="text-sm font-semibold tracking-tight"
            style={{ color: "var(--on-surface)" }}
          >
            CEMP
          </span>
          <span
            className="font-mono-num px-1.5 py-0.5 rounded text-[11px] font-medium"
            style={{
              backgroundColor: "var(--surface-card)",
              color: "var(--on-surface-variant)",
            }}
          >
            v{appVersion}
          </span>
        </div>
      </div>

      <div
        className="flex items-center gap-1.5 px-2.5 py-1 rounded"
        style={{ backgroundColor: "var(--surface-low)" }}
      >
        <span
          className={`w-1.5 h-1.5 rounded-full ${serverRunning ? "pulse-dot" : ""}`}
          style={{
            backgroundColor: serverRunning ? "var(--tertiary)" : "var(--outline)",
          }}
        />
        <span
          className="font-mono-num text-xs font-medium"
          style={{ color: "var(--on-surface-variant)" }}
        >
          {toolCount !== null ? toolCount : "—"} {t.topbar.toolsUnit}
        </span>
      </div>
    </header>
  );
};
