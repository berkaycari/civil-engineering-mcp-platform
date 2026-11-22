import React from "react";
import type { ServerLifecycleState } from "../types/cemp";

interface ServerDialProps {
  state: ServerLifecycleState;
  busy: boolean;
  onPress: () => void;
}

const TICK_ANGLES = Array.from({ length: 60 }, (_, i) => i * 6);

export const ServerDial: React.FC<ServerDialProps> = ({
  state,
  busy,
  onPress,
}) => {
  const isRunning = state === "RUNNING";
  const isTransitioning = state === "STARTING" || state === "STOPPING" || busy;
  const isFailed = state === "FAILED";

  const ariaLabel = isRunning ? "Stop server" : "Start server";
  const centerText = isTransitioning
    ? state === "STOPPING"
      ? "STOP…"
      : "WAIT…"
    : isRunning
    ? "STOP"
    : "START";

  const tickColor = isRunning
    ? "var(--accent)"
    : isFailed
    ? "var(--danger)"
    : "var(--ink-muted)";

  return (
    <button
      type="button"
      onClick={onPress}
      disabled={isTransitioning}
      aria-label={ariaLabel}
      className="relative flex h-[220px] w-[220px] items-center justify-center rounded-full focus:outline-none disabled:opacity-75"
      style={{
        backgroundColor: "transparent",
        cursor: isTransitioning ? "wait" : "pointer",
      }}
    >
      <svg
        viewBox="0 0 220 220"
        className="h-full w-full"
        aria-hidden="true"
      >
        {/* Outer instrument ring */}
        <circle
          cx="110"
          cy="110"
          r="104"
          fill="none"
          stroke="var(--rule)"
          strokeWidth="1"
        />

        {/* 60 radial compass / theodolite ticks */}
        <g>
          {TICK_ANGLES.map((deg, idx) => {
            const major = idx % 5 === 0;
            const rOuter = 98;
            const rInner = major ? 86 : 91;
            const rad = ((deg - 90) * Math.PI) / 180;
            const x1 = 110 + rInner * Math.cos(rad);
            const y1 = 110 + rInner * Math.sin(rad);
            const x2 = 110 + rOuter * Math.cos(rad);
            const y2 = 110 + rOuter * Math.sin(rad);
            return (
              <line
                key={deg}
                x1={x1}
                y1={y1}
                x2={x2}
                y2={y2}
                stroke={tickColor}
                strokeWidth={major ? "1.6" : "1"}
                strokeOpacity={isRunning || isFailed ? 1 : major ? 0.85 : 0.45}
              />
            );
          })}
        </g>

        {/* Rotating sweep arc during STARTING / STOPPING */}
        {isTransitioning && (
          <circle
            cx="110"
            cy="110"
            r="92"
            fill="none"
            stroke="var(--accent)"
            strokeWidth="2.5"
            strokeDasharray="68 510"
            className="dial-sweep-ring"
          />
        )}

        {/* Solid inner ring when RUNNING */}
        <circle
          cx="110"
          cy="110"
          r="72"
          fill="var(--paper-2)"
          stroke={
            isRunning
              ? "var(--accent)"
              : isFailed
              ? "var(--danger)"
              : "var(--rule)"
          }
          strokeWidth={isRunning ? "2" : "1"}
        />
      </svg>

      {/* Center label */}
      <span
        className="absolute inset-0 flex flex-col items-center justify-center select-none pointer-events-none"
      >
        <span
          className="font-mono-num text-sm font-semibold tracking-[0.22em]"
          style={{
            color: isRunning
              ? "var(--accent)"
              : isFailed
              ? "var(--danger)"
              : "var(--ink)",
          }}
        >
          {centerText}
        </span>
        <span
          className="micro-label mt-1"
          style={{ color: "var(--ink-muted)" }}
        >
          {isRunning ? "MCP ACTIVE" : "MCP SERVER"}
        </span>
      </span>
    </button>
  );
};
