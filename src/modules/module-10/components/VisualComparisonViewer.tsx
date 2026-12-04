import { useState } from "react";
import { Button, ButtonGroup, Intent, Spinner, Tag } from "@blueprintjs/core";

import { useAerialFrameUrl } from "../hooks/useAerialFrameUrl";
import type { ImageObservation } from "../types/temporal";
import { fileName, formatCaptureMeta, formatDateLabel } from "../utils/formatters";

export function VisualComparisonViewer({
  before,
  after,
  beforeCoveragePercent,
  afterCoveragePercent,
}: {
  before: ImageObservation;
  after: ImageObservation;
  beforeCoveragePercent: number;
  afterCoveragePercent: number;
}) {
  const [mode, setMode] = useState<"split" | "side">("split");
  const [splitPercent, setSplitPercent] = useState(50);
  const beforeFrame = useAerialFrameUrl(before.filePath);
  const afterFrame = useAerialFrameUrl(after.filePath);

  return (
    <div className="m10-viewer">
      <div className="m10-viewer__toolbar">
        <div>
          <h3 className="m10-section-title">Before &amp; After Visual Inspection</h3>
          <p className="m10-section-subtitle">
            Compare representative aerial frames from the selected baseline and target periods.
          </p>
        </div>
        <ButtonGroup minimal className="m10-viewer__mode-group">
          <Button
            small
            active={mode === "split"}
            icon="comparison"
            text="Split Slider"
            onClick={() => setMode("split")}
          />
          <Button
            small
            active={mode === "side"}
            icon="column-layout"
            text="Side by Side"
            onClick={() => setMode("side")}
          />
        </ButtonGroup>
      </div>

      {mode === "split" ? (
        <div className="m10-split-stage">
          <div className="m10-split-canvas">
            <div className="m10-split-layer">
              {afterFrame.url ? (
                <img
                  src={afterFrame.url}
                  alt="Target period aerial capture"
                  className="m10-split-img"
                />
              ) : afterFrame.failed ? (
                <div className="m10-frame-placeholder">Target preview unavailable</div>
              ) : (
                <div className="m10-frame-placeholder">
                  <Spinner size={22} />
                </div>
              )}
            </div>

            <div
              className="m10-split-layer m10-split-layer--before"
              style={{ clipPath: `inset(0 ${100 - splitPercent}% 0 0)` }}
            >
              {beforeFrame.url ? (
                <img
                  src={beforeFrame.url}
                  alt="Baseline period aerial capture"
                  className="m10-split-img"
                />
              ) : beforeFrame.failed ? (
                <div className="m10-frame-placeholder">Baseline preview unavailable</div>
              ) : (
                <div className="m10-frame-placeholder">
                  <Spinner size={22} />
                </div>
              )}
            </div>

            <div className="m10-split-divider" style={{ left: `${splitPercent}%` }} />

            <span className="m10-split-pill m10-split-pill--before">
              Before · {formatDateLabel(before.capturedAt)} ({beforeCoveragePercent.toFixed(1)}%)
            </span>
            <span className="m10-split-pill m10-split-pill--after">
              After · {formatDateLabel(after.capturedAt)} ({afterCoveragePercent.toFixed(1)}%)
            </span>
          </div>

          <div className="m10-split-slider-row">
            <span className="m10-split-slider-label">Before</span>
            <input
              type="range"
              aria-label="Before and After split position"
              min={0}
              max={100}
              value={splitPercent}
              onChange={(event) => setSplitPercent(Number(event.currentTarget.value))}
              className="m10-split-range"
            />
            <span className="m10-split-slider-label">After</span>
          </div>
        </div>
      ) : (
        <div className="m10-side-grid">
          {[
            {
              tag: "Before (Baseline)",
              obs: before,
              frame: beforeFrame,
              coverage: beforeCoveragePercent,
              alt: "Baseline period aerial capture",
            },
            {
              tag: "After (Target)",
              obs: after,
              frame: afterFrame,
              coverage: afterCoveragePercent,
              alt: "Target period aerial capture",
            },
          ].map((item) => (
            <figure key={item.tag} className="m10-frame-card">
              <div className="m10-frame-card__head">
                <span className="m10-frame-card__role">{item.tag}</span>
                <Tag minimal round intent={Intent.PRIMARY}>
                  {item.coverage.toFixed(1)}% canopy
                </Tag>
              </div>
              <div className="m10-frame-card__viewport">
                {item.frame.url ? (
                  <img src={item.frame.url} alt={item.alt} className="m10-frame-card__img" />
                ) : item.frame.failed ? (
                  <span className="m10-frame-placeholder">Preview unavailable</span>
                ) : (
                  <Spinner size={20} />
                )}
              </div>
              <figcaption className="m10-frame-card__caption">
                <strong>{formatDateLabel(item.obs.capturedAt)}</strong> ·{" "}
                <span title={item.obs.filePath}>{fileName(item.obs.filePath)}</span>
                <div className="m10-frame-card__meta">{formatCaptureMeta(item.obs)}</div>
              </figcaption>
            </figure>
          ))}
        </div>
      )}

      {mode === "split" && (
        <div className="m10-meta-strip">
          <div className="m10-meta-strip__item">
            <span className="m10-meta-strip__label">Baseline Frame</span>
            <strong title={before.filePath}>{fileName(before.filePath)}</strong>
            <span>{formatCaptureMeta(before)}</span>
          </div>
          <div className="m10-meta-strip__item">
            <span className="m10-meta-strip__label">Target Frame</span>
            <strong title={after.filePath}>{fileName(after.filePath)}</strong>
            <span>{formatCaptureMeta(after)}</span>
          </div>
        </div>
      )}
    </div>
  );
}
