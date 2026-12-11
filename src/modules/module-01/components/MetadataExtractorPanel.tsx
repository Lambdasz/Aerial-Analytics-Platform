import { useEffect, useMemo, useState, type FC, type ReactNode } from "react";
import { Button, Callout, Dialog, Intent, Tag } from "@blueprintjs/core";
import { useI18n, type MessageKey, type TFunction } from "../../../lib/i18n";
import {
  describeCompleteness,
  hasAnyDjiTelemetry,
  metadataFieldLabel,
  metadataFromStoredImage,
  REQUIRED_METADATA_FIELDS,
  STORED_METADATA_FIELDS,
  type ImageMetadata,
} from "../imageMetadata";
import { formatSingleDate } from "../sessionStats";
import { getImageMetadata, type StoredImage } from "../sessionCommands";
import "./MetadataExtractorPanel.css";

interface MetadataExtractorPanelProps {
  image: StoredImage | null;
  onClose: () => void;
}

function fileNameOf(path: string): string {
  const parts = path.split(/[/\\]/);
  return parts[parts.length - 1] || path;
}

const EMPTY = <span className="m1-sd-fact__empty">—</span>;

function fact(label: string, value: ReactNode) {
  return (
    <div className="m1-sd-fact" key={label}>
      <dt>{label}</dt>
      <dd>{value ?? EMPTY}</dd>
    </div>
  );
}

function formatCoordinate(value?: number | null): string | null {
  return value === null || value === undefined ? null : `${value.toFixed(5)}°`;
}

function formatMeters(value?: number | null): string | null {
  return value === null || value === undefined ? null : `${value.toFixed(1)} m`;
}

function formatDegrees(value?: number | null): string | null {
  return value === null || value === undefined ? null : `${value.toFixed(1)}°`;
}

function formatSpeed(value?: number | null): string | null {
  return value === null || value === undefined ? null : `${value.toFixed(1)} m/s`;
}

const WHITE_BALANCE: Record<number, MessageKey> = {
  0: "m01.meta.code.auto",
  1: "m01.meta.code.manual",
};
const EXPOSURE_MODE: Record<number, MessageKey> = {
  0: "m01.meta.code.auto",
  1: "m01.meta.code.manual",
  2: "m01.meta.code.autoBracket",
};
const METERING_MODE: Record<number, MessageKey> = {
  1: "m01.meta.code.average",
  2: "m01.meta.code.centerWeighted",
  3: "m01.meta.code.spot",
  5: "m01.meta.code.pattern",
};
const COLOR_SPACE: Record<number, MessageKey> = {
  1: "m01.meta.code.srgb",
  65535: "m01.meta.code.uncalibrated",
};
const ORIENTATION: Record<number, MessageKey> = {
  1: "m01.meta.code.orientNormal",
  3: "m01.meta.code.rotate180",
  6: "m01.meta.code.rotate90",
  8: "m01.meta.code.rotate270",
};

/** EXIF stores these as codes. A string is already a label (stored-row fallback). */
function formatCode(
  value: number | string | null | undefined,
  labels: Record<number, MessageKey>,
  t: TFunction,
): string | null {
  if (value === null || value === undefined) return null;
  if (typeof value === "string") return value;
  const key = labels[value];
  return key ? t(key) : String(value);
}

function formatFlash(value: number | string | null | undefined, t: TFunction): string | null {
  if (value === null || value === undefined) return null;
  if (typeof value === "string") return value;
  return (value & 1) === 1 ? t("m01.meta.flashFired") : t("m01.meta.flashNotFired");
}

export const MetadataExtractorPanel: FC<MetadataExtractorPanelProps> = ({ image, onClose }) => {
  const { t } = useI18n();
  const L = (field: keyof ImageMetadata) => metadataFieldLabel(field, t);
  const stored = useMemo(() => (image ? metadataFromStoredImage(image) : null), [image]);
  const [live, setLive] = useState<{ id: string; meta: ImageMetadata } | null>(null);
  const [failedId, setFailedId] = useState<string | null>(null);
  const imageId = image?.id;

  useEffect(() => {
    if (!imageId) return;
    let alive = true;
    getImageMetadata(imageId)
      .then((meta) => {
        if (alive) setLive({ id: imageId, meta });
      })
      .catch(() => {
        if (alive) setFailedId(imageId);
      });
    return () => {
      alive = false;
    };
  }, [imageId]);

  const matched = live !== null && live.id === image?.id ? live : null;
  const currentLive = matched?.meta ?? null;
  const readFailed = failedId === image?.id;
  const reading = Boolean(image) && currentLive === null && !readFailed;
  // A successful read is the file. Until then, only the columns import stored
  // count — exposure and XMP were never on the row, so they must not look missing.
  const metadata = currentLive ?? stored;
  const completeness = useMemo(
    () =>
      metadata
        ? describeCompleteness(metadata, currentLive ? undefined : STORED_METADATA_FIELDS)
        : null,
    [metadata, currentLive],
  );

  if (!image || !metadata || !completeness) return null;

  const isComplete = completeness.missingRequired.length === 0;
  const djiAvailable = hasAnyDjiTelemetry(metadata);
  const counted = completeness.present.length + completeness.missing.length;

  return (
    <Dialog
      isOpen
      onClose={onClose}
      title={t("m01.meta.dialogTitle", { name: fileNameOf(image.filePath) })}
      className="m1-custom-dialog m1-meta-dialog"
      portalClassName="m1-dialog-portal"
    >
      <div className="m1-dialog-content m1-meta-content">
        <Callout
          intent={isComplete ? Intent.SUCCESS : Intent.WARNING}
          icon={isComplete ? "tick-circle" : "warning-sign"}
        >
          <Tag minimal intent={isComplete ? Intent.SUCCESS : Intent.WARNING}>
            {t("m01.meta.requiredComplete", {
              done: REQUIRED_METADATA_FIELDS.length - completeness.missingRequired.length,
              total: REQUIRED_METADATA_FIELDS.length,
            })}
          </Tag>
          {!isComplete && (
            <p className="m1-meta-missing">
              {t("m01.meta.requiredMissing", {
                fields: completeness.missingRequired.map(L).join(", "),
              })}
            </p>
          )}
          <p className="m1-meta-note">
            {reading
              ? t("m01.meta.reading")
              : t(currentLive ? "m01.meta.availableFromFile" : "m01.meta.availableFromImport", {
                  present: completeness.present.length,
                  counted,
                })}
          </p>
          {readFailed && <p className="m1-meta-note">{t("m01.meta.readFailed")}</p>}
        </Callout>

        <section className="m1-meta-group">
          <h3>{t("m01.meta.group.quality")}</h3>
          <dl className="m1-sd-facts m1-tabular">
            {fact(
              t("m01.meta.field.exposureStatus"),
              image.exposureStatus === "over"
                ? t("m01.detail.overExposed")
                : image.exposureStatus === "under"
                  ? t("m01.detail.underExposed")
                  : image.exposureStatus === "normal"
                    ? t("m01.meta.exposureNormal")
                    : null,
            )}
            {fact(
              t("m01.meta.field.blurScore"),
              image.blurScore !== null
                ? `${image.blurScore.toFixed(1)}${image.isBlurry ? ` · ${t("m01.detail.blurry")}` : ""}`
                : null,
            )}
          </dl>
        </section>

        <section className="m1-meta-group">
          <h3>{t("m01.meta.group.dimensions")}</h3>
          <dl className="m1-sd-facts m1-tabular">
            {fact(
              t("m01.meta.size"),
              metadata.width && metadata.height
                ? `${metadata.width} × ${metadata.height} px`
                : null,
            )}
            {fact(L("format"), metadata.format)}
            {fact(L("orientation"), formatCode(metadata.orientation, ORIENTATION, t))}
          </dl>
        </section>

        <section className="m1-meta-group">
          <h3>{t("m01.meta.group.time")}</h3>
          <dl className="m1-sd-facts m1-tabular">
            {fact(
              L("dateTimeOriginal"),
              metadata.dateTimeOriginal ? formatSingleDate(metadata.dateTimeOriginal, true) : null,
            )}
          </dl>
        </section>

        <section className="m1-meta-group">
          <h3>{t("m01.meta.group.location")}</h3>
          <dl className="m1-sd-facts m1-tabular">
            {fact(
              t("m01.meta.coordinates"),
              metadata.gpsLatitude !== null &&
                metadata.gpsLatitude !== undefined &&
                metadata.gpsLongitude !== null &&
                metadata.gpsLongitude !== undefined
                ? `${formatCoordinate(metadata.gpsLatitude)}, ${formatCoordinate(metadata.gpsLongitude)}`
                : null,
            )}
            {fact(L("gpsAltitudeM"), formatMeters(metadata.gpsAltitudeM))}
            {fact(L("absoluteAltitudeM"), formatMeters(metadata.absoluteAltitudeM))}
          </dl>
        </section>

        <section className="m1-meta-group">
          <h3>{t("m01.meta.group.camera")}</h3>
          <dl className="m1-sd-facts m1-tabular">
            {fact(L("make"), metadata.make)}
            {fact(L("cameraModelName"), metadata.cameraModelName)}
            {fact(
              L("exposureTimeS"),
              metadata.exposureTimeS ? `1/${Math.round(1 / metadata.exposureTimeS)} s` : null,
            )}
            {fact(L("fNumber"), metadata.fNumber ? `f/${metadata.fNumber}` : null)}
            {fact(L("iso"), metadata.iso)}
            {fact(
              L("focalLengthMm"),
              metadata.focalLengthMm ? `${metadata.focalLengthMm} mm` : null,
            )}
            {fact(
              L("focalLength35mm"),
              metadata.focalLength35mm ? `${metadata.focalLength35mm} mm` : null,
            )}
            {fact(L("flash"), formatFlash(metadata.flash, t))}
            {fact(L("whiteBalance"), formatCode(metadata.whiteBalance, WHITE_BALANCE, t))}
            {fact(L("meteringMode"), formatCode(metadata.meteringMode, METERING_MODE, t))}
            {fact(L("exposureMode"), formatCode(metadata.exposureMode, EXPOSURE_MODE, t))}
            {fact(L("digitalZoomRatio"), metadata.digitalZoomRatio)}
            {fact(L("colorSpace"), formatCode(metadata.colorSpace, COLOR_SPACE, t))}
            {fact(
              t("m01.meta.field.exposureStatus"),
              image.exposureStatus === "over"
                ? t("m01.detail.overExposed")
                : image.exposureStatus === "under"
                  ? t("m01.detail.underExposed")
                  : image.exposureStatus === "normal"
                    ? t("m01.meta.exposureNormal")
                    : t("m01.meta.qualityUnavailable"),
            )}
            {fact(
              t("m01.meta.field.blurScore"),
              image.blurScore !== null
                ? `${image.blurScore.toFixed(1)}${image.isBlurry ? ` · ${t("m01.detail.blurry")}` : ""}`
                : t("m01.meta.qualityUnavailable"),
            )}
          </dl>
        </section>

        <section className="m1-meta-group">
          <h3>{t("m01.meta.group.telemetry")}</h3>
          {djiAvailable ? (
            <dl className="m1-sd-facts m1-tabular">
              {fact(L("relativeAltitudeM"), formatMeters(metadata.relativeAltitudeM))}
              {fact(L("gimbalRollDegree"), formatDegrees(metadata.gimbalRollDegree))}
              {fact(L("gimbalYawDegree"), formatDegrees(metadata.gimbalYawDegree))}
              {fact(L("gimbalPitchDegree"), formatDegrees(metadata.gimbalPitchDegree))}
              {fact(L("flightRollDegree"), formatDegrees(metadata.flightRollDegree))}
              {fact(L("flightYawDegree"), formatDegrees(metadata.flightYawDegree))}
              {fact(L("flightPitchDegree"), formatDegrees(metadata.flightPitchDegree))}
              {fact(L("flightXSpeed"), formatSpeed(metadata.flightXSpeed))}
              {fact(L("flightYSpeed"), formatSpeed(metadata.flightYSpeed))}
              {fact(L("flightZSpeed"), formatSpeed(metadata.flightZSpeed))}
            </dl>
          ) : (
            <p className="m1-meta-note">
              {reading
                ? t("m01.meta.readingTelemetry")
                : readFailed
                  ? t("m01.meta.telemetryUnreadable")
                  : t("m01.meta.noTelemetry")}
            </p>
          )}
        </section>
      </div>
      <div className="m1-dialog-footer">
        <Button text={t("common.close")} onClick={onClose} />
      </div>
    </Dialog>
  );
};
