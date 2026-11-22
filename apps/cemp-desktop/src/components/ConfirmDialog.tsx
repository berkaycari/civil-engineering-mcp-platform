import React from "react";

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
      className="fixed inset-0 z-50 flex items-end justify-center"
      style={{ backgroundColor: "rgba(0, 0, 0, 0.55)" }}
      role="dialog"
      aria-modal="true"
    >
      <div
        className="w-full max-w-[520px] border-t p-4 space-y-3"
        style={{
          backgroundColor: "var(--paper)",
          borderColor: "var(--rule)",
          borderRadius: "2px 2px 0 0",
        }}
      >
        <div className="space-y-1">
          <div className="micro-label" style={{ color: "var(--ink-muted)" }}>
            Authorization
          </div>
          <h3 className="text-sm font-semibold">{title}</h3>
          <p className="text-xs leading-relaxed" style={{ color: "var(--ink-muted)" }}>
            {description}
          </p>
        </div>

        {details.length > 0 && (
          <div
            className="border p-2.5 space-y-1 text-[11px] font-mono-num"
            style={{
              backgroundColor: "var(--paper-2)",
              borderColor: "var(--rule)",
              borderRadius: "2px",
              color: "var(--ink-muted)",
            }}
          >
            {details.map((line, idx) => (
              <div key={idx} className="truncate" title={line}>
                {line}
              </div>
            ))}
          </div>
        )}

        <div
          className="flex items-center justify-end gap-2 pt-2 border-t"
          style={{ borderColor: "var(--rule)" }}
        >
          <button
            type="button"
            onClick={onCancel}
            className="border px-3 py-1.5 text-xs font-medium"
            style={{
              borderColor: "var(--rule)",
              borderRadius: "2px",
              color: "var(--ink)",
            }}
          >
            Cancel
          </button>
          <button
            type="button"
            onClick={onConfirm}
            className="border px-3.5 py-1.5 text-xs font-semibold"
            style={{
              backgroundColor: danger ? "var(--danger)" : "var(--accent)",
              borderColor: danger ? "var(--danger)" : "var(--accent)",
              borderRadius: "2px",
              color: "var(--paper)",
            }}
          >
            {confirmLabel}
          </button>
        </div>
      </div>
    </div>
  );
};
