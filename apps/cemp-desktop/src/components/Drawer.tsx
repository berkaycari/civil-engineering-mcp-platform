import React, { useEffect } from "react";
import { X } from "lucide-react";
import type { AppScreen } from "../types/cemp";

interface DrawerProps {
  open: boolean;
  activeScreen: AppScreen;
  appVersion: string;
  onSelect: (screen: AppScreen) => void;
  onClose: () => void;
}

const ITEMS: Array<{ id: AppScreen; label: string; code: string }> = [
  { id: "home", label: "Home", code: "01" },
  { id: "tools", label: "Tools", code: "02" },
  { id: "agents", label: "Agents", code: "03" },
  { id: "settings", label: "Settings", code: "04" },
];

export const Drawer: React.FC<DrawerProps> = ({
  open,
  activeScreen,
  appVersion,
  onSelect,
  onClose,
}) => {
  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [open, onClose]);

  if (!open) return null;

  return (
    <div className="fixed inset-0 z-40 flex">
      {/* Slide-over panel */}
      <aside
        className="relative z-10 flex h-full w-[260px] flex-col border-r"
        style={{
          backgroundColor: "var(--paper)",
          borderColor: "var(--rule)",
        }}
        role="dialog"
        aria-label="Navigation menu"
      >
        <div
          className="flex items-center justify-between px-4 py-3 border-b"
          style={{ borderColor: "var(--rule)" }}
        >
          <span className="micro-label font-semibold">Navigation</span>
          <button
            type="button"
            onClick={onClose}
            aria-label="Close menu"
            className="flex h-7 w-7 items-center justify-center border"
            style={{
              borderColor: "var(--rule)",
              borderRadius: "2px",
              color: "var(--ink)",
            }}
          >
            <X className="h-3.5 w-3.5" />
          </button>
        </div>

        <nav className="flex-1 py-2">
          {ITEMS.map((item) => {
            const active = activeScreen === item.id;
            return (
              <button
                key={item.id}
                type="button"
                onClick={() => {
                  onSelect(item.id);
                  onClose();
                }}
                className="flex w-full items-center justify-between px-4 py-3 text-left border-b"
                style={{
                  borderColor: "var(--rule)",
                  backgroundColor: active ? "var(--paper-2)" : "transparent",
                  color: active ? "var(--accent)" : "var(--ink)",
                }}
              >
                <span className="text-sm font-medium">{item.label}</span>
                <span
                  className="font-mono-num text-[11px]"
                  style={{ color: "var(--ink-muted)" }}
                >
                  {item.code}
                </span>
              </button>
            );
          })}
        </nav>

        <div
          className="px-4 py-3 border-t flex items-center justify-between"
          style={{
            borderColor: "var(--rule)",
            backgroundColor: "var(--paper-2)",
          }}
        >
          <span className="micro-label" style={{ color: "var(--ink-muted)" }}>
            CEMP Desktop
          </span>
          <span
            className="font-mono-num text-xs"
            style={{ color: "var(--ink-muted)" }}
          >
            v{appVersion}
          </span>
        </div>
      </aside>

      {/* Scrim */}
      <div
        className="flex-1"
        style={{ backgroundColor: "rgba(0, 0, 0, 0.4)" }}
        onClick={onClose}
        aria-hidden="true"
      />
    </div>
  );
};
