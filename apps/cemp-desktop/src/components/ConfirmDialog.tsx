import React from "react";
import { ShieldAlert } from "lucide-react";

interface ConfirmDialogProps {
  open: boolean;
  title: string;
  description: string;
  details?: string[];
  confirmLabel: string;
  danger?: boolean;
  onConfirm: () => void;
  onCancel: () => void;
}

export const ConfirmDialog: React.FC<ConfirmDialogProps> = ({
  open,
  title,
  description,
  details = [],
  confirmLabel,
  danger = false,
  onConfirm,
  onCancel,
}) => {
  if (!open) return null;

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/55 p-4"
      role="dialog"
      aria-modal="true"
    >
      <div
        className="w-full max-w-lg rounded-md border p-5 shadow-xl space-y-4"
        style={{
          backgroundColor: "var(--cemp-surface)",
          borderColor: "var(--cemp-border-strong)",
        }}
      >
        <div className="flex items-start gap-3">
          <ShieldAlert
            className="h-5 w-5 shrink-0 mt-0.5"
            style={{
              color: danger ? "var(--cemp-danger)" : "var(--cemp-accent)",
            }}
          />
          <div className="space-y-1">
            <h3 className="text-base font-semibold">{title}</h3>
            <p
              className="text-xs leading-relaxed"
              style={{ color: "var(--cemp-text-secondary)" }}
            >
              {description}
            </p>
          </div>
        </div>

        {details.length > 0 && (
          <ul
            className="space-y-1 rounded border p-3 text-xs"
            style={{
              backgroundColor: "var(--cemp-surface-muted)",
              borderColor: "var(--cemp-border)",
              color: "var(--cemp-text-secondary)",
            }}
          >
            {details.map((line, i) => (
              <li key={i} className="font-mono-code break-all">
                • {line}
              </li>
            ))}
          </ul>
        )}

        <div className="flex justify-end gap-2 pt-1">
          <button
            type="button"
            onClick={onCancel}
            className="rounded border px-3 py-1.5 text-xs font-medium hover:opacity-80"
            style={{
              borderColor: "var(--cemp-border-strong)",
              color: "var(--cemp-text-secondary)",
            }}
          >
            Cancel
          </button>
          <button
            type="button"
            onClick={onConfirm}
            className="rounded px-3.5 py-1.5 text-xs font-semibold hover:opacity-90"
            style={{
              backgroundColor: danger
                ? "var(--cemp-danger)"
                : "var(--cemp-accent)",
              color: "#ffffff",
            }}
          >
            {confirmLabel}
          </button>
        </div>
      </div>
    </div>
  );
};
