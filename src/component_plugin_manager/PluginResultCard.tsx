import React, { useState, useMemo } from "react";
import { Button, Callout, Card, Collapse, Elevation, Intent, Tag, Icon } from "@blueprintjs/core";
import { useI18n, type MessageKey, type TFunction } from "../lib/i18n";
import type { StandardJobResult, VerifiedArtifact } from "../types/plugin";
import { formatRawYaml } from "./yamlFormat";

const MONO_FONT_FAMILY =
  'ui-monospace, SFMono-Regular, Menlo, Consolas, "Liberation Mono", monospace';

export interface PluginResultCardProps {
  result: StandardJobResult;
  onClear?: () => void;
  className?: string;
}

const ACRONYMS: Record<string, string> = {
  vari: "VARI",
  gli: "GLI",
  exg: "ExG",
  ndvi: "NDVI",
  rgb: "RGB",
  std: "Std Dev",
  aoi: "AOI",
  gps: "GPS",
  id: "ID",
  px: "px",
  pct: "%",
};

/** Single-letter colour channel tokens, translated. */
const CHANNEL_KEYS: Readonly<Record<string, MessageKey>> = {
  r: "plugins.metric.red",
  g: "plugins.metric.green",
  b: "plugins.metric.blue",
};

/** Metric keys with a hand-written label. */
const METRIC_LABEL_KEYS: Readonly<Record<string, MessageKey>> = {
  total_pixels: "plugins.metric.total_pixels",
  vegetation_pixels: "plugins.metric.vegetation_pixels",
  vegetation_coverage_pct: "plugins.metric.vegetation_coverage_pct",
  yellowing_pct: "plugins.metric.yellowing_pct",
  vigorous_pct: "plugins.metric.vigorous_pct",
  moderate_stress_pct: "plugins.metric.moderate_stress_pct",
  mean_vari: "plugins.metric.mean_vari",
  mean_gli: "plugins.metric.mean_gli",
  mean_exg: "plugins.metric.mean_exg",
  mean_hue_deg: "plugins.metric.mean_hue_deg",
  mean_saturation: "plugins.metric.mean_saturation",
  mean_r: "plugins.metric.mean_r",
  mean_g: "plugins.metric.mean_g",
  mean_b: "plugins.metric.mean_b",
  std_r: "plugins.metric.std_r",
  std_g: "plugins.metric.std_g",
  std_b: "plugins.metric.std_b",
};

/** Converts snake_case / camelCase metric keys into friendly labels. */
function formatMetricLabel(key: string, t: TFunction): string {
  // Check exact custom mappings first
  const customKey = METRIC_LABEL_KEYS[key];

  if (customKey) {
    return t(customKey);
  }

  // Tokenize snake_case
  const parts = key.split("_");
  return parts
    .map((part) => {
      const lower = part.toLowerCase();
      if (ACRONYMS[lower]) {
        return ACRONYMS[lower];
      }
      const channel = CHANNEL_KEYS[lower];
      if (channel) {
        return t(channel);
      }
      return part.charAt(0).toUpperCase() + part.slice(1);
    })
    .join(" ");
}

/** Formats metric values into display string and unit. */
function formatMetricValue(
  key: string,
  value: unknown,
  t: TFunction,
  intlTag: string,
): { display: string; unit?: string } {
  if (value === null || value === undefined) {
    return { display: "—" };
  }

  if (typeof value === "boolean") {
    return { display: value ? t("common.yes") : t("common.no") };
  }

  if (typeof value === "number") {
    const isPct = key.endsWith("_pct") || key.endsWith("_percentage") || key.endsWith("_ratio");
    const isPixel = key.includes("pixel");
    const isDegree = key.endsWith("_deg") || key.endsWith("_degrees");

    if (isPct) {
      if (value === 0) return { display: "0", unit: "%" };
      if (Math.abs(value) < 0.0001 && value !== 0) {
        return { display: value.toExponential(2), unit: "%" };
      }
      if (Math.abs(value) < 0.01) {
        return {
          display: value.toLocaleString(intlTag, {
            maximumFractionDigits: 6,
          }),
          unit: "%",
        };
      }
      return {
        display: value.toLocaleString(intlTag, {
          minimumFractionDigits: 2,
          maximumFractionDigits: 2,
        }),
        unit: "%",
      };
    }

    if (isPixel) {
      return {
        display: Math.round(value).toLocaleString(intlTag),
        unit: "px",
      };
    }

    if (isDegree) {
      return {
        display: value.toFixed(1),
        unit: "°",
      };
    }

    if (Number.isInteger(value)) {
      return { display: value.toLocaleString(intlTag) };
    }

    // Decimal float
    if (Math.abs(value) < 0.0001 && value !== 0) {
      return { display: value.toExponential(3) };
    }
    return {
      display: value.toLocaleString(intlTag, {
        minimumFractionDigits: 2,
        maximumFractionDigits: 4,
      }),
    };
  }

  if (typeof value === "string") {
    return { display: value };
  }

  return { display: JSON.stringify(value) };
}

/** Formats execution time in milliseconds or seconds. */
function formatExecutionTime(ms: number): string {
  if (ms < 1000) {
    return `${ms} ms`;
  }
  return `${(ms / 1000).toFixed(2)} s`;
}

/** Extracts filename from path. */
function getFilename(filePath: string): string {
  return filePath.split(/[/\\]/).pop() || filePath;
}

export const PluginResultCard: React.FC<PluginResultCardProps> = ({
  result,
  onClear,
  className = "",
}) => {
  const { t, intlTag } = useI18n();
  const [isRawYamlOpen, setIsRawYamlOpen] = useState(false);
  const [copiedYaml, setCopiedYaml] = useState(false);
  const [copiedArtifact, setCopiedArtifact] = useState<string | null>(null);

  const statusIntent = useMemo(() => {
    switch (result.status) {
      case "failure":
        return Intent.DANGER;
      case "warning":
        return Intent.WARNING;
      case "success":
      default:
        return Intent.SUCCESS;
    }
  }, [result.status]);

  const statusIcon = useMemo(() => {
    switch (result.status) {
      case "failure":
        return "error";
      case "warning":
        return "warning-sign";
      case "success":
      default:
        return "tick-circle";
    }
  }, [result.status]);

  const metricsEntries = useMemo(() => {
    return Object.entries(result.metrics ?? {});
  }, [result.metrics]);

  const artifactsEntries = useMemo(() => {
    return Object.entries(result.artifacts ?? {});
  }, [result.artifacts]);

  const handleCopyYaml = async () => {
    try {
      await navigator.clipboard.writeText(formatRawYaml(result));
      setCopiedYaml(true);
      setTimeout(() => setCopiedYaml(false), 2000);
    } catch {
      // ignore
    }
  };

  const handleCopyArtifactPath = async (key: string, path: string) => {
    try {
      await navigator.clipboard.writeText(path);
      setCopiedArtifact(key);
      setTimeout(() => setCopiedArtifact(null), 2000);
    } catch {
      // ignore
    }
  };

  return (
    <Card
      elevation={Elevation.ZERO}
      className={`plugin-result-card ${className}`}
      style={{
        marginBottom: 16,
        padding: "14px 16px",
        borderRadius: 12,
        border: "1px solid var(--color-hairline-silver, #d6d6d6)",
        background: "var(--color-gallery-white, #ffffff)",
      }}
    >
      {/* 1. Header */}
      <div
        className="result-header"
        style={{
          display: "flex",
          alignItems: "center",
          justifyContent: "space-between",
          gap: 8,
          flexWrap: "wrap",
          marginBottom: 12,
        }}
      >
        <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
          <Tag
            intent={statusIntent}
            icon={statusIcon}
            round
            minimal
            style={{ fontWeight: 600, fontSize: 11, textTransform: "uppercase" }}
          >
            {t(`plugins.result.status.${result.status}`)}
          </Tag>
          <span
            style={{
              fontFamily: MONO_FONT_FAMILY,
              fontSize: 11,
              color: "var(--color-slate, #707070)",
            }}
          >
            {formatExecutionTime(result.execution_time_ms)}
          </span>
        </div>

        {onClear && (
          <Button
            icon="cross"
            minimal
            small
            title={t("plugins.result.clear")}
            onClick={onClear}
            style={{ color: "var(--color-slate, #707070)" }}
          />
        )}
      </div>

      {/* 2. Error Callout if any */}
      {result.error && (
        <Callout
          intent={Intent.DANGER}
          icon="error"
          title={t("plugins.result.issue")}
          style={{ marginBottom: 12, fontSize: 12 }}
        >
          {result.error}
        </Callout>
      )}

      {/* 3. Metrics Section */}
      {metricsEntries.length > 0 && (
        <div style={{ marginBottom: 14 }}>
          <div
            style={{
              display: "flex",
              alignItems: "center",
              gap: 6,
              marginBottom: 8,
              fontSize: 10,
              fontFamily: MONO_FONT_FAMILY,
              color: "var(--color-slate, #707070)",
              letterSpacing: "0.08em",
              textTransform: "uppercase",
              fontWeight: 600,
            }}
          >
            <Icon icon="chart" size={12} />
            <span>{t("plugins.result.metrics")}</span>
          </div>

          <div
            className="result-metrics-grid"
            style={{
              display: "grid",
              gridTemplateColumns: "repeat(2, minmax(0, 1fr))",
              gap: 8,
            }}
          >
            {metricsEntries.map(([k, v]) => {
              const label = formatMetricLabel(k, t);
              const { display, unit } = formatMetricValue(k, v, t, intlTag);
              return (
                <div
                  key={k}
                  className="result-metric-tile"
                  style={{
                    padding: "8px 10px",
                    borderRadius: 8,
                    background: "var(--color-studio-mist, #f5f5f7)",
                    border: "1px solid var(--color-hairline-silver, #e5e5ea)",
                    display: "flex",
                    flexDirection: "column",
                    justifyContent: "center",
                    minWidth: 0,
                  }}
                  title={`${label}: ${display}${unit ? ` ${unit}` : ""}`}
                >
                  <span
                    style={{
                      fontSize: 10,
                      color: "var(--color-slate, #707070)",
                      fontWeight: 500,
                      marginBottom: 2,
                      whiteSpace: "nowrap",
                      overflow: "hidden",
                      textOverflow: "ellipsis",
                    }}
                  >
                    {label}
                  </span>
                  <div
                    style={{
                      fontFamily: MONO_FONT_FAMILY,
                      fontSize: 12,
                      fontWeight: 600,
                      color: "var(--color-ink, #1d1d1f)",
                      whiteSpace: "nowrap",
                      overflow: "hidden",
                      textOverflow: "ellipsis",
                      display: "flex",
                      alignItems: "baseline",
                      gap: 3,
                    }}
                  >
                    <span style={{ minWidth: 0, overflow: "hidden", textOverflow: "ellipsis" }}>
                      {display}
                    </span>
                    {unit && (
                      <span
                        style={{
                          fontSize: 10,
                          color: "var(--color-slate, #707070)",
                          fontWeight: 400,
                        }}
                      >
                        {unit}
                      </span>
                    )}
                  </div>
                </div>
              );
            })}
          </div>
        </div>
      )}

      {/* 4. Artifacts Section */}
      {artifactsEntries.length > 0 && (
        <div style={{ marginBottom: 12 }}>
          <div
            style={{
              display: "flex",
              alignItems: "center",
              gap: 6,
              marginBottom: 8,
              fontSize: 10,
              fontFamily: MONO_FONT_FAMILY,
              color: "var(--color-slate, #707070)",
              letterSpacing: "0.08em",
              textTransform: "uppercase",
              fontWeight: 600,
            }}
          >
            <Icon icon="layers" size={12} />
            <span>{t("plugins.result.artifacts")}</span>
          </div>

          <div style={{ display: "flex", flexDirection: "column", gap: 6 }}>
            {artifactsEntries.map(([key, artifact]: [string, VerifiedArtifact]) => {
              const filename = getFilename(artifact.file_path);
              const label = formatMetricLabel(key, t);
              const formatUpper = (
                artifact.format.split("/").pop() || artifact.format
              ).toUpperCase();
              const isCopied = copiedArtifact === key;

              return (
                <div
                  key={key}
                  style={{
                    display: "flex",
                    alignItems: "center",
                    justifyContent: "space-between",
                    gap: 8,
                    padding: "6px 10px",
                    borderRadius: 8,
                    background: "var(--color-studio-mist, #f5f5f7)",
                    border: "1px solid var(--color-hairline-silver, #e5e5ea)",
                    fontSize: 11,
                  }}
                >
                  <div
                    style={{
                      display: "flex",
                      alignItems: "center",
                      gap: 6,
                      minWidth: 0,
                      flex: 1,
                    }}
                  >
                    <Icon
                      icon={formatUpper.includes("GEOJSON") ? "polygon-filter" : "media"}
                      size={13}
                      style={{ color: "var(--color-apple-blue, #0066cc)", flexShrink: 0 }}
                    />
                    <div style={{ minWidth: 0 }}>
                      <div
                        style={{
                          fontWeight: 600,
                          color: "var(--color-ink, #1d1d1f)",
                          whiteSpace: "nowrap",
                          overflow: "hidden",
                          textOverflow: "ellipsis",
                        }}
                      >
                        {label}
                      </div>
                      <div
                        style={{
                          fontSize: 10,
                          color: "var(--color-slate, #707070)",
                          fontFamily: MONO_FONT_FAMILY,
                          whiteSpace: "nowrap",
                          overflow: "hidden",
                          textOverflow: "ellipsis",
                        }}
                        title={artifact.file_path}
                      >
                        {filename}
                      </div>
                    </div>
                  </div>

                  <div style={{ display: "flex", alignItems: "center", gap: 4, flexShrink: 0 }}>
                    <Tag minimal round style={{ fontSize: 9, padding: "1px 6px" }}>
                      {formatUpper}
                    </Tag>
                    <Button
                      icon={isCopied ? "tick" : "clipboard"}
                      minimal
                      small
                      intent={isCopied ? Intent.SUCCESS : Intent.NONE}
                      title={
                        isCopied ? t("plugins.result.pathCopied") : t("plugins.result.copyPath")
                      }
                      onClick={() => void handleCopyArtifactPath(key, artifact.file_path)}
                    />
                  </div>
                </div>
              );
            })}
          </div>
        </div>
      )}

      {/* 5. Collapsible Raw YAML for Power Users / Developers */}
      <div
        style={{
          marginTop: 10,
          borderTop: "1px solid var(--color-hairline-silver, #e5e5ea)",
          paddingTop: 8,
        }}
      >
        <div
          style={{
            display: "flex",
            alignItems: "center",
            justifyContent: "space-between",
          }}
        >
          <Button
            minimal
            small
            icon={isRawYamlOpen ? "chevron-down" : "chevron-right"}
            text={isRawYamlOpen ? t("plugins.result.hideRaw") : t("plugins.result.showRaw")}
            style={{ fontSize: 11, color: "var(--color-slate, #707070)", padding: 0 }}
            onClick={() => setIsRawYamlOpen(!isRawYamlOpen)}
          />

          {isRawYamlOpen && (
            <Button
              minimal
              small
              icon={copiedYaml ? "tick" : "clipboard"}
              text={copiedYaml ? t("plugins.result.copied") : t("plugins.result.copyYaml")}
              intent={copiedYaml ? Intent.SUCCESS : Intent.NONE}
              style={{ fontSize: 11 }}
              onClick={() => void handleCopyYaml()}
            />
          )}
        </div>

        <Collapse isOpen={isRawYamlOpen}>
          <pre
            style={{
              margin: "8px 0 0",
              padding: "8px 10px",
              fontSize: "0.74em",
              fontFamily: MONO_FONT_FAMILY,
              background: "var(--color-studio-mist, #f5f5f7)",
              borderRadius: 6,
              maxHeight: 180,
              overflow: "auto",
              whiteSpace: "pre-wrap",
              wordBreak: "break-all",
              border: "1px solid var(--color-hairline-silver, #e5e5ea)",
            }}
          >
            {formatRawYaml(result)}
          </pre>
        </Collapse>
      </div>
    </Card>
  );
};
