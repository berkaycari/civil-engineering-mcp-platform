import React, { useState } from "react";
import { Check, Copy } from "lucide-react";
import type { ToolParameterInfo } from "../types/cemp";

interface SchemaViewerProps {
  requiredParameters: ToolParameterInfo[];
  optionalParameters: ToolParameterInfo[];
  inputSchema: Record<string, unknown>;
}

export const SchemaViewer: React.FC<SchemaViewerProps> = ({
  requiredParameters,
  optionalParameters,
  inputSchema,
}) => {
  const [copied, setCopied] = useState(false);
  const formatted = JSON.stringify(inputSchema, null, 2);

  const handleCopy = async () => {
    try {
      await navigator.clipboard.writeText(formatted);
      setCopied(true);
      setTimeout(() => setCopied(false), 1500);
    } catch {
      // Clipboard may be unavailable in headless tests
    }
  };

  return (
    <div className="space-y-4">
      {/* Parameter Table */}
      <div>
        <h4
          className="mb-2 text-xs font-semibold uppercase tracking-wider"
          style={{ color: "var(--cemp-text-muted)" }}
        >
          Input Parameters ({requiredParameters.length} required,{" "}
          {optionalParameters.length} optional)
        </h4>
        {requiredParameters.length === 0 && optionalParameters.length === 0 ? (
          <div
            className="rounded border px-3 py-2 text-xs"
            style={{
              borderColor: "var(--cemp-border)",
              color: "var(--cemp-text-muted)",
            }}
          >
            This tool accepts an empty parameter object <code>{"{}"}</code>.
          </div>
        ) : (
          <div
            className="overflow-hidden rounded border"
            style={{ borderColor: "var(--cemp-border)" }}
          >
            <table className="w-full text-left text-xs">
              <thead
                style={{
                  backgroundColor: "var(--cemp-surface-muted)",
                  color: "var(--cemp-text-muted)",
                }}
              >
                <tr>
                  <th className="px-3 py-1.5 font-semibold">Parameter</th>
                  <th className="px-3 py-1.5 font-semibold">Type</th>
                  <th className="px-3 py-1.5 font-semibold">Required</th>
                  <th className="px-3 py-1.5 font-semibold">Description</th>
                </tr>
              </thead>
              <tbody>
                {[...requiredParameters, ...optionalParameters].map((param) => (
                  <tr
                    key={param.name}
                    className="border-t"
                    style={{ borderColor: "var(--cemp-border)" }}
                  >
                    <td className="font-mono-code px-3 py-1.5 font-medium">
                      {param.name}
                    </td>
                    <td
                      className="font-mono-code px-3 py-1.5"
                      style={{ color: "var(--cemp-accent)" }}
                    >
                      {param.param_type}
                    </td>
                    <td className="px-3 py-1.5">
                      {param.required ? (
                        <span
                          className="font-semibold"
                          style={{ color: "var(--cemp-danger)" }}
                        >
                          required
                        </span>
                      ) : (
                        <span style={{ color: "var(--cemp-text-muted)" }}>
                          optional
                        </span>
                      )}
                    </td>
                    <td
                      className="px-3 py-1.5"
                      style={{ color: "var(--cemp-text-secondary)" }}
                    >
                      {param.description ?? "—"}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </div>

      {/* Raw JSON Schema */}
      <div>
        <div className="mb-1.5 flex items-center justify-between">
          <h4
            className="text-xs font-semibold uppercase tracking-wider"
            style={{ color: "var(--cemp-text-muted)" }}
          >
            JSON Input Schema
          </h4>
          <button
            type="button"
            onClick={handleCopy}
            className="inline-flex items-center gap-1 rounded border px-2 py-1 text-xs font-medium hover:opacity-80"
            style={{
              borderColor: "var(--cemp-border)",
              color: "var(--cemp-text-secondary)",
            }}
          >
            {copied ? (
              <>
                <Check className="h-3 w-3" />
                Copied Schema
              </>
            ) : (
              <>
                <Copy className="h-3 w-3" />
                Copy Schema
              </>
            )}
          </button>
        </div>
        <pre
          className="font-mono-code max-h-72 overflow-auto rounded border p-3 text-[11.5px] leading-relaxed"
          style={{
            backgroundColor: "var(--cemp-surface-muted)",
            borderColor: "var(--cemp-border)",
            color: "var(--cemp-text)",
          }}
        >
          {formatted}
        </pre>
      </div>
    </div>
  );
};
