import React from "react";
import { Power } from "lucide-react";
import type { TranslationDict } from "../i18n/translations";
import type { ServerLifecycleState } from "../types/cemp";

interface ServerDialProps {
  state: ServerLifecycleState;
  busy: boolean;
  onPress: () => void;
  t: TranslationDict;
}

export const ServerDial: React.FC<ServerDialProps> = ({
  state,
  busy,
  onPress,
  t,
}) => {
  const isRunning = state === "RUNNING";
  const isTransitioning =
    busy || state === "STARTING" || state === "STOPPING";
  const isFailed = state === "FAILED";

  let accentColor = "var(--outline)";
  let stateLabel = t.home.stateStopped;
  let outerGlow = "none";

  if (isRunning) {
    accentColor = "var(--tertiary)";
    stateLabel = t.home.stateRunning;
    outerGlow = "0 0 28px rgba(78, 222, 163, 0.16)";
  } else if (isTransitioning) {
    accentColor = "var(--primary)";
    stateLabel =
      state === "STOPPING" ? t.home.stateStopping : t.home.stateStarting;
    outerGlow = "0 0 24px rgba(195, 192, 255, 0.14)";
  } else if (isFailed) {
    accentColor = "var(--error)";
    stateLabel = t.home.stateFailed;
    outerGlow = "0 0 24px rgba(255, 180, 171, 0.14)";
  }

  return (
    <div className="relative flex items-center justify-center">
      {/* Outer ring */}
      <div
        className="w-40 h-40 rounded-full flex items-center justify-center p-2.5 transition-all duration-300 relative"
        style={{
          backgroundColor: "var(--surface-low)",
          border: "1px solid rgba(70, 69, 85, 0.35)",
          boxShadow: outerGlow,
        }}
      >
        {isTransitioning && (
          <svg
            viewBox="0 0 160 160"
            className="absolute inset-0 w-full h-full pointer-events-none dial-sweep-ring"
            aria-hidden="true"
          >
            <circle
              cx="80"
              cy="80"
              r="77"
              fill="none"
              stroke="var(--primary)"
              strokeWidth="2"
              strokeLinecap="round"
              strokeDasharray="110 380"
            />
          </svg>
        )}

        <button
          type="button"
          onClick={onPress}
          disabled={isTransitioning}
          aria-label={isRunning ? t.home.stopBtn : t.home.startBtn}
          className="w-full h-full rounded-full flex flex-col items-center justify-center gap-1.5 transition-all duration-150 active:scale-95 disabled:opacity-70 cursor-pointer hover:brightness-110"
          style={{
            backgroundColor: "var(--surface-card)",
            color: accentColor,
            boxShadow: "inset 0 2px 6px rgba(0, 0, 0, 0.35)",
          }}
        >
          <Power className="w-9 h-9" strokeWidth={1.75} />
          <span
            className="micro-label font-semibold"
            style={{ color: accentColor }}
          >
            {stateLabel}
          </span>
        </button>
      </div>

      {/* Bottom indicator dot */}
      <span
        className={`absolute -bottom-1 w-2.5 h-2.5 rounded-full ${
          isRunning ? "pulse-dot" : ""
        }`}
        style={{
          backgroundColor: accentColor,
          boxShadow: "0 0 0 4px var(--surface)",
        }}
        aria-hidden="true"
      />
    </div>
  );
};
