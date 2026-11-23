import React from "react";
import type { TranslationDict } from "../i18n/translations";
import type { IntegrationInventoryItem } from "../types/cemp";

interface IntegrationStripProps {
  integrations: IntegrationInventoryItem[];
  t: TranslationDict;
}

const SHORT_LABELS: Record<string, string> = {
  autocad: "AutoCAD",
  rfem: "RFEM 6",
  sap2000: "SAP2000",
  excel: "Excel",
  primavera: "Primavera",
  headless_dxf: "DXF",
  python_runtime: "Python",
  structural_dask: "DASK",
};

export const IntegrationStrip: React.FC<IntegrationStripProps> = ({
  integrations,
  t,
}) => {
  if (integrations.length === 0) {
    return (
      <div
        className="py-1.5 text-center font-mono-num text-[11px]"
        style={{ color: "var(--outline)" }}
      >
        {t.home.scanningIntegrations}
      </div>
    );
  }

  return (
    <div
      className="flex items-center justify-start sm:justify-center gap-2 overflow-x-auto py-1 no-scrollbar"
      aria-label="Integrations"
    >
      {integrations.map((item) => {
        const label = SHORT_LABELS[item.id] ?? item.name;
        const available =
          item.installed_on_machine || item.connected_and_operational;
        return (
          <div
            key={item.id}
            className="flex items-center gap-1.5 px-2.5 py-1 rounded-full shrink-0 font-mono-num text-[11px] font-medium transition-colors"
            style={{
              backgroundColor: "var(--surface-low)",
              color: available ? "var(--on-surface)" : "var(--outline)",
            }}
            title={`${item.name}: ${item.status_code}`}
          >
            <span
              className="w-1.5 h-1.5 rounded-full shrink-0"
              style={{
                backgroundColor: available ? "var(--tertiary)" : "var(--outline)",
              }}
            />
            <span>{label}</span>
          </div>
        );
      })}
    </div>
  );
};
