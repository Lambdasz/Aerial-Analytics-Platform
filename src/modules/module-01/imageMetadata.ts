import type { TFunction } from "../../lib/i18n";
import type { StoredImage } from "./sessionCommands";

/**
 * Mirrors `src-tauri/src/models/image.rs`'s `ImageMetadata` struct. Every field is optional because
 * EXIF/XMP tags are frequently absent depending on camera/drone make and shooting conditions.
 */
export interface ImageMetadata {
  // Geolocation
  gpsLatitude?: number | null;
  gpsLongitude?: number | null;
  gpsAltitudeM?: number | null;
  absoluteAltitudeM?: number | null;

  // Timestamp
  dateTimeOriginal?: string | null;

  // Dimensions
  width?: number | null;
  height?: number | null;

  // Imagery / exposure
  format?: "Jpeg" | "Dng" | null;
  make?: string | null;
  cameraModelName?: string | null;
  exposureTimeS?: number | null;
  fNumber?: number | null;
  iso?: number | null;
  focalLengthMm?: number | null;
  focalLength35mm?: number | null;
  flash?: number | string | null;
  whiteBalance?: number | string | null;
  meteringMode?: number | string | null;
  exposureMode?: number | string | null;
  digitalZoomRatio?: number | null;
  colorSpace?: number | string | null;
  orientation?: number | string | null;

  // Flight telemetry (XMP DJI)
  relativeAltitudeM?: number | null;
  gimbalRollDegree?: number | null;
  gimbalYawDegree?: number | null;
  gimbalPitchDegree?: number | null;
  flightRollDegree?: number | null;
  flightYawDegree?: number | null;
  flightPitchDegree?: number | null;
  flightXSpeed?: number | null;
  flightYSpeed?: number | null;
  flightZSpeed?: number | null;
}

/** Mirrors the Rust `REQUIRED_METADATA_FIELDS` constant. */
export const REQUIRED_METADATA_FIELDS: (keyof ImageMetadata)[] = [
  "gpsLatitude",
  "gpsLongitude",
  "gpsAltitudeM",
  "dateTimeOriginal",
  "width",
  "height",
];

const DJI_TELEMETRY_FIELDS: (keyof ImageMetadata)[] = [
  "relativeAltitudeM",
  "gimbalRollDegree",
  "gimbalYawDegree",
  "gimbalPitchDegree",
  "flightRollDegree",
  "flightYawDegree",
  "flightPitchDegree",
  "flightXSpeed",
  "flightYSpeed",
  "flightZSpeed",
];

export function hasAnyDjiTelemetry(meta: ImageMetadata): boolean {
  return DJI_TELEMETRY_FIELDS.some((field) => meta[field] !== null && meta[field] !== undefined);
}

/** Every tracked field, in display order. Labels come from `m01.meta.field.<name>`. */
const TRACKED_FIELD_FLAGS: Record<keyof ImageMetadata, true> = {
  gpsLatitude: true,
  gpsLongitude: true,
  gpsAltitudeM: true,
  absoluteAltitudeM: true,
  dateTimeOriginal: true,
  width: true,
  height: true,
  format: true,
  make: true,
  cameraModelName: true,
  exposureTimeS: true,
  fNumber: true,
  iso: true,
  focalLengthMm: true,
  focalLength35mm: true,
  flash: true,
  whiteBalance: true,
  meteringMode: true,
  exposureMode: true,
  digitalZoomRatio: true,
  colorSpace: true,
  orientation: true,
  relativeAltitudeM: true,
  gimbalRollDegree: true,
  gimbalYawDegree: true,
  gimbalPitchDegree: true,
  flightRollDegree: true,
  flightYawDegree: true,
  flightPitchDegree: true,
  flightXSpeed: true,
  flightYSpeed: true,
  flightZSpeed: true,
};

/** Display label of a metadata field in the current UI language. */
export function metadataFieldLabel(field: keyof ImageMetadata, t: TFunction): string {
  return t(`m01.meta.field.${field}`);
}

const ALL_TRACKED_FIELDS: (keyof ImageMetadata)[] = Object.keys(
  TRACKED_FIELD_FLAGS,
) as (keyof ImageMetadata)[];

/** Fields the image row actually stores. Exposure and XMP are not among them. */
export const STORED_METADATA_FIELDS: (keyof ImageMetadata)[] = [
  "gpsLatitude",
  "gpsLongitude",
  "gpsAltitudeM",
  "dateTimeOriginal",
  "width",
  "height",
  "format",
  "make",
  "cameraModelName",
];

export interface MetadataCompleteness {
  present: (keyof ImageMetadata)[];
  missing: (keyof ImageMetadata)[];
  missingRequired: (keyof ImageMetadata)[];
}

/**
 * Pure, mirrors Rust's `describe_completeness`/`field_presence`.
 *
 * `fields` defaults to every tracked tag. Pass {@link STORED_METADATA_FIELDS}
 * when only the image row is available, so unstored exposure and XMP tags are
 * not counted as missing.
 */
export function describeCompleteness(
  meta: ImageMetadata,
  fields: readonly (keyof ImageMetadata)[] = ALL_TRACKED_FIELDS,
): MetadataCompleteness {
  const present: (keyof ImageMetadata)[] = [];
  const missing: (keyof ImageMetadata)[] = [];

  for (const field of fields) {
    const value = meta[field];
    if (value === null || value === undefined) {
      missing.push(field);
    } else {
      present.push(field);
    }
  }

  const missingRequired = REQUIRED_METADATA_FIELDS.filter((field) => missing.includes(field));

  return { present, missing, missingRequired };
}

/** Maps the lowercase `format` string the database stores onto the EXIF-style enum. */
export function imageFormatFromDb(format: string | null): ImageMetadata["format"] {
  if (format === "jpeg") return "Jpeg";
  if (format === "dng") return "Dng";
  return null;
}

/**
 * Builds the metadata view from the fields import persisted on the image row.
 *
 * That is the stored subset (location, capture time, dimensions, format, camera); exposure
 * and XMP flight-telemetry fields are not persisted, so they show as unavailable. Reading
 * them from the file needs `get_image_metadata`, which reads the stored path.
 */
export function metadataFromStoredImage(image: StoredImage): ImageMetadata {
  return {
    gpsLatitude: image.locationLat,
    gpsLongitude: image.locationLon,
    gpsAltitudeM: image.gpsAltitudeM,
    dateTimeOriginal: image.capturedAt,
    width: image.width,
    height: image.height,
    format: imageFormatFromDb(image.format),
    make: image.make,
    cameraModelName: image.cameraModel,
  };
}
