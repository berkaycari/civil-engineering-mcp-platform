import React from "react";
import {
  Activity,
  Blocks,
  LayoutDashboard,
  ScrollText,
  Settings,
  Sun,
  Moon,
  Wrench,
} from "lucide-react";
import type { DesktopTheme, NavSection, ServerStatusSnapshot } from "../types/cemp";
import { serverStateTone, StatusBadge } from "./StatusBadge";

interface SidebarProps {
  activeSection: NavSection;
  onSelect: (section: NavSection) => void;
  serverStatus: ServerStatusSnapshot | null;
  theme: DesktopTheme;
  onToggleTheme: () => void;
  cempVersion: string;
}

const NAV_ITEMS: Array<{
  id: NavSection;
  label: string;
  icon: React.ComponentType<{ className?: string }>;
}> = [
  { id: "dashboard", label: "Dashboard", icon: LayoutDashboard },
  { id: "catalog", label: "Tool Catalog", icon: Wrench },
  { id: "integrations", label: "Integrations", icon: Blocks },
  { id: "logs", label: "Logs", icon: ScrollText },
  { id: "settings", label: "Settings", icon: Settings },
];

export const Sidebar: React.FC<SidebarProps> = ({
  activeSection,
  onSelect,
  serverStatus,
  theme,
  onToggleTheme,
  cempVersion,
}) => {
  const state = serverStatus?.state ?? "STOPPED";
  return (
    <aside
      className="flex h-full w-60 shrink-0 flex-col border-r select-none"
      style={{
        backgroundColor: "var(--cemp-surface)",
        borderColor: "var(--cemp-border)",
      }}
    >
      {/* Brand Header */}
      <div
        className="flex items-center justify-between px-4 py-3.5 border-b"
        style={{ borderColor: "var(--cemp-border)" }}
      >
        <div className="flex items-center gap-2.5">
          <div
            className="flex h-8 w-8 items-center justify-center rounded border text-sm font-bold tracking-tight"
            style={{
              backgroundColor: "var(--cemp-accent)",
              color: "var(--cemp-accent-fg)",
              borderColor: "var(--cemp-accent)",
            }}
          >
            CE
          </div>
          <div>
            <div className="text-sm font-bold tracking-wider">CEMP</div>
            <div
              className="text-[11px] leading-none"
              style={{ color: "var(--cemp-text-muted)" }}
            >
              Desktop v{cempVersion}
            </div>
          </div>
        </div>
        <button
          type="button"
          onClick={onToggleTheme}
          title="Toggle color theme"
          className="rounded p-1.5 transition-colors hover:opacity-80 border"
          style={{
            borderColor: "var(--cemp-border)",
            color: "var(--cemp-text-secondary)",
          }}
        >
          {theme === "light" ? (
            <Moon className="h-3.5 w-3.5" />
          ) : (
            <Sun className="h-3.5 w-3.5" />
          )}
        </button>
      </div>

      {/* Navigation */}
      <nav className="flex-1 space-y-1 p-2.5" aria-label="Primary Navigation">
        {NAV_ITEMS.map((item) => {
          const Icon = item.icon;
          const active = activeSection === item.id;
          return (
            <button
              key={item.id}
              type="button"
              onClick={() => onSelect(item.id)}
              className="flex w-full items-center gap-2.5 rounded px-3 py-2 text-left text-[13px] font-medium transition-colors"
              style={{
                backgroundColor: active
                  ? "var(--cemp-accent-soft)"
                  : "transparent",
                color: active
                  ? "var(--cemp-accent)"
                  : "var(--cemp-text-secondary)",
              }}
            >
              <Icon className="h-4 w-4 shrink-0" />
              <span>{item.label}</span>
            </button>
          );
        })}
      </nav>

      {/* Persistent Server Status Footer */}
      <div
        className="border-t p-3 space-y-2"
        style={{
          borderColor: "var(--cemp-border)",
          backgroundColor: "var(--cemp-surface-muted)",
        }}
      >
        <div className="flex items-center justify-between">
          <span
            className="flex items-center gap-1.5 text-[11px] font-semibold uppercase tracking-wider"
            style={{ color: "var(--cemp-text-muted)" }}
          >
            <Activity className="h-3.5 w-3.5" />
            MCP Server
          </span>
          <StatusBadge label={state} tone={serverStateTone(state)} dot />
        </div>
        <div
          className="font-mono-code truncate text-[11px]"
          style={{ color: "var(--cemp-text-secondary)" }}
          title={serverStatus?.endpoint ?? "Not listening"}
        >
          {serverStatus?.endpoint ?? "127.0.0.1 (stopped)"}
        </div>
        {serverStatus?.pid && (
          <div
            className="flex items-center justify-between text-[11px]"
            style={{ color: "var(--cemp-text-muted)" }}
          >
            <span>PID {serverStatus.pid}</span>
            <span>{serverStatus.connected_sessions} session(s)</span>
          </div>
        )}
      </div>
    </aside>
  );
};
