import { useState } from "react";
import { Button, Dialog, InputGroup } from "@blueprintjs/core";

import { errorMessage } from "./plotAnalytics";
import { renamePlot, type PlotRecord } from "./plotCommands";
import { useI18n } from "../../lib/i18n";

/**
 * Rename dialog for the Plots tab (FR-9.1.3). Empty names are rejected both
 * here (Save disabled) and by the backend, whose message is shown on failure.
 * Mount it with `key={plot.id}` so the input starts from the current name.
 */
export function RenamePlotDialog({
  plot,
  onClose,
  onRenamed,
}: {
  plot: PlotRecord | null;
  onClose: () => void;
  onRenamed: (plot: PlotRecord) => void;
}) {
  const { t } = useI18n();
  const [value, setValue] = useState(plot?.name ?? "");
  const [error, setError] = useState<string | null>(null);
  const [isSaving, setIsSaving] = useState(false);
  const isEmpty = value.trim().length === 0;

  const save = (target: PlotRecord) => {
    setIsSaving(true);
    renamePlot(target.id, value)
      .then((renamed) => {
        setError(null);
        onRenamed(renamed);
      })
      .catch((err) => setError(errorMessage(err)))
      .finally(() => setIsSaving(false));
  };

  return (
    <Dialog
      isOpen={plot !== null}
      onClose={onClose}
      title={t("m09.rename.title")}
      style={{ width: 420, borderRadius: 16, background: "var(--surface)" }}
    >
      <div className="bp6-dialog-body" style={{ padding: "16px 20px" }}>
        <InputGroup
          value={value}
          onChange={(event) => setValue(event.target.value)}
          onKeyDown={(event) =>
            event.key === "Enter" && plot !== null && !isEmpty && !isSaving && save(plot)
          }
          placeholder={t("m09.rename.placeholder")}
        />
        {isEmpty && (
          <div style={{ marginTop: 6, fontSize: 11, color: "var(--danger-text)" }}>
            {t("m09.rename.empty")}
          </div>
        )}
        {error && (
          <div style={{ marginTop: 6, fontSize: 11, color: "var(--danger-text)" }}>{error}</div>
        )}
      </div>
      <div className="bp6-dialog-footer">
        <div className="bp6-dialog-footer-actions">
          <Button
            minimal
            text={t("common.cancel")}
            onClick={onClose}
            style={{
              borderRadius: 10,
              background: "var(--surface-chip)",
              color: "var(--text-body)",
              fontWeight: 600,
            }}
          />
          <Button
            minimal
            text={t("common.save")}
            loading={isSaving}
            disabled={isEmpty || plot === null}
            onClick={() => plot !== null && save(plot)}
            style={{
              borderRadius: 10,
              background: isEmpty ? "var(--surface-chip)" : "var(--surface-inverse)",
              color: isEmpty ? "var(--text-subtle)" : "var(--text-inverse)",
              fontWeight: 600,
            }}
          />
        </div>
      </div>
    </Dialog>
  );
}
