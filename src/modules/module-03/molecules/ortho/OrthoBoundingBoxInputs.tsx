import React from "react";
import { Icon } from "@blueprintjs/core";
import { useI18n } from "../../../../lib/i18n";

interface OrthoBoundingBoxInputsProps {
  westStr: string;
  setWestStr: (val: string) => void;
  southStr: string;
  setSouthStr: (val: string) => void;
  eastStr: string;
  setEastStr: (val: string) => void;
  northStr: string;
  setNorthStr: (val: string) => void;
  westError?: string | null;
  southError?: string | null;
  eastError?: string | null;
  northError?: string | null;
  disabled?: boolean;
  onUseCurrentView?: () => void;
  useCurrentViewLabel?: string;
  title?: string;
  hideHeader?: boolean;
  headerRightActions?: React.ReactNode;
  containerStyle?: React.CSSProperties;
  children?: React.ReactNode;
}

export const OrthoBoundingBoxInputs: React.FC<OrthoBoundingBoxInputsProps> = ({
  westStr,
  setWestStr,
  southStr,
  setSouthStr,
  eastStr,
  setEastStr,
  northStr,
  setNorthStr,
  westError,
  southError,
  eastError,
  northError,
  disabled = false,
  onUseCurrentView,
  useCurrentViewLabel: useCurrentViewLabelProp,
  title: titleProp,
  hideHeader = false,
  headerRightActions,
  containerStyle,
  children,
}) => {
  const { t } = useI18n();
  const useCurrentViewLabel = useCurrentViewLabelProp ?? t("m03.bbox.useCurrentView");
  const title = titleProp ?? t("m03.bbox.title");
  return (
    <div style={{ marginTop: hideHeader ? undefined : "16px", ...containerStyle }}>
      {!hideHeader && (
        <div
          style={{
            display: "flex",
            justifyContent: "space-between",
            alignItems: "center",
            marginBottom: "8px",
          }}
        >
          <div style={{ fontSize: "12px", fontWeight: 600, color: "var(--text-muted)" }}>
            {title}
          </div>
          <div style={{ display: "flex", alignItems: "center", gap: "6px" }}>
            {headerRightActions}
            {onUseCurrentView && (
              <button
                type="button"
                disabled={disabled}
                onClick={onUseCurrentView}
                style={{
                  padding: "4px 10px",
                  fontSize: "11px",
                  fontWeight: 600,
                  borderRadius: "999px",
                  border: "none",
                  background: "var(--surface-chip)",
                  color: "var(--text)",
                  cursor: disabled ? "not-allowed" : "pointer",
                  display: "flex",
                  alignItems: "center",
                  gap: "4px",
                }}
              >
                <Icon icon="locate" size={12} color="var(--text)" />
                <span>{useCurrentViewLabel}</span>
              </button>
            )}
          </div>
        </div>
      )}

      <div
        style={{
          display: "grid",
          gridTemplateColumns: "1fr 1fr",
          gap: "10px",
        }}
      >
        <div>
          <div
            style={{
              fontSize: "11px",
              fontWeight: 600,
              color: southError ? "var(--danger-text)" : "var(--text-muted)",
              marginBottom: "4px",
            }}
          >
            {t("m03.bbox.south")}
          </div>
          <input
            id="bbox-south"
            type="text"
            inputMode="decimal"
            placeholder="-1.225000"
            value={southStr}
            disabled={disabled}
            onChange={(e) => setSouthStr(e.target.value)}
            style={{
              width: "100%",
              padding: "8px 12px",
              fontSize: "12px",
              background: "var(--surface-muted)",
              border: southError ? "1px solid var(--danger-border)" : "none",
              borderRadius: "10px",
              outline: "none",
              color: "var(--text)",
              boxSizing: "border-box",
            }}
          />
          {southError && (
            <div style={{ fontSize: "10px", color: "var(--danger-text)", marginTop: "3px" }}>
              {southError}
            </div>
          )}
        </div>

        <div>
          <div
            style={{
              fontSize: "11px",
              fontWeight: 600,
              color: northError ? "var(--danger-text)" : "var(--text-muted)",
              marginBottom: "4px",
            }}
          >
            {t("m03.bbox.north")}
          </div>
          <input
            id="bbox-north"
            type="text"
            inputMode="decimal"
            placeholder="-1.218000"
            value={northStr}
            disabled={disabled}
            onChange={(e) => setNorthStr(e.target.value)}
            style={{
              width: "100%",
              padding: "8px 12px",
              fontSize: "12px",
              background: "var(--surface-muted)",
              border: northError ? "1px solid var(--danger-border)" : "none",
              borderRadius: "10px",
              outline: "none",
              color: "var(--text)",
              boxSizing: "border-box",
            }}
          />
          {northError && (
            <div style={{ fontSize: "10px", color: "var(--danger-text)", marginTop: "3px" }}>
              {northError}
            </div>
          )}
        </div>

        <div>
          <div
            style={{
              fontSize: "11px",
              fontWeight: 600,
              color: westError ? "var(--danger-text)" : "var(--text-muted)",
              marginBottom: "4px",
            }}
          >
            {t("m03.bbox.west")}
          </div>
          <input
            id="bbox-west"
            type="text"
            inputMode="decimal"
            placeholder="116.856000"
            value={westStr}
            disabled={disabled}
            onChange={(e) => setWestStr(e.target.value)}
            style={{
              width: "100%",
              padding: "8px 12px",
              fontSize: "12px",
              background: "var(--surface-muted)",
              border: westError ? "1px solid var(--danger-border)" : "none",
              borderRadius: "10px",
              outline: "none",
              color: "var(--text)",
              boxSizing: "border-box",
            }}
          />
          {westError && (
            <div style={{ fontSize: "10px", color: "var(--danger-text)", marginTop: "3px" }}>
              {westError}
            </div>
          )}
        </div>

        <div>
          <div
            style={{
              fontSize: "11px",
              fontWeight: 600,
              color: eastError ? "var(--danger-text)" : "var(--text-muted)",
              marginBottom: "4px",
            }}
          >
            {t("m03.bbox.east")}
          </div>
          <input
            id="bbox-east"
            type="text"
            inputMode="decimal"
            placeholder="116.865000"
            value={eastStr}
            disabled={disabled}
            onChange={(e) => setEastStr(e.target.value)}
            style={{
              width: "100%",
              padding: "8px 12px",
              fontSize: "12px",
              background: "var(--surface-muted)",
              border: eastError ? "1px solid var(--danger-border)" : "none",
              borderRadius: "10px",
              outline: "none",
              color: "var(--text)",
              boxSizing: "border-box",
            }}
          />
          {eastError && (
            <div style={{ fontSize: "10px", color: "var(--danger-text)", marginTop: "3px" }}>
              {eastError}
            </div>
          )}
        </div>

        {children && <div style={{ gridColumn: "1 / -1" }}>{children}</div>}
      </div>
    </div>
  );
};
