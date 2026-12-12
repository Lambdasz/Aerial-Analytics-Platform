import { invoke } from "@tauri-apps/api/core";

/** A stored drone metadata recipe (`drone_profile` row). */
export interface DroneProfile {
  id: string;
  make: string;
  model: string;
  firmware: string | null;
  /** Canonical `aap-drone-recipe/v1` YAML. */
  recipeYaml: string;
  source: "user" | "community";
  createdAt: string;
  updatedAt: string;
}

/** Stable codes a refused recipe is reported with (`CommandError.code`). */
export type RecipeErrorCode =
  | "INVALID_YAML"
  | "INVALID_RECIPE"
  | "UNSUPPORTED_SCHEMA"
  | "MISSING_IDENTITY"
  | "EMPTY_RECIPE"
  | "TOO_MANY_STEPS"
  | "INVALID_VALUE"
  | "SAME_FIELD";

/** Every EXIF/XMP tag of an image, keyed `EXIF:<Tag>` or `XMP:<prefix>:<Name>`. GPS included. */
export type RawTags = Record<string, string>;

export function listDroneProfiles() {
  return invoke<DroneProfile[]>("list_drone_profiles");
}

/** Validates and stores a recipe; rejects with a `RecipeErrorCode` when refused. */
export function saveDroneProfile(recipeYaml: string) {
  return invoke<DroneProfile>("save_drone_profile", { recipeYaml });
}

export function deleteDroneProfile(id: string) {
  return invoke<boolean>("delete_drone_profile", { id });
}

export function getImageRawTags(imageId: string) {
  return invoke<RawTags>("get_image_raw_tags", { imageId });
}

export type CheckStatus = "pass" | "skipped" | "warn" | "fail";
export type CheckCode =
  | "MATCHING_IMAGES"
  | "REQUIRED_FIELDS"
  | "HEADING_VS_TRACK"
  | "GSD_RANGE"
  | "FOOTPRINT_OVERLAP"
  | "STEP_NOTES";
export type RecipeNoteCode =
  "TAG_NOT_FOUND" | "TAG_NOT_NUMERIC" | "FIELD_EMPTY" | "VALUE_OUT_OF_RANGE";

export interface RecipeCheck {
  code: CheckCode;
  status: CheckStatus;
  /** Degrees, cm/px or a 0–1 fraction, depending on the check. */
  value: number | null;
  count: number;
  total: number;
  /** English explanation, also used in LLM feedback. */
  message: string;
}

export interface NoteCount {
  step: number;
  code: RecipeNoteCode;
  detail: string;
  images: number;
}

export interface Footprint {
  widthM: number;
  heightM: number;
  headingDeg: number;
}

export interface FootprintPair {
  x: number;
  y: number;
  before: Footprint | null;
  after: Footprint | null;
}

export interface ValidationStats {
  images: number;
  headingTrackMedianDeg: number | null;
  gsdMedianCm: number | null;
  overlapMedian: number | null;
}

export interface RecipePreview {
  recipeYaml: string;
  status: CheckStatus;
  matchedImages: number;
  sampledImages: number;
  checks: RecipeCheck[];
  notes: NoteCount[];
  footprints: FootprintPair[];
  stats: ValidationStats;
}

export interface SessionDrone {
  make: string;
  model: string;
  imageCount: number;
  missingHeading: number;
  missingRelativeAltitude: number;
  missingGsd: number;
  profile: DroneProfile | null;
}

export interface ApplyProfilesReport {
  updated: number;
  unreadable: number;
  unmatched: number;
}

export type ContributorKind = "anonymous" | "name" | "pseudonym";

export interface ContributionRequest {
  sessionId: string;
  profileId: string;
  contributorKind: ContributorKind;
  contributorName: string | null;
  stats: ValidationStats;
}

export interface ContributionPreview {
  payloadYaml: string;
  credit: string | null;
}

export interface DroneContribution {
  id: string;
  profileId: string;
  payloadYaml: string;
  contributorKind: ContributorKind;
  contributorName: string | null;
  status: string;
  createdAt: string;
}

export interface FeedbackProblem {
  code: string;
  message: string;
}

export function listSessionDrones(sessionId: string) {
  return invoke<SessionDrone[]>("list_session_drones", { sessionId });
}

/** YAML request for an external LLM; position, serial and owner values are redacted. */
export function buildDronePrompt(sessionId: string, make: string, model: string) {
  return invoke<string>("build_drone_prompt", { sessionId, make, model });
}

export function buildDroneFeedback(problems: FeedbackProblem[], previousRecipe: string) {
  return invoke<string>("build_drone_feedback", { problems, previousRecipe });
}

export function previewDroneRecipe(sessionId: string, recipeYaml: string) {
  return invoke<RecipePreview>("preview_drone_recipe", { sessionId, recipeYaml });
}

export function applyDroneProfilesToSession(sessionId: string) {
  return invoke<ApplyProfilesReport>("apply_drone_profiles_to_session", { sessionId });
}

export function buildDroneContribution(request: ContributionRequest) {
  return invoke<ContributionPreview>("build_drone_contribution", { request });
}

export function queueDroneContribution(request: ContributionRequest, status: CheckStatus) {
  return invoke<DroneContribution>("queue_drone_contribution", { request, status });
}

export function listDroneContributions() {
  return invoke<DroneContribution[]>("list_drone_contributions");
}

export function deleteDroneContribution(id: string) {
  return invoke<boolean>("delete_drone_contribution", { id });
}
