import { useEffect, useMemo, useState, type FC } from "react";
import { Alert, Intent, Tag } from "@blueprintjs/core";
import { listen } from "@tauri-apps/api/event";
import { BACKGROUND_TASK_EVENT, isLive, type TaskSnapshot } from "../../../lib/backgroundTasks";
import { translate, useI18n, type MessageKey, type TFunction } from "../../../lib/i18n";
import { Rich } from "../../../lib/i18n/Rich";
import {
  commandErrorMessage,
  copyImageToSession,
  deleteImage,
  getImagesBySession,
  moveImageToSession,
  type Session,
  type StoredImage,
} from "../sessionCommands";
import {
  describeCompleteness,
  metadataFromStoredImage,
  STORED_METADATA_FIELDS,
} from "../imageMetadata";
import {
  formatSingleDate,
  unknownCaptureDate,
  formatTimestamp,
  getSessionStage,
  parseCameraDate,
  shortId,
  type SessionStage,
} from "../sessionStats";
import { loadImageThumbnail } from "../../../lib/imagePreview";
import { MetadataExtractorPanel } from "./MetadataExtractorPanel";
import { MoveCopyImageDialog } from "./SessionDialogs";
import { DroneProfileDialog } from "./DroneProfileDialog";
import "./SessionDetail.css";

interface SessionDetailProps {
  session: Session;
  projectName: string;
  busy: boolean;
  /** Other sessions of the same project — the move/copy targets. */
  otherSessions: Session[];
  onBack: () => void;
  onToggleStatus: (session: Session) => void;
  onAssignImage: (session: Session) => void;
  onCopyId: (id: string) => void;
  /** Toast + refresh, shared with the import dialog's success path. */
  onImagesChanged: (message: string) => Promise<void>;
}

type SortKey = "name" | "taken";
type SortDir = "asc" | "desc";

const PAGE_STEP = 8;
const STEP_LABELS: readonly MessageKey[] = [
  "m01.card.step.created",
  "m01.card.step.imagesAdded",
  "m01.card.step.archived",
];

function fileNameOf(path: string): string {
  const parts = path.split(/[/\\]/);
  return parts[parts.length - 1] || path;
}

function formatBytes(size: number | null): string {
  if (size === null) return "—";
  if (size < 1024) return `${size} B`;
  if (size < 1024 * 1024) return `${(size / 1024).toFixed(0)} KB`;
  return `${(size / (1024 * 1024)).toFixed(1)} MB`;
}

function formatGps(lat: number | null, lon: number | null): string {
  if (lat === null || lon === null) return translate("m01.detail.noGps");
  return `${lat.toFixed(5)}, ${lon.toFixed(5)}`;
}

function cameraLabel(image: StoredImage): string {
  const parts = [image.make, image.cameraModel].filter(Boolean);
  return parts.length > 0 ? parts.join(" ") : translate("m01.detail.unknownCamera");
}

function hasMissingRequiredMetadata(image: StoredImage): boolean {
  return (
    describeCompleteness(metadataFromStoredImage(image), STORED_METADATA_FIELDS).missingRequired
      .length > 0
  );
}

const ImageThumb: FC<{ path: string; format: string | null; fileSize: number | null }> = ({
  path,
  format,
  fileSize,
}) => {
  const [url, setUrl] = useState<string | null>(null);
  const [missing, setMissing] = useState(false);

  useEffect(() => {
    let alive = true;
    loadImageThumbnail(path, fileSize)
      .then((next) => {
        if (alive) setUrl(next);
      })
      .catch(() => {
        if (alive) setMissing(true);
      });
    return () => {
      alive = false;
      // The URL is owned by the session-wide thumbnail cache and shared with
      // other views, so it is deliberately not revoked here.
    };
  }, [path, fileSize]);

  if (url) return <img className="m1-meta__thumb" src={url} alt="" />;
  return (
    <span className="m1-meta__thumb m1-meta__thumb--empty">
      {missing ? "—" : (format ?? "…").slice(0, 3).toUpperCase()}
    </span>
  );
};

const StageStepper: FC<{ stage: SessionStage; completed: boolean }> = ({ stage, completed }) => {
  const { t } = useI18n();
  return (
    <ol className="m1-sd-steps" aria-label={t("m01.card.stage")}>
      {STEP_LABELS.map((label, index) => {
        const step = (index + 1) as SessionStage;
        const state =
          step < stage || (completed && step === stage)
            ? "done"
            : step === stage
              ? "current"
              : "upcoming";
        return (
          <li
            key={label}
            className={`m1-sd-step m1-sd-step--${state}`}
            aria-current={state === "current" ? "step" : undefined}
          >
            <span className="m1-sd-step__dot" aria-hidden="true">
              {state === "done" ? "✓" : step}
            </span>
            <span className="m1-sd-step__label">{t(label)}</span>
          </li>
        );
      })}
    </ol>
  );
};

export const SessionDetail: FC<SessionDetailProps> = ({
  session,
  projectName,
  busy,
  otherSessions,
  onBack,
  onToggleStatus,
  onAssignImage,
  onCopyId,
  onImagesChanged,
}) => {
  const { t, compareText, formatNumber } = useI18n();
  const [sortKey, setSortKey] = useState<SortKey>("taken");
  const [sortDir, setSortDir] = useState<SortDir>("asc");
  const [visibleCount, setVisibleCount] = useState(PAGE_STEP);
  const [images, setImages] = useState<StoredImage[]>([]);
  const [imagesError, setImagesError] = useState<string | null>(null);
  const [imagesLoading, setImagesLoading] = useState(true);
  const [selectedImageId, setSelectedImageId] = useState<string | null>(null);
  const [menuImageId, setMenuImageId] = useState<string | null>(null);
  const [actionTarget, setActionTarget] = useState<{
    image: StoredImage;
    mode: "move" | "copy";
  } | null>(null);
  const [deleteTarget, setDeleteTarget] = useState<StoredImage | null>(null);
  const [droneDialogOpen, setDroneDialogOpen] = useState(false);
  const [actionBusy, setActionBusy] = useState(false);
  const [actionError, setActionError] = useState<string | null>(null);

  const handleMoveOrCopy = async (
    mode: "move" | "copy",
    image: StoredImage,
    targetSessionId: string,
  ) => {
    if (mode === "move") {
      await moveImageToSession(image.id, targetSessionId);
    } else {
      await copyImageToSession(image.id, targetSessionId);
    }
    setActionTarget(null);
    await onImagesChanged(mode === "move" ? t("m01.detail.moved") : t("m01.detail.copied"));
  };

  const handleDeleteImage = async () => {
    if (!deleteTarget) return;
    setActionBusy(true);
    setActionError(null);
    try {
      const outcome = await deleteImage(deleteTarget.id);
      setDeleteTarget(null);
      await onImagesChanged(
        outcome.filesLeft ? t("m01.detail.deletedFilesLeft") : t("m01.detail.deleted"),
      );
    } catch (err) {
      setActionError(commandErrorMessage(err));
    } finally {
      setActionBusy(false);
    }
  };

  // The row menu is hand-rolled (a portal-free dropdown like the project
  // picker's) because Blueprint's Popover does not anchor in the Tauri
  // webview. That means the dismissal behaviour is ours too: closing happens
  // on Escape, and on the first pointer outside the open menu.
  useEffect(() => {
    if (menuImageId === null) return;
    const dismiss = (event: MouseEvent | KeyboardEvent) => {
      if (event instanceof KeyboardEvent) {
        if (event.key === "Escape") setMenuImageId(null);
        return;
      }
      const target = event.target as HTMLElement | null;
      if (!target?.closest(".m1-meta__menu-anchor")) setMenuImageId(null);
    };
    document.addEventListener("pointerdown", dismiss);
    document.addEventListener("keydown", dismiss);
    return () => {
      document.removeEventListener("pointerdown", dismiss);
      document.removeEventListener("keydown", dismiss);
    };
  }, [menuImageId]);

  useEffect(() => {
    let alive = true;
    let latestRead = 0;
    const refresh = async () => {
      const read = ++latestRead;
      const isCurrent = () => alive && read === latestRead;
      try {
        const rows = await getImagesBySession(session.id);
        if (isCurrent()) {
          setImages(rows);
          setImagesError(null);
        }
      } catch (err) {
        if (isCurrent()) setImagesError(commandErrorMessage(err));
      } finally {
        if (isCurrent()) setImagesLoading(false);
      }
    };

    const subscription = listen<TaskSnapshot>(BACKGROUND_TASK_EVENT, ({ payload: task }) => {
      if (
        alive &&
        task.kind === "blur_scoring" &&
        task.sessionId === session.id &&
        !isLive(task.state)
      ) {
        void refresh();
      }
    });
    // A completion before the listener is registered is reflected in the initial read.
    void subscription
      .catch(() => {})
      .then(() => {
        if (alive) void refresh();
      });
    return () => {
      alive = false;
      void subscription.then((unlisten) => unlisten()).catch(() => {});
    };
  }, [session.id]);

  const selectedImage = images.find((image) => image.id === selectedImageId) ?? null;
  const hasImages = images.length > 0;
  const stage = getSessionStage(session, hasImages);
  const isActive = session.status === "active";

  const sortedRows = useMemo(() => {
    const dir = sortDir === "asc" ? 1 : -1;
    return [...images].sort((a, b) => {
      if (sortKey === "name") {
        return compareText(fileNameOf(a.filePath), fileNameOf(b.filePath)) * dir;
      }
      const aMs = a.capturedAt ? parseCameraDate(a.capturedAt).getTime() : 0;
      const bMs = b.capturedAt ? parseCameraDate(b.capturedAt).getTime() : 0;
      return (aMs - bMs) * dir;
    });
  }, [images, sortKey, sortDir, compareText]);

  const shownRows = sortedRows.slice(0, visibleCount);

  const handleSort = (key: SortKey) => {
    if (key === sortKey) {
      setSortDir((prev) => (prev === "asc" ? "desc" : "asc"));
    } else {
      setSortKey(key);
      setSortDir("asc");
    }
  };

  const sortIcon = (key: SortKey) => (sortKey === key && sortDir === "desc" ? "↓" : "↑");

  return (
    <div className="m1-sd">
      {/* Breadcrumb */}
      <nav className="m1-sd-breadcrumb" aria-label={t("m01.detail.breadcrumb")}>
        <button
          type="button"
          className="m1-sd-breadcrumb__back"
          data-m1-session-back
          onClick={onBack}
        >
          {t("m01.page.title")}
        </button>
        <span className="m1-sd-breadcrumb__sep" aria-hidden="true">
          ›
        </span>
        <span className="m1-sd-breadcrumb__item">{projectName}</span>
        <span className="m1-sd-breadcrumb__sep" aria-hidden="true">
          ›
        </span>
        <span className="m1-sd-breadcrumb__current" aria-current="page">
          {session.name}
        </span>
      </nav>

      {/* Header */}
      <header className="m1-sd-header">
        <div className="m1-sd-header__info">
          <div className="m1-sd-header__meta">
            <span
              className={`m1-sd-status ${isActive ? "m1-sd-status--active" : "m1-sd-status--archived"}`}
            >
              {isActive ? t("m01.status.active") : t("m01.status.archived")}
            </span>
            <code className="m1-sd-id-chip m1-tabular" title={session.id}>
              {shortId(session.id)}
            </code>
            <button
              type="button"
              className="m1-sd-copy-btn"
              onClick={() => onCopyId(session.id)}
              aria-label={t("m01.detail.copySessionId")}
            >
              {t("m01.card.copyId")}
            </button>
          </div>
          <h1 className="m1-sd-header__title">{session.name}</h1>
          <p className="m1-sd-header__subtitle">
            {t("m01.detail.subtitle", { project: projectName })}
          </p>
        </div>

        <div className="m1-sd-header__actions">
          <button
            type="button"
            className="m1-sd-btn m1-sd-btn--outline"
            onClick={() => setDroneDialogOpen(true)}
            disabled={busy}
          >
            {t("m01.drone.open")}
          </button>
          <button
            type="button"
            className="m1-sd-btn m1-sd-btn--outline"
            onClick={() => onToggleStatus(session)}
            disabled={busy}
          >
            {isActive ? t("m01.detail.archiveSession") : t("m01.detail.activateSession")}
          </button>
          <button
            type="button"
            className="m1-sd-btn m1-sd-btn--primary"
            data-m1-detail-import
            onClick={() => onAssignImage(session)}
            disabled={busy}
          >
            {t("m01.action.addImagery")}
          </button>
        </div>
      </header>

      <div className="m1-sd-body">
        <div className="m1-sd-main">
          {/* Stage panel */}
          <section className="m1-sd-panel" aria-labelledby="m1-sd-stage-heading">
            <div className="m1-sd-panel__head">
              <h2 id="m1-sd-stage-heading" className="m1-sd-panel__title">
                {t("m01.card.stage")}
              </h2>
              <span className="m1-sd-panel__meta m1-tabular">
                {t("m01.detail.stageOf", { stage, total: 3 })}
              </span>
            </div>
            <StageStepper stage={stage} completed={session.status === "archived"} />
          </section>

          {/* Images panel */}
          <section className="m1-sd-panel" aria-labelledby="m1-sd-images-heading">
            <div className="m1-sd-panel__head">
              <div className="m1-sd-panel__title-row">
                <h2 id="m1-sd-images-heading" className="m1-sd-panel__title">
                  {t("m01.detail.imagesTelemetry")}
                </h2>
                <span className="m1-sd-count-badge m1-tabular">
                  {imagesLoading ? "…" : images.length}
                </span>
              </div>
              <div className="m1-sd-sort">
                <button type="button" className="m1-sd-th-btn" onClick={() => handleSort("name")}>
                  {t("m01.picker.name")} {sortIcon("name")}
                </button>
                <button type="button" className="m1-sd-th-btn" onClick={() => handleSort("taken")}>
                  {t("m01.meta.group.time")} {sortIcon("taken")}
                </button>
              </div>
            </div>

            {imagesError ? (
              <p className="m1-sd-note">{imagesError}</p>
            ) : imagesLoading ? (
              <p className="m1-sd-note">{t("m01.detail.loadingImages")}</p>
            ) : hasImages ? (
              <>
                <ul className="m1-meta-list">
                  {shownRows.map((image) => (
                    <li key={image.id} className="m1-meta">
                      <ImageThumb
                        path={image.filePath}
                        format={image.format}
                        fileSize={image.fileSize}
                      />
                      <div className="m1-meta__body">
                        <button
                          type="button"
                          className="m1-meta__name"
                          title={image.filePath}
                          onClick={() => setSelectedImageId(image.id)}
                        >
                          {fileNameOf(image.filePath)}
                        </button>
                        <p className="m1-meta__line">
                          {(image.format ?? t("m01.detail.unknownFormat")).toUpperCase()}
                          {" · "}
                          {image.width && image.height
                            ? `${image.width}×${image.height}`
                            : t("m01.detail.noSize")}
                          {" · "}
                          {formatBytes(image.fileSize)}
                        </p>
                        <p className="m1-meta__line">
                          {cameraLabel(image)}
                          {" · "}
                          {image.capturedAt
                            ? formatSingleDate(image.capturedAt, true)
                            : t("m01.detail.noTime")}
                        </p>
                        <p className="m1-meta__line">
                          {formatGps(image.locationLat, image.locationLon)}
                          {image.gpsAltitudeM !== null
                            ? ` · ${image.gpsAltitudeM.toFixed(0)} m`
                            : ""}
                          {typeof image.gsdM === "number" && image.gsdM > 0 ? (
                            <span title={gsdSourceLabel(image.gsdSource, t)}>
                              {" · "}
                              {t("m01.detail.gsd", {
                                value: formatNumber(image.gsdM * 100, {
                                  maximumFractionDigits: 1,
                                }),
                              })}
                            </span>
                          ) : null}
                          {image.analysisReady === false ? ` · ${t("m01.detail.notReady")}` : ""}
                          {image.exposureStatus === "over"
                            ? ` · ${t("m01.detail.overExposed")}`
                            : ""}
                          {image.exposureStatus === "under"
                            ? ` · ${t("m01.detail.underExposed")}`
                            : ""}
                        </p>
                        {(image.analysisReady === false ||
                          image.exposureStatus === "over" ||
                          image.exposureStatus === "under" ||
                          image.isBlurry === true ||
                          hasMissingRequiredMetadata(image)) && (
                          <div className="m1-meta__flags">
                            {image.analysisReady === false && (
                              <Tag minimal intent={Intent.WARNING}>
                                {t("m01.detail.notReady")}
                              </Tag>
                            )}
                            {image.exposureStatus === "over" && (
                              <Tag minimal intent={Intent.WARNING}>
                                {t("m01.detail.overExposed")}
                              </Tag>
                            )}
                            {image.exposureStatus === "under" && (
                              <Tag minimal intent={Intent.WARNING}>
                                {t("m01.detail.underExposed")}
                              </Tag>
                            )}
                            {image.isBlurry === true && (
                              <Tag minimal intent={Intent.WARNING}>
                                {t("m01.detail.blurry")}
                              </Tag>
                            )}
                            {hasMissingRequiredMetadata(image) && (
                              <Tag minimal intent={Intent.WARNING}>
                                {t("m01.detail.metadataIncomplete")}
                              </Tag>
                            )}
                          </div>
                        )}
                      </div>
                      <div className="m1-meta__menu-anchor">
                        <button
                          type="button"
                          className="m1-meta__more"
                          aria-haspopup="menu"
                          aria-expanded={menuImageId === image.id}
                          aria-label={t("m01.detail.actionsFor", {
                            name: fileNameOf(image.filePath),
                          })}
                          onClick={() =>
                            setMenuImageId((current) => (current === image.id ? null : image.id))
                          }
                        >
                          ⋯
                        </button>
                        {menuImageId === image.id && (
                          <div className="m1-meta__menu" role="menu">
                            <button
                              type="button"
                              role="menuitem"
                              className="m1-meta__menu-item"
                              onClick={() => {
                                setDeleteTarget(image);
                                setMenuImageId(null);
                              }}
                            >
                              {t("common.delete")}
                            </button>
                            <button
                              type="button"
                              role="menuitem"
                              className="m1-meta__menu-item"
                              disabled={otherSessions.length === 0}
                              onClick={() => {
                                setActionTarget({ image, mode: "move" });
                                setMenuImageId(null);
                              }}
                            >
                              {t("m01.detail.moveToOther")}
                            </button>
                            <button
                              type="button"
                              role="menuitem"
                              className="m1-meta__menu-item"
                              disabled={otherSessions.length === 0}
                              onClick={() => {
                                setActionTarget({ image, mode: "copy" });
                                setMenuImageId(null);
                              }}
                            >
                              {t("m01.detail.copyToOther")}
                            </button>
                          </div>
                        )}
                      </div>
                    </li>
                  ))}
                </ul>
                <div className="m1-sd-table-footer">
                  <span className="m1-tabular">
                    {t("m01.detail.showing", { shown: shownRows.length, total: images.length })}
                  </span>
                  {visibleCount < images.length && (
                    <button
                      type="button"
                      className="m1-sd-link-btn"
                      onClick={() => setVisibleCount((n) => n + PAGE_STEP)}
                    >
                      {t("m01.detail.showMore")}
                    </button>
                  )}
                </div>
              </>
            ) : (
              <div className="m1-sd-empty">
                <h3 className="m1-sd-empty__title">{t("m01.stats.noImages")}</h3>
                <p className="m1-sd-empty__text">{t("m01.detail.emptyText")}</p>
                <button
                  type="button"
                  className="m1-sd-btn m1-sd-btn--primary"
                  onClick={() => onAssignImage(session)}
                  disabled={busy}
                >
                  {t("m01.action.addImagery")}
                </button>
              </div>
            )}
          </section>
        </div>

        {/* Side column: session facts */}
        <aside className="m1-sd-side" aria-labelledby="m1-sd-info-heading">
          <section className="m1-sd-panel">
            <h2 id="m1-sd-info-heading" className="m1-sd-panel__title">
              {t("m01.detail.sessionInfo")}
            </h2>
            <dl className="m1-sd-facts m1-tabular">
              <div className="m1-sd-fact">
                <dt>{t("m01.detail.project")}</dt>
                <dd>{projectName}</dd>
              </div>
              <div className="m1-sd-fact">
                <dt>{t("m01.summary.totalImages")}</dt>
                <dd>{imagesLoading ? "…" : images.length}</dd>
              </div>
              <div className="m1-sd-fact">
                <dt>{t("m01.fact.createdAt")}</dt>
                <dd>{formatTimestamp(session.createdAt, true)}</dd>
              </div>
              <div className="m1-sd-fact">
                <dt>{t("m01.fact.updatedAt")}</dt>
                <dd>{formatTimestamp(session.updatedAt, true)}</dd>
              </div>
              <div className="m1-sd-fact">
                <dt>{t("m01.fact.startDate")}</dt>
                <dd>
                  {session.dateStart
                    ? formatSingleDate(session.dateStart, true)
                    : unknownCaptureDate()}
                </dd>
              </div>
              <div className="m1-sd-fact">
                <dt>{t("m01.fact.endDate")}</dt>
                <dd>
                  {session.dateEnd ? formatSingleDate(session.dateEnd, true) : unknownCaptureDate()}
                </dd>
              </div>
            </dl>
          </section>
        </aside>
      </div>

      <MetadataExtractorPanel image={selectedImage} onClose={() => setSelectedImageId(null)} />

      <DroneProfileDialog
        isOpen={droneDialogOpen}
        session={session}
        onClose={() => setDroneDialogOpen(false)}
        onImagesChanged={onImagesChanged}
      />

      {actionTarget && (
        <MoveCopyImageDialog
          key={`${actionTarget.image.id}-${actionTarget.mode}`}
          image={actionTarget.image}
          mode={actionTarget.mode}
          sessions={otherSessions}
          onClose={() => setActionTarget(null)}
          onConfirm={handleMoveOrCopy}
        />
      )}

      <Alert
        isOpen={deleteTarget !== null}
        onClose={() => {
          if (!actionBusy) {
            setDeleteTarget(null);
            setActionError(null);
          }
        }}
        onConfirm={() => void handleDeleteImage()}
        intent={Intent.DANGER}
        className="m1-custom-dialog m1-custom-alert"
        cancelButtonText={t("common.cancel")}
        confirmButtonText={t("m01.detail.deleteImage")}
        icon="trash"
        canEscapeKeyCancel={!actionBusy}
        canOutsideClickCancel={!actionBusy}
        loading={actionBusy}
      >
        <div className="m1-alert-body">
          <p className="m1-alert-message">
            <Rich
              text={t("m01.detail.deleteImageConfirm")}
              values={{
                name: <strong>{deleteTarget ? fileNameOf(deleteTarget.filePath) : ""}</strong>,
              }}
            />
          </p>
          <p className="m1-alert-subtext">
            <Rich
              text={t("m01.detail.deleteImageWarning")}
              values={{ trash: <code>.trash</code> }}
            />
          </p>
          {actionError && <p className="m1-alert-subtext">{actionError}</p>}
        </div>
      </Alert>
    </div>
  );
};

/** Tooltip saying how an image's GSD was estimated. */
function gsdSourceLabel(source: string | null | undefined, t: TFunction): string {
  switch (source) {
    case "focal_35mm":
      return t("m01.detail.gsdSource.focal35mm");
    case "hfov_assumed":
      return t("m01.detail.gsdSource.hfovAssumed");
    case "gps_altitude_msl":
      return t("m01.detail.gsdSource.gpsAltitudeMsl");
    default:
      return "";
  }
}
