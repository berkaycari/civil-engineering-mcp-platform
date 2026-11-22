import React from "react";

export type BadgeTone =
  | "success"
  | "warning"
  | "danger"
  | "info"
  | "neutral";

interface StatusBadgeProps {
  label: string;
  tone: BadgeTone;
  dot?: boolean;
}

const TONE_STYLES: Record<BadgeTone, React.CSSProperties> = {
  success: {
    color: "var(--cemp-success)",
    backgroundColor: "var(--cemp-success-bg)",
    borderColor: "var(--cemp-success)",
  },
  warning: {
    color: "var(--cemp-warning)",
    backgroundColor: "var(--cemp-warning-bg)",
    borderColor: "var(--cemp-warning)",
  },
  danger: {
    color: "var(--cemp-danger)",
    backgroundColor: "var(--cemp-danger-bg)",
    borderColor: "var(--cemp-danger)",
  },
  info: {
    color: "var(--cemp-info)",
    backgroundColor: "var(--cemp-info-bg)",
    borderColor: "var(--cemp-info)",
  },
  neutral: {
    color: "var(--cemp-neutral)",
    backgroundColor: "var(--cemp-neutral-bg)",
    borderColor: "var(--cemp-border-strong)",
  },
};

export const StatusBadge: React.FC<StatusBadgeProps> = ({
  label,
  tone,
  dot = false,
}) => {
  const style = TONE_STYLES[tone];
  return (
    <span
      className="inline-flex items-center gap-1.5 rounded px-2 py-0.5 text-xs font-semibold tracking-wide border"
      style={{
        color: style.color,
        backgroundColor: style.backgroundColor,
        borderColor: `color-mix(in srgb, ${style.borderColor} 35%, transparent)`,
      }}
    >
      {dot && (
        <span
          className="h-1.5 w-1.5 rounded-full"
          style={{ backgroundColor: style.color }}
        />
      )}
      {label}
    </span>
  );
};

export function serverStateTone(state: string): BadgeTone {
  switch (state) {
    case "RUNNING":
      return "success";
    case "STARTING":
    case "STOPPING":
      return "warning";
    case "FAILED":
      return "danger";
    default:
      return "neutral";
  }
}

export function agentStatusTone(status: string): BadgeTone {
  switch (status) {
    case "CONNECTED":
      return "success";
    case "RESTART_REQUIRED":
    case "CONFIGURATION_INSTALLED":
      return "warning";
    case "CONNECTION_FAILED":
      return "danger";
    case "DETECTED":
    case "NOT_CONFIGURED":
      return "info";
    default:
      return "neutral";
  }
}

export function integrationStatusTone(code: string): BadgeTone {
  switch (code) {
    case "OPERATIONAL":
      return "success";
    case "AVAILABLE_NOT_CONNECTED":
      return "info";
    case "REQUIRES_CONFIGURATION":
    case "WORKER_MISSING":
      return "warning";
    case "NOT_INSTALLED":
    case "UNSUPPORTED_OS":
      return "neutral";
    default:
      return "neutral";
  }
}
