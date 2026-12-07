import React from "react";
import autocadLogo from "../../../../docs/logo/apps/autocad.png";
import blenderLogo from "../../../../docs/logo/apps/blender.png";
import dxfLogo from "../../../../docs/logo/apps/dxf.png";
import excelLogo from "../../../../docs/logo/apps/excel.png";
import primaveraLogo from "../../../../docs/logo/apps/primavera.png";
import pythonLogo from "../../../../docs/logo/apps/python.png";
import rfemLogo from "../../../../docs/logo/apps/rfem.png";
import sap2000Logo from "../../../../docs/logo/apps/sap2000.png";
import type { TranslationDict } from "../i18n/translations";
import type { IntegrationInventoryItem } from "../types/cemp";

interface IntegrationStripProps {
  integrations: IntegrationInventoryItem[] | null | "unavailable";
  t: TranslationDict;
}

const APPLICATIONS = [
  { id: "autocad", label: "AutoCAD", logo: autocadLogo, host: true },
  { id: "sap2000", label: "SAP2000", logo: sap2000Logo, host: true },
  { id: "rfem", label: "RFEM 6", logo: rfemLogo, host: true },
  { id: "excel", label: "Excel", logo: excelLogo, host: true },
  { id: "primavera", label: "Primavera", logo: primaveraLogo, host: true },
  { id: "blender", label: "Blender", logo: blenderLogo, host: false },
  { id: "headless_dxf", label: "DXF", logo: dxfLogo, host: false },
  { id: "python_runtime", label: "Python", logo: pythonLogo, host: false },
] as const;

function integrationDetails(item: IntegrationInventoryItem, host: boolean, t: TranslationDict) {
  const installed = item.installed_on_machine;
  const connected = item.connected_and_operational;
  const installStatus = item.installation_status ?? (installed ? "INSTALLED" : "NOT_INSTALLED");
  const connectStatus = item.connectivity_status ?? (connected ? "CONNECTED" : "NOT_CONNECTED");
  const capability = item.capability_status ?? (connected ? "FULL" : installed ? "PARTIAL" : "UNAVAILABLE");
  const summary = host
    ? installed ? t.home.installationDetected : t.home.installationNotDetected
    : item.status_code;
  return `${item.name}: ${summary} [Install=${installStatus}, Connect=${connectStatus}, Capability=${capability}]. ${item.explanation}`;
}

export const IntegrationStrip: React.FC<IntegrationStripProps> = ({ integrations, t }) => {
  const byId = new Map(Array.isArray(integrations) ? integrations.map(item => [item.id, item]) : []);
  const apps = Array.isArray(integrations)
    ? APPLICATIONS.filter(app => byId.has(app.id))
    : APPLICATIONS;
  const scanMessage = integrations === null
    ? t.home.scanningIntegrations
    : integrations === "unavailable"
      ? t.home.integrationsUnavailable
      : !apps.length ? t.home.noIntegrationResults : null;

  return (
    <div role="group" aria-label={t.home.integrationsLabel}>
      {scanMessage && (
        <div
          role="status"
          className={integrations === null ? "sr-only" : "pb-2 text-center text-[11px] text-[var(--outline)]"}
        >
          {scanMessage}
        </div>
      )}
      {!!apps.length && (
        <ul className="integration-grid" aria-busy={integrations === null}>
          {apps.map(({ id, label, logo, host }) => {
            const item = byId.get(id);
            const details = item ? integrationDetails(item, host, t) : null;
            return (
              <li
                key={id}
                className="integration-card"
                title={details ?? scanMessage ?? undefined}
              >
                <img src={logo} alt="" className="h-3.5 w-3.5 shrink-0 object-contain" />
                <span>{label}</span>
                {details && <span className="sr-only"> {details}</span>}
              </li>
            );
          })}
        </ul>
      )}
    </div>
  );
};
