import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { Button, Callout, Dialog, Intent } from "@blueprintjs/core";
import { useI18n } from "../../../lib/i18n";
import { importErrorCode } from "../../../lib/imageImport";
import { fileNameOf, reportSummary, type ImportCompletion } from "../importCompletion";
import { getDuplicateMatches, type DuplicateMatch } from "../projectCommands";

export type DuplicateReview = ImportCompletion & { projectId: string };

type LookupResult = { matches: Map<string, DuplicateMatch> } | { failed: true };

function DuplicateReviewContent({
  review,
  result,
  onRetry,
  onOpenSession,
}: {
  review: DuplicateReview;
  result: LookupResult | null;
  onRetry: () => void;
  onOpenSession: (match: DuplicateMatch) => void;
}) {
  const { t } = useI18n();
  const { report, laterBatchError } = review;
  const failed = result && "failed" in result;

  return (
    <div className="m1-dialog-content m1-duplicate-review">
      <p>{reportSummary(report)}</p>
      {laterBatchError && (
        <Callout intent={Intent.WARNING} title={t("m01.dup.laterBatchFailed")}>
          {laterBatchError.sourcePath} · {laterBatchError.message}
        </Callout>
      )}
      {report.warnings.length > 0 && (
        <Callout intent={Intent.WARNING} title={t("m01.dup.warnings")}>
          <ul>
            {report.warnings.map(({ source_path, reason }, index) => (
              <li key={index}>
                {source_path} · {reason}
              </li>
            ))}
          </ul>
        </Callout>
      )}
      {report.rejected.length > 0 && (
        <Callout intent={Intent.WARNING} title={t("m01.dup.rejected")}>
          <ul>
            {report.rejected.map(({ source_path, reason }, index) => (
              <li key={index}>
                {source_path} · {importErrorCode(reason)}
              </li>
            ))}
          </ul>
        </Callout>
      )}
      {failed && (
        <Callout intent={Intent.WARNING} title={t("m01.dup.lookupFailed")}>
          <Button text={t("m01.dup.retry")} onClick={onRetry} />
        </Callout>
      )}
      {!result && <p role="status">{t("m01.dup.loading")}</p>}
      <ul className="m1-duplicate-review__list" aria-label={t("m01.dup.listLabel")}>
        {report.duplicates.map(({ source_path, existing_image_id }, index) => {
          const match =
            result && "matches" in result ? result.matches.get(existing_image_id) : null;
          return (
            <li key={index} className="m1-duplicate-review__row">
              <dl>
                <dt>{t("m01.dup.skipped")}</dt>
                <dd>
                  <strong>{fileNameOf(source_path)}</strong>
                  <span>{source_path}</span>
                </dd>
                {match && (
                  <>
                    <dt>{t("m01.dup.stored")}</dt>
                    <dd>{match.fileName}</dd>
                    <dt>{t("m01.dup.session")}</dt>
                    <dd>{match.sessionName}</dd>
                  </>
                )}
              </dl>
              {match && (
                <Button
                  text={t("m01.dup.openSession")}
                  icon="folder-open"
                  aria-label={t("m01.dup.openSessionFor", {
                    session: match.sessionName,
                    name: fileNameOf(source_path),
                  })}
                  onClick={() => onOpenSession(match)}
                />
              )}
              {result && !match && (
                <p>{failed ? t("m01.dup.matchFailed") : t("m01.dup.notFound")}</p>
              )}
            </li>
          );
        })}
      </ul>
    </div>
  );
}

export function DuplicateReviewDialog({
  review,
  onClose,
  onClosed,
  onOpenSession,
}: {
  review: DuplicateReview | null;
  onClose: () => void;
  onClosed: () => void;
  onOpenSession: (match: DuplicateMatch) => void;
}) {
  const [lookup, setLookup] = useState<{ review: DuplicateReview; result: LookupResult } | null>(
    null,
  );
  const [attempt, setAttempt] = useState(0);
  const { t } = useI18n();

  const activeReview = useRef<DuplicateReview | null>(null);
  const closeButton = useRef<HTMLButtonElement>(null);

  // Overlay2 keeps the outgoing controls mounted during the exit transition.
  useLayoutEffect(() => {
    activeReview.current = review;
    return () => {
      activeReview.current = null;
    };
  }, [review]);

  const close = () => {
    if (!review || activeReview.current !== review) return;
    activeReview.current = null;
    onClose();
  };

  useEffect(() => {
    if (!review) return;
    let active = true;
    const imageIds = [...new Set(review.report.duplicates.map((entry) => entry.existing_image_id))];
    const apply = (result: LookupResult) => {
      if (active && activeReview.current === review) setLookup({ review, result });
    };
    getDuplicateMatches(review.projectId, imageIds).then(
      (images) => apply({ matches: new Map(images.map((image) => [image.imageId, image])) }),
      () => apply({ failed: true }),
    );
    return () => {
      active = false;
    };
  }, [review, attempt]);

  return (
    <Dialog
      isOpen={review !== null}
      isCloseButtonShown={false}
      onClose={close}
      onClosed={onClosed}
      shouldReturnFocusOnClose={false}
      title={t("m01.dup.title")}
      className="m1-custom-dialog m1-duplicate-review-dialog"
      portalClassName="m1-dialog-portal"
    >
      {review && (
        <DuplicateReviewContent
          review={review}
          result={lookup?.review === review ? lookup.result : null}
          onRetry={() => {
            if (activeReview.current !== review) return;
            closeButton.current?.focus();
            setLookup(null);
            setAttempt((value) => value + 1);
          }}
          onOpenSession={(match) => {
            if (activeReview.current !== review) return;
            activeReview.current = null;
            onOpenSession(match);
          }}
        />
      )}
      <div className="m1-dialog-footer">
        <Button ref={closeButton} text={t("common.close")} onClick={close} />
      </div>
    </Dialog>
  );
}
