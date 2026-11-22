import React from "react";
import type { IntegrationInventoryItem } from "../types/cemp";

interface IntegrationStripProps {
  integrations: IntegrationInventoryItem[];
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
}) => {
  if (integrations.length === 0) {
    return (
      <div
        className="px-4 py-2 border-b text-center micro-label"
        style={{ borderColor: "var(--rule)", color: "var(--ink-muted)" }}
      >
        Scanning integrations…
      </div>
    );
  }

  return (
    <div
      className="px-3 py-2 border-b flex flex-wrap items-center justify-center gap-y-1 max-h-14 overflow-hidden"
      style={{
        borderColor: "var(--rule)",
        backgroundColor: "var(--paper-2)",
      }}
      aria-label="Integrations"
    >
      {integrations.map((item, idx) => {
        const label = SHORT_LABELS[item.id] ?? item.name;
        const available =
          item.installed_on_machine || item.connected_and_operational;
        return (
          <React.Fragment key={item.id}>
            {idx > 0 && (
              <span
                className="mx-2 inline-block h-3 w-px align-middle"
                style={{ backgroundColor: "var(--rule)" }}
                aria-hidden="true"
              />
            )}
            <span
              className="text-[11px] font-medium tracking-wide"
              style={{
                color: available ? "var(--ink)" : "var(--ink-muted)",
              }}
              title={`${item.name}: ${item.status_code}`}
            >
              {label}
            </span>
          </React.Fragment>
        );
      })}
    </div>
  );
};
