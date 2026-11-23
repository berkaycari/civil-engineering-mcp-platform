import React from "react";
import { Cpu, Home, SlidersHorizontal, Wrench } from "lucide-react";
import type { TranslationDict } from "../i18n/translations";
import type { AppScreen } from "../types/cemp";

interface BottomNavProps {
  activeScreen: AppScreen;
  onSelect: (screen: AppScreen) => void;
  t: TranslationDict;
}

export const BottomNav: React.FC<BottomNavProps> = ({
  activeScreen,
  onSelect,
  t,
}) => {
  const items: Array<{
    id: AppScreen;
    label: string;
    Icon: React.FC<{ className?: string }>;
  }> = [
    { id: "home", label: t.nav.home, Icon: Home },
    { id: "tools", label: t.nav.tools, Icon: Wrench },
    { id: "agents", label: t.nav.agents, Icon: Cpu },
    { id: "settings", label: t.nav.settings, Icon: SlidersHorizontal },
  ];

  return (
    <nav
      className="fixed bottom-0 left-0 right-0 z-40 h-16 px-4 backdrop-blur-xl"
      style={{
        backgroundColor: "rgba(16, 19, 27, 0.92)",
        boxShadow: "0 -1px 8px rgba(0, 0, 0, 0.35)",
        borderTop: "1px solid rgba(70, 69, 85, 0.25)",
      }}
      aria-label="Main navigation"
    >
      <div className="flex justify-between items-center h-full">
        {items.map(({ id, label, Icon }) => {
          const active = activeScreen === id;
          return (
            <button
              key={id}
              type="button"
              onClick={() => onSelect(id)}
              aria-current={active ? "page" : undefined}
              className="flex flex-col items-center justify-center gap-1 min-w-[56px] min-h-[44px] transition-all duration-150 active:scale-95 cursor-pointer"
              style={{
                color: active ? "var(--primary)" : "var(--on-surface-variant)",
                fontWeight: active ? 600 : 400,
              }}
            >
              <Icon className="w-[19px] h-[19px]" />
              <span className="font-mono-num text-[11px] leading-none">
                {label}
              </span>
            </button>
          );
        })}
      </div>
    </nav>
  );
};
