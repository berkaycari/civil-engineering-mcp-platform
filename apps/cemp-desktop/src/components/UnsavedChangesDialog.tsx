import React from "react";
import { AlertCircle } from "lucide-react";
import type { TranslationDict } from "../i18n/translations";

interface UnsavedChangesDialogProps {
  open: boolean;
  busy: boolean;
  onSaveAndLeave: () => void;
  onDiscard: () => void;
  onStay: () => void;
  t: TranslationDict;
}

export const UnsavedChangesDialog: React.FC<UnsavedChangesDialogProps> = ({
  open,
  busy,
  onSaveAndLeave,
  onDiscard,
  onStay,
  t,
}) => {
  if (!open) return null;

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center p-4 screen-enter"
      style={{ backgroundColor: "rgba(11, 14, 22, 0.76)" }}
      role="dialog"
      aria-modal="true"
      aria-label={t.unsaved.title}
    >
      <div
        className="w-full max-w-[360px] rounded-xl p-4 space-y-3 shadow-2xl"
        style={{
          backgroundColor: "var(--surface-card)",
          border: "1px solid rgba(70, 69, 85, 0.55)",
        }}
      >
        <div className="flex items-start gap-2.5">
          <AlertCircle
            className="w-5 h-5 shrink-0 mt-0.5"
            style={{ color: "var(--primary)" }}
          />
          <div className="space-y-1">
            <h2
              className="text-sm font-semibold"
              style={{ color: "var(--on-surface)" }}
            >
              {t.unsaved.title}
            </h2>
            <p
              className="text-xs leading-snug"
              style={{ color: "var(--on-surface-variant)" }}
            >
              {t.unsaved.body}
            </p>
          </div>
        </div>

        <div className="flex flex-col gap-2 pt-1">
          <button
            type="button"
            disabled={busy}
            onClick={onSaveAndLeave}
            className="px-3.5 py-2 rounded-lg text-xs font-semibold transition-all active:scale-95 disabled:opacity-60 cursor-pointer"
            style={{
              backgroundColor: "var(--primary)",
              color: "var(--on-primary)",
            }}
          >
            {t.unsaved.saveLeaveBtn}
          </button>
          <div className="grid grid-cols-2 gap-2">
            <button
              type="button"
              disabled={busy}
              onClick={onDiscard}
              className="px-3 py-2 rounded-lg text-xs font-medium transition-colors active:scale-95 disabled:opacity-60 cursor-pointer"
              style={{
                backgroundColor: "var(--surface-high)",
                color: "var(--error)",
              }}
            >
              {t.unsaved.discardBtn}
            </button>
            <button
              type="button"
              disabled={busy}
              onClick={onStay}
              className="px-3 py-2 rounded-lg text-xs font-medium transition-colors active:scale-95 disabled:opacity-60 cursor-pointer"
              style={{
                backgroundColor: "var(--surface-high)",
                color: "var(--on-surface)",
              }}
            >
              {t.unsaved.stayBtn}
            </button>
          </div>
        </div>
      </div>
    </div>
  );
};
