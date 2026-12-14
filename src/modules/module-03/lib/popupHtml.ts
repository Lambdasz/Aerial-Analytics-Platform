import type { AoiFeature } from "../types/aoi";
import type { AnnotationFeature } from "../types/layer";
import type { StoredImageMetadata } from "../types/storage";
import { escapeHtml, isValidHexColor } from "./fieldValidation";
import { resolveOrthoDisplayUrl } from "./leaflet/spatialLayerBuilder";
import { getLocale, INTL_TAG, translate } from "../../../lib/i18n";

/**
 * Shared card container wrapper for all Leaflet popup variants in Module 03.
 * Follows the Modern Soft Card design system (iOS 18 / Apple HIG Minimalist).
 */
export function wrapPopupCard(
  contentHtml: string,
  options: { minWidth?: number; maxWidth?: number } = {},
): string {
  const minWidth = options.minWidth ?? 280;
  const maxWidth = options.maxWidth ?? 330;
  return `
    <div style="
      background: #ffffff;
      border-radius: 16px;
      padding: 16px 18px;
      min-width: ${minWidth}px;
      max-width: ${maxWidth}px;
      box-shadow: 0 4px 20px -2px rgba(0, 0, 0, 0.08), 0 1px 4px rgba(0, 0, 0, 0.03);
      font-family: var(--font-sf-pro-text, -apple-system, BlinkMacSystemFont, sans-serif);
      border: none;
    ">
      ${contentHtml}
    </div>
  `;
}

/**
 * Helper to render the popup header row with a pill badge and right-side status indicator / tag.
 */
export function renderPopupHeader(
  badgeText: string,
  dotColor: string,
  rightElementHtml: string = "",
): string {
  return `
    <div style="display: flex; align-items: center; justify-content: space-between; gap: 8px; margin-bottom: 8px; padding-right: 22px;">
      <span style="display: inline-flex; align-items: center; gap: 5px; background: #f1f5f9; color: #475569; font-size: 10px; font-weight: 600; padding: 3px 9px; border-radius: 999px; text-transform: uppercase; letter-spacing: 0.5px; white-space: nowrap; flex-shrink: 0;">
        <span style="width: 6px; height: 6px; border-radius: 50%; background: ${dotColor}; flex-shrink: 0;"></span>
        ${badgeText}
      </span>
      ${rightElementHtml}
    </div>
  `;
}

/**
 * Helper to render the main title and an optional subtitle (such as an ID or unique code).
 */
export function renderPopupTitle(titleHtml: string, subtitleHtml: string = ""): string {
  const marginBottom = subtitleHtml ? "4px" : "10px";
  return `
    <div style="font-size: 15px; font-weight: 700; color: #0f172a; margin-bottom: ${marginBottom}; letter-spacing: -0.2px; line-height: 1.35; word-break: break-word;">
      ${titleHtml}
    </div>
    ${subtitleHtml}
  `;
}

/**
 * Helper for a subtle horizontal divider between sections inside a popup.
 */
export function renderPopupDivider(marginBottom: number = 8): string {
  return `<div style="margin-bottom: ${marginBottom}px; border-bottom: 1px solid #f1f5f9;"></div>`;
}

/**
 * Helper to render a two-column attribute table.
 */
export function renderPopupTable(rowsHtml: string): string {
  return `
    <table style="width: 100%; border-collapse: collapse; font-size: 12px;">
      <tbody>
        ${rowsHtml}
      </tbody>
    </table>
  `;
}

/**
 * Helper to render a single attribute table row (label + value).
 */
export function renderPopupTableRow(
  label: string,
  valueHtml: string,
  isLast: boolean = false,
  fontMonospace: boolean = false,
): string {
  const borderBottom = isLast ? "" : "border-bottom: 1px solid #f1f5f9;";
  const monoStyle = fontMonospace ? "font-family: monospace;" : "";
  return `
    <tr style="${borderBottom}">
      <td style="color: #64748b; font-weight: 500; padding: 6px 0; font-size: 12px;">${label}</td>
      <td style="color: #0f172a; font-weight: 600; text-align: right; padding: 6px 0; font-size: 12px; ${monoStyle}">${valueHtml}</td>
    </tr>
  `;
}

export interface SpatialResultMiniPopupBounds {
  minLon: number;
  minLat: number;
  maxLon: number;
  maxLat: number;
}

export interface SpatialResultMiniPopupParams {
  layerId: string;
  layerName: string;
  geomType: "Polygon" | "Point" | "Line" | "ImageOverlay";
  displayColor?: string;
  featureIndex: number;
  featureCount: number;
  featureLabel?: string | null;
  aoiName?: string | null;
  center?: [number, number] | null;
  bounds?: SpatialResultMiniPopupBounds | null;
  executionId?: string | null;
}

function getMiniPopupGeomLabel(geomType: SpatialResultMiniPopupParams["geomType"]): string {
  if (geomType === "Point") return translate("m03.geom.point");
  if (geomType === "Line") return translate("m03.geom.line");
  if (geomType === "ImageOverlay") return translate("m03.sp.detail.geomOverlay");
  return translate("m03.geom.polygon");
}

function renderSpatialRefRow(label: string, value: string): string {
  return `
    <div style="display: flex; justify-content: space-between; align-items: baseline; gap: 10px; line-height: 1.4;">
      <span style="color: #64748b; white-space: nowrap; flex-shrink: 0;">${escapeHtml(label)}</span>
      <span style="font-family: monospace; color: #0f172a; text-align: right; word-break: break-all;">${escapeHtml(value)}</span>
    </div>
  `;
}

/**
 * Builds a compact mini-popup when clicking a Spatial Result on the Leaflet map:
 * displays the geometry type badge, layer name, feature/cell label (when multi-feature),
 * a compact Spatial Reference block (Center, WGS84 Bounds, Layer ID, Execution ID),
 * and a Detail button that opens `SpResultDetailModal` on that feature.
 */
export function buildSpatialResultMiniPopupHtml(params: SpatialResultMiniPopupParams): string {
  const safeColor =
    params.displayColor && isValidHexColor(params.displayColor) ? params.displayColor : "#22c55e";
  const safeLayerId = escapeHtml(params.layerId);
  const safeLayerName = escapeHtml(params.layerName || params.layerId);
  const safeGeomLabel = escapeHtml(getMiniPopupGeomLabel(params.geomType));
  const safeFeatureIndex = Math.max(0, Math.trunc(params.featureIndex));

  const subParts = [
    params.featureCount > 1 && params.featureLabel ? params.featureLabel.trim() : null,
    params.aoiName && params.aoiName.trim()
      ? translate("m03.sp.aoiBadge", { name: params.aoiName.trim() })
      : null,
  ].filter((part): part is string => Boolean(part));

  const subtitleHtml =
    subParts.length > 0
      ? `<div style="font-size: 11px; color: #64748b; margin-top: 2px; line-height: 1.35; word-break: break-word;">${subParts.map(escapeHtml).join(" · ")}</div>`
      : "";

  const trimmedExecId = params.executionId?.trim() || null;
  const spatialRefRows = [
    params.center
      ? renderSpatialRefRow(
          translate("m03.sp.detail.centerCoords"),
          `${params.center[0].toFixed(6)}, ${params.center[1].toFixed(6)}`,
        )
      : null,
    params.bounds
      ? renderSpatialRefRow(
          translate("m03.sp.detail.bboxCoords"),
          `[${params.bounds.minLon.toFixed(5)}, ${params.bounds.minLat.toFixed(5)}, ${params.bounds.maxLon.toFixed(5)}, ${params.bounds.maxLat.toFixed(5)}]`,
        )
      : null,
    renderSpatialRefRow(translate("m03.sp.info.layerId"), params.layerId),
    trimmedExecId
      ? renderSpatialRefRow(translate("m03.sp.detail.executionId"), trimmedExecId)
      : null,
  ]
    .filter((row): row is string => Boolean(row))
    .join("");

  const spatialRefSection = `
    <div style="
      margin-top: 10px;
      background: #f8fafc;
      border: 1px solid #e2e8f0;
      border-radius: 10px;
      padding: 8px 10px;
      display: flex;
      flex-direction: column;
      gap: 4px;
      font-size: 10.5px;
    ">
      <div style="font-weight: 700; color: #334155; text-transform: uppercase; letter-spacing: 0.4px; font-size: 9.5px; margin-bottom: 1px;">
        ${escapeHtml(translate("m03.sp.detail.spatialInfo"))}
      </div>
      ${spatialRefRows}
    </div>
  `;

  const header = renderPopupHeader(safeGeomLabel, safeColor);
  const detailBtnLabel = escapeHtml(translate("m03.sp.detailBtn"));

  const body = `
    ${header}
    <div style="font-size: 13px; font-weight: 700; color: #0f172a; line-height: 1.35; word-break: break-word;">
      ${safeLayerName}
    </div>
    ${subtitleHtml}
    ${spatialRefSection}
    <div style="margin-top: 10px; padding-top: 10px; border-top: 1px solid #f1f5f9; display: flex; justify-content: flex-end;">
      <button
        type="button"
        data-action="open-sp-result-detail"
        data-layer-id="${safeLayerId}"
        data-feature-index="${safeFeatureIndex}"
        style="
          display: inline-flex;
          align-items: center;
          justify-content: center;
          gap: 5px;
          background: #0f172a;
          color: #ffffff;
          border: none;
          padding: 5px 12px;
          border-radius: 999px;
          font-size: 11px;
          font-weight: 600;
          cursor: pointer;
          pointer-events: auto !important;
          user-select: none;
        "
      >
        <span style="pointer-events: none;">${detailBtnLabel}</span>
      </button>
    </div>
  `;

  return wrapPopupCard(body, { minWidth: 270, maxWidth: 330 });
}

/**
 * Builds an HTML markup string for an Area of Interest (AOI) popup.
 *
 * Uses a blue visual accent (Apple Blue) and an AREA OF INTEREST (AOI) badge
 * so it is clearly distinguished visually from spatial analytics result popups.
 */
export function buildAoiPopupHtml(aoi: AoiFeature): string {
  const { aoi_id, name, calculated_area_sq_m, perimeter_m, created_at, aoi_type, tpe } =
    aoi.properties;

  const typeName = aoi_type || tpe || translate("m03.ctx.general");
  const areaFormatted = calculated_area_sq_m.toLocaleString(INTL_TAG[getLocale()], {
    minimumFractionDigits: 2,
    maximumFractionDigits: 2,
  });
  const perimeterFormatted = perimeter_m.toLocaleString(INTL_TAG[getLocale()], {
    minimumFractionDigits: 2,
    maximumFractionDigits: 2,
  });

  const haFormatted =
    calculated_area_sq_m >= 1000
      ? ` <span style="font-size: 11px; color: #64748b; font-weight: 400;">(${(calculated_area_sq_m / 10000).toFixed(4)} ha)</span>`
      : "";

  let dateFormatted = created_at;
  try {
    const d = new Date(created_at);
    if (!isNaN(d.getTime())) {
      dateFormatted = d.toLocaleString(INTL_TAG[getLocale()], {
        year: "numeric",
        month: "short",
        day: "numeric",
        hour: "2-digit",
        minute: "2-digit",
      });
    }
  } catch {
    // fallback
  }

  const safeDateFormatted = escapeHtml(dateFormatted);
  const safeName = escapeHtml(name);
  const safeAoiId = escapeHtml(aoi_id);
  const safeTypeName = escapeHtml(typeName);

  const header = renderPopupHeader(
    escapeHtml(translate("m03.aoi.title")),
    "#0f172a",
    `<span style="background: #f1f5f9; color: #475569; font-size: 10px; font-weight: 600; padding: 2px 8px; border-radius: 6px;">${safeTypeName}</span>`,
  );
  const title = renderPopupTitle(
    safeName,
    `<div style="font-size: 11px; color: #94a3b8; font-family: monospace; margin-bottom: 12px;">${safeAoiId}</div>`,
  );
  const divider = renderPopupDivider(10);
  const rows = `
    ${renderPopupTableRow(escapeHtml(translate("m03.measure.area")), `${areaFormatted} m²${haFormatted}`)}
    ${renderPopupTableRow(escapeHtml(translate("m03.measure.perimeter")), `${perimeterFormatted} m`)}
    ${renderPopupTableRow(escapeHtml(translate("m03.pop.saved")), safeDateFormatted, true)}
  `;
  const table = renderPopupTable(rows);

  return wrapPopupCard(`${header}${title}${divider}${table}`, {
    minWidth: 280,
    maxWidth: 330,
  });
}

/**
 * Builds an HTML markup string for a Spatial Annotation popup.
 *
 * Uses an amber/orange visual accent and a SPATIAL ANNOTATION badge
 * consistent with the Apple card style of AOI and Spatial Analysis Result popups.
 */
export function buildAnnotationPopupHtml(annotation: AnnotationFeature): string {
  const geomType = annotation.geometry.type;
  const geomLabel = escapeHtml(
    translate(
      geomType === "Point"
        ? "m03.geom.point"
        : geomType === "Polygon"
          ? "m03.geom.polygon"
          : "m03.geom.line",
    ),
  );

  let detailRows = "";

  if (geomType === "Point") {
    const [lon, lat] = annotation.geometry.coordinates;
    const latStr = typeof lat === "number" ? lat.toFixed(6) : String(lat);
    const lonStr = typeof lon === "number" ? lon.toFixed(6) : String(lon);
    detailRows = `
      ${renderPopupTableRow("Latitude", latStr, false, true)}
      ${renderPopupTableRow("Longitude", lonStr, false, true)}
    `;
  } else if (geomType === "LineString") {
    const coords = annotation.geometry.coordinates;
    const lengthMeters = annotation.calculated_length_m ?? 0;
    const lengthStr =
      lengthMeters >= 1000
        ? `${(lengthMeters / 1000).toFixed(2)} km`
        : `${lengthMeters.toLocaleString(INTL_TAG[getLocale()], { maximumFractionDigits: 1 })} m`;
    detailRows = `
      ${renderPopupTableRow(
        escapeHtml(translate("m03.pop.pointCount")),
        escapeHtml(translate("m03.ann.points", { count: coords.length })),
      )}
      ${renderPopupTableRow(escapeHtml(translate("m03.pop.lineLength")), lengthStr, false, true)}
    `;
  } else if (geomType === "Polygon") {
    const ring = (annotation.geometry.coordinates[0] || []) as [number, number][];
    const areaSqm = annotation.calculated_area_sq_m ?? 0;
    const areaStr =
      areaSqm >= 10000
        ? `${(areaSqm / 10000).toFixed(2)} ha`
        : `${areaSqm.toLocaleString(INTL_TAG[getLocale()], { maximumFractionDigits: 1 })} m²`;
    detailRows = `
      ${renderPopupTableRow(
        escapeHtml(translate("m03.pop.cornerCount")),
        escapeHtml(translate("m03.ann.points", { count: ring.length })),
      )}
      ${renderPopupTableRow(escapeHtml(translate("m03.pop.estArea")), areaStr, false, true)}
    `;
  }

  let dateFormatted = annotation.created_at;
  try {
    const d = new Date(annotation.created_at);
    if (!isNaN(d.getTime())) {
      dateFormatted = d.toLocaleString(INTL_TAG[getLocale()], {
        year: "numeric",
        month: "short",
        day: "numeric",
        hour: "2-digit",
        minute: "2-digit",
      });
    }
  } catch {
    // fallback
  }

  const safeDateFormatted = escapeHtml(dateFormatted);
  const safeId = escapeHtml(annotation.id || annotation.annotation_id || "");
  const safeText = escapeHtml(annotation.text || translate("m03.pop.noDescription"));

  const header = renderPopupHeader(
    escapeHtml(translate("m03.ann.title")),
    "#0f172a",
    `<span style="background: #f1f5f9; color: #475569; font-size: 10px; font-weight: 600; padding: 2px 8px; border-radius: 6px;">${geomLabel}</span>`,
  );
  const title = renderPopupTitle(
    safeText,
    `<div style="font-size: 11px; color: #94a3b8; font-family: monospace; margin-bottom: 12px;">${safeId}</div>`,
  );
  const divider = renderPopupDivider(10);
  const rows = `
    ${detailRows}
    ${renderPopupTableRow(escapeHtml(translate("m03.pop.created")), safeDateFormatted, true)}
  `;
  const table = renderPopupTable(rows);

  return wrapPopupCard(`${header}${title}${divider}${table}`, {
    minWidth: 280,
    maxWidth: 320,
  });
}

/**
 * Builds an Apple-style HTML markup string for a drone orthomosaic imagery popup.
 *
 * Supports ON / OFF toggle state (Memory Saver Mode / Hover Outline).
 */
export function buildOrthoPopupHtml(img: StoredImageMetadata, isEnabled: boolean): string {
  const imgKey = img.id || img.filename;
  const safeFilename = escapeHtml(img.filename || translate("m03.pop.orthoImage"));
  const dimensionsText = img.dimensions ? `${img.dimensions[0]} × ${img.dimensions[1]} px` : "-";
  const formatText = img.format
    ? String(img.format).toUpperCase()
    : (img.extension || "JPG").toUpperCase();

  const sizeText =
    img.size_bytes >= 1024 * 1024
      ? `${(img.size_bytes / (1024 * 1024)).toFixed(2)} MB`
      : `${(img.size_bytes / 1024).toFixed(0)} KB`;

  const displayUrl = resolveOrthoDisplayUrl(img);
  const imageSection = displayUrl
    ? `
      <div style="
        position: relative;
        margin-bottom: 12px;
        border-radius: 12px;
        overflow: hidden;
        background: #0f172a;
        box-shadow: 0 4px 12px rgba(0, 0, 0, 0.1);
        border: 1px solid rgba(0, 0, 0, 0.08);
      ">
        <img
          src="${escapeHtml(displayUrl)}"
          alt="${safeFilename}"
          style="
            width: 100%;
            height: 130px;
            object-fit: cover;
            display: block;
          "
          onerror="this.onerror=null;this.parentElement.style.display='none';"
        />
        <div style="
          position: absolute;
          bottom: 6px;
          right: 6px;
          background: rgba(15, 23, 42, 0.75);
          backdrop-filter: blur(4px);
          color: #ffffff;
          font-size: 9px;
          font-weight: 600;
          padding: 2px 7px;
          border-radius: 4px;
          text-transform: uppercase;
          letter-spacing: 0.5px;
        ">
          ${formatText}
        </div>
      </div>
    `
    : "";

  const header = renderPopupHeader(
    escapeHtml(translate("m03.pop.orthoDrone")),
    isEnabled ? "#0f172a" : "#94a3b8",
    `<span style="background: #f1f5f9; color: #475569; font-size: 10px; font-weight: 600; padding: 2px 8px; border-radius: 6px;">${escapeHtml(
      isEnabled ? translate("m03.pop.on") : translate("m03.pop.off"),
    )}</span>`,
  );
  const title = renderPopupTitle(safeFilename);
  const rows = `
    ${renderPopupTableRow(escapeHtml(translate("m03.pop.imageSize")), dimensionsText)}
    ${renderPopupTableRow(escapeHtml(translate("m03.pop.fileFormat")), `${formatText} (${sizeText})`)}
    ${renderPopupTableRow(
      escapeHtml(translate("m03.pop.memoryStatus")),
      escapeHtml(isEnabled ? translate("m03.pop.loaded") : translate("m03.pop.saver")),
      true,
    )}
  `;
  const table = renderPopupTable(rows);

  const resolutionWarning =
    img.display_dimensions && Math.max(img.display_dimensions[0], img.display_dimensions[1]) < 2048
      ? `
        <div style="margin-top: 10px; font-size: 11px; color: #b45309; background: #fffbeb; border: 1px solid #fef3c7; padding: 6px 10px; border-radius: 8px; line-height: 1.4;">
          ⚠️ <strong>${escapeHtml(translate("m03.pop.lowResTitle"))}</strong><br/>
          ${escapeHtml(translate("m03.pop.lowResBody", { w: img.display_dimensions[0], h: img.display_dimensions[1] }))}
        </div>
      `
      : "";

  const toggleControl = `
    <div style="margin-top: 14px; padding-top: 12px; border-top: 1px solid #f1f5f9; display: flex; align-items: center; justify-content: space-between; gap: 8px;">
      <div style="display: flex; flex-direction: column;">
        <span style="font-size: 12px; font-weight: 700; color: #0f172a;">${escapeHtml(translate("m03.pop.showImage"))}</span>
        <span style="font-size: 10px; color: #64748b;">
          ${escapeHtml(isEnabled ? translate("m03.pop.turnOff") : translate("m03.pop.turnOn"))}
        </span>
      </div>
      <button
        type="button"
        data-action="toggle-ortho"
        data-id="${escapeHtml(imgKey)}"
        style="
          display: inline-flex;
          align-items: center;
          justify-content: center;
          background: ${isEnabled ? "#0f172a" : "#f1f5f9"};
          color: ${isEnabled ? "#ffffff" : "#64748b"};
          border: none;
          padding: 5px 14px;
          border-radius: 999px;
          font-size: 11px;
          font-weight: 600;
          cursor: pointer;
          pointer-events: auto !important;
          user-select: none;
          box-shadow: none;
          transition: all 0.2s cubic-bezier(0.4, 0, 0.2, 1);
        "
      >
        <span style="pointer-events: none;">${isEnabled ? "ON" : "OFF"}</span>
      </button>
    </div>
  `;

  const memoryModeNote = !isEnabled
    ? `
      <div style="margin-top: 10px; font-size: 11px; color: #475569; background: #f8fafc; padding: 8px 12px; border-radius: 10px; line-height: 1.4;">
        💡 <strong>${escapeHtml(translate("m03.pop.saverTitle"))}</strong><br/>
        ${escapeHtml(translate("m03.pop.saverBody"))}
      </div>
    `
    : "";

  return wrapPopupCard(
    `${header}${title}${imageSection}${table}${resolutionWarning}${toggleControl}${memoryModeNote}`,
    { minWidth: 280, maxWidth: 330 },
  );
}
