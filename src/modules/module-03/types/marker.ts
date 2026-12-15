export interface DroneImageMetadata {
  image_id: string;
  /** Source photo session ID from Module 1 (optional for standalone entries). */
  session_id?: string | null;
  file_name: string;
  latitude: number;
  longitude: number;
  altitude_agl: number;
  /** Camera heading, degrees clockwise from north; null when the photo records none. */
  heading_deg: number | null;
  thumbnail_url: string;
  /** Library path — lets the popup and gallery lazily fetch a thumbnail via `thumbnail_image`. */
  file_path?: string;
  /** Recorded file size, part of the thumbnail cache identity. */
  file_size?: number | null;
  /** Pixel dimensions — used for the footprint aspect ratio. */
  width?: number | null;
  height?: number | null;
  /** Ground sample distance (m/px) from Module 1; null when unknown. */
  gsd_m?: number | null;
  /** How Module 1 estimated `gsd_m` ("focal_35mm" | "hfov_assumed" | "gps_altitude_msl" | "unavailable"). */
  gsd_source?: string | null;
  /**
   * North-up footprint `[min_lon, min_lat, max_lon, max_lat]` computed by the
   * backend (`aap_geo::photo_bounds`); null when it has no position or scale.
   */
  footprint_bounds?: readonly [number, number, number, number] | null;
}
