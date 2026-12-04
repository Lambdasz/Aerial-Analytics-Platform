import React, { useEffect, useState, useCallback, useRef } from "react";
import {
  Dialog,
  DialogBody,
  DialogFooter,
  Button,
  ProgressBar,
  Intent,
  Callout,
} from "@blueprintjs/core";
import { cancelImportJob, getImportJobStatus } from "../../services/api";
import type { JobRecord } from "../../types/storage";
import { translate, useI18n } from "../../../../lib/i18n";

export interface ImportProgressModalProps {
  isOpen: boolean;
  jobId: string | null;
  onClose: () => void;
  onSuccess: (resultImageId: string) => void;
}

export const ImportProgressModal: React.FC<ImportProgressModalProps> = ({
  isOpen,
  jobId,
  onClose,
  onSuccess,
}) => {
  const { t } = useI18n();
  const [jobRecord, setJobRecord] = useState<JobRecord | null>(null);
  const [isCancelling, setIsCancelling] = useState(false);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);
  const pollTimerRef = useRef<number | null>(null);

  // Cek apakah proses sudah memasuki Point of No Return
  const isPointOfNoReturn = jobRecord?.stage === "registrasi" || jobRecord?.stage === "selesai";

  const fetchStatus = useCallback(async () => {
    if (!jobId) return;
    try {
      const record = await getImportJobStatus(jobId);
      setJobRecord(record);

      if (record.status === "completed") {
        if (pollTimerRef.current) clearInterval(pollTimerRef.current);
        if (record.result_image_id) {
          onSuccess(record.result_image_id);
        }
      } else if (record.status === "failed") {
        if (pollTimerRef.current) clearInterval(pollTimerRef.current);
        setErrorMsg(record.message || translate("m03.imp.p.failed"));
      } else if (record.status === "cancelled") {
        if (pollTimerRef.current) clearInterval(pollTimerRef.current);
        setErrorMsg(translate("m03.imp.p.cancelled"));
      }
    } catch (err: unknown) {
      console.warn("Gagal polling status job:", err);
    }
  }, [jobId, onSuccess]);

  useEffect(() => {
    if (!isOpen || !jobId) {
      if (pollTimerRef.current) clearInterval(pollTimerRef.current);
      return;
    }

    const initialTimer = window.setTimeout(() => {
      void fetchStatus();
    }, 10);

    pollTimerRef.current = window.setInterval(() => {
      void fetchStatus();
    }, 600);

    return () => {
      window.clearTimeout(initialTimer);
      if (pollTimerRef.current) {
        clearInterval(pollTimerRef.current);
      }
    };
  }, [isOpen, jobId, fetchStatus]);

  const handleCancel = async () => {
    if (!jobId || isCancelling || isPointOfNoReturn) return;
    setIsCancelling(true);
    try {
      await cancelImportJob(jobId);
      await fetchStatus();
    } catch (err: unknown) {
      console.error("Gagal membatalkan job:", err);
    } finally {
      setIsCancelling(false);
    }
  };

  const stageDisplayLabel = (stage: string) => {
    switch (stage) {
      case "validasi":
        return t("m03.imp.p.validate");
      case "salin_asli":
        return t("m03.imp.p.copy");
      case "dekompresi":
        return t("m03.imp.p.decompress");
      case "loop_adaptif":
        return t("m03.imp.p.optimize");
      case "registrasi":
        return t("m03.imp.p.register");
      case "selesai":
        return t("m03.imp.p.done");
      default:
        return stage;
    }
  };

  const progressVal = Math.min(Math.max((jobRecord?.progress_percent ?? 0) / 100, 0), 1);
  const isFinished =
    jobRecord?.status === "completed" ||
    jobRecord?.status === "failed" ||
    jobRecord?.status === "cancelled";

  return (
    <Dialog
      isOpen={isOpen}
      onClose={() => {
        onClose();
      }}
      title={t("m03.imp.p.title")}
      icon="cloud-upload"
      style={{ width: "480px", borderRadius: "16px" }}
      canOutsideClickClose={isFinished}
    >
      <DialogBody>
        <div style={{ display: "flex", flexDirection: "column", gap: "16px" }}>
          <div>
            <div style={{ display: "flex", justifyContent: "space-between", marginBottom: "6px" }}>
              <span style={{ fontWeight: 600, fontSize: "13px" }}>
                {jobRecord ? stageDisplayLabel(jobRecord.stage) : t("plugins.exec.initializing")}
              </span>
              <span style={{ fontWeight: 600, fontSize: "13px", color: "#5c7080" }}>
                {Math.round(progressVal * 100)}%
              </span>
            </div>
            <ProgressBar
              value={progressVal}
              intent={
                jobRecord?.status === "failed"
                  ? Intent.DANGER
                  : jobRecord?.status === "completed"
                    ? Intent.SUCCESS
                    : Intent.PRIMARY
              }
              stripes={!isFinished}
              animate={!isFinished}
            />
          </div>

          {jobRecord?.message && (
            <div
              style={{
                fontSize: "12px",
                color: "#5c7080",
                background: "#f5f8fa",
                padding: "8px 12px",
                borderRadius: "4px",
                fontFamily: "monospace",
              }}
            >
              {jobRecord.message}
            </div>
          )}

          {errorMsg && (
            <Callout intent={Intent.DANGER} icon="error" style={{ fontSize: "12px" }}>
              {errorMsg}
            </Callout>
          )}

          {isPointOfNoReturn && !isFinished && (
            <div style={{ fontSize: "11px", color: "#8a9ba8", fontStyle: "italic" }}>
              * Pekerjaan telah mencapai tahap pendaftaran akhir dan tidak dapat dibatalkan.
            </div>
          )}
        </div>
      </DialogBody>

      <DialogFooter
        actions={
          <div style={{ display: "flex", gap: "8px" }}>
            {!isFinished && (
              <Button
                intent={Intent.DANGER}
                minimal
                text={t("m03.imp.p.cancel")}
                onClick={() => void handleCancel()}
                loading={isCancelling}
                disabled={isPointOfNoReturn || isCancelling}
              />
            )}
            {isFinished && (
              <Button
                intent={jobRecord?.status === "completed" ? Intent.SUCCESS : Intent.NONE}
                text={t("common.close")}
                onClick={onClose}
              />
            )}
          </div>
        }
      />
    </Dialog>
  );
};
