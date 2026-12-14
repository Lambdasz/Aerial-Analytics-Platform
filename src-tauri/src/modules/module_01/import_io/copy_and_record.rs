//! Applies one candidate or JPEG/DNG pair to the library and database.

use std::path::Path;
use std::sync::Mutex;

use rusqlite::Connection;
use uuid::Uuid;

use crate::models::image::{
    DuplicateFlag, ImageFormat, ImageMetadata, ImportCandidate, ImportError, ImportWarning,
    RejectedFile,
};
use crate::models::Image;

use super::super::drone_recipe::{apply_matching_profile, PreparedProfile};
use super::super::error::SessionError;
use super::super::flight_session::{
    image_from_metadata, insert_images_and_recalculate, ExistingContent,
};
use super::super::image_importer::{candidate_basename, classify_file};
use super::super::lock_db;
use super::super::metadata_extractor::extract_with_raw_tags;
use super::publish::{persist_pair, persist_single, remove_copy, CopiedFile};
use super::reject;

/// One copied, recorded file.
pub(super) struct ImportedFile {
    pub(super) candidate_id: String,
    pub(super) image_id: String,
    pub(super) dest: String,
    pub(super) not_analysis_ready: bool,
    pub(super) warning: Option<ImportWarning>,
}

pub(super) enum CandidateOutcome {
    Imported(ImportedFile),
    Duplicate {
        candidate_id: String,
        flag: DuplicateFlag,
    },
    Rejected {
        candidate_id: String,
        rejection: RejectedFile,
    },
}

impl CandidateOutcome {
    pub(super) fn candidate_id(&self) -> &str {
        match self {
            Self::Imported(file) => &file.candidate_id,
            Self::Duplicate { candidate_id, .. } | Self::Rejected { candidate_id, .. } => {
                candidate_id
            }
        }
    }
}

/// Per-run context for the copy-and-record helpers.
pub(super) struct ImportScope<'a> {
    db: &'a Mutex<Connection>,
    dest_dir: &'a Path,
    session_id: Uuid,
    /// Drone recipes applied to each copy's metadata.
    profiles: &'a [PreparedProfile],
}

impl<'a> ImportScope<'a> {
    pub(super) fn new(
        db: &'a Mutex<Connection>,
        dest_dir: &'a Path,
        session_id: Uuid,
        profiles: &'a [PreparedProfile],
    ) -> Self {
        Self {
            db,
            dest_dir,
            session_id,
            profiles,
        }
    }

    /// Copies and records one standalone image.
    pub(super) fn single(&self, candidate: &ImportCandidate) -> CandidateOutcome {
        self.single_with_sibling(candidate, None)
    }

    /// Copies and records `candidate`, retroactively linking it to `sibling`
    /// — an unpaired image already in this session with the matching stem,
    /// found by `image_importer::find_retroactive_sibling` because its
    /// partner was imported in an earlier, separate batch rather than
    /// alongside `candidate`. The new row carries the link from the moment
    /// it is built; `insert_images_and_recalculate` points the existing row
    /// back at it in the same transaction (see `flight_session::link_sibling`).
    pub(super) fn link_to_existing(
        &self,
        candidate: &ImportCandidate,
        sibling: Uuid,
    ) -> CandidateOutcome {
        self.single_with_sibling(candidate, Some(sibling))
    }

    /// Copies and records one image, optionally linked to `sibling` — an
    /// already-persisted row from an earlier import (see
    /// [`Self::link_to_existing`]). A linked row is always analysis-ready: a
    /// JPEG already is, and a DNG now stands in for the same effect `pair`
    /// applies to a same-batch pair.
    fn single_with_sibling(
        &self,
        candidate: &ImportCandidate,
        sibling: Option<Uuid>,
    ) -> CandidateOutcome {
        let (copy, format) = match self.copy_candidate(candidate) {
            Ok(staged) => staged,
            Err(err) => return rejected(candidate, err),
        };
        let ready = sibling.is_some() || format == ImageFormat::Jpeg;
        self.record_copy(candidate, &copy, format, sibling, ready)
    }

    fn copy_candidate(
        &self,
        candidate: &ImportCandidate,
    ) -> Result<(CopiedFile, ImageFormat), ImportError> {
        let basename = candidate_basename(candidate)?;
        let format = classify_file(candidate)?;
        let copy = persist_single(candidate, self.dest_dir, basename)?;
        Ok((copy, format))
    }

    /// Copies and records a JPEG/DNG stem pair in one insertion.
    ///
    /// The JPEG is inserted first, then the DNG, both linked through
    /// `raw_sibling_id`. If the DNG cannot be persisted, the JPEG is still
    /// imported alone (it is analysis-ready by itself); if the JPEG cannot be
    /// persisted, the DNG is imported alone as not-analysis-ready. A pair
    /// where one half turns out to be a duplicate is treated the same way:
    /// the other half is imported on its own.
    pub(super) fn pair(
        &self,
        first: &ImportCandidate,
        second: &ImportCandidate,
    ) -> Vec<CandidateOutcome> {
        let (jpeg, dng) = match classify_file(first) {
            Ok(ImageFormat::Jpeg) => (first, second),
            Ok(ImageFormat::Dng) => (second, first),
            Err(err) => {
                let first_outcome = rejected(first, err);
                let second_outcome = match classify_file(second) {
                    Ok(_) => self.single(second),
                    Err(err) => rejected(second, err),
                };
                return pair_in_request_order(first, second, first_outcome, second_outcome);
            }
        };
        // Defensive: the planner only approves JPEG/DNG candidates, but
        // pairing is name-based, so re-check the partner's classification.
        if classify_file(jpeg) != Ok(ImageFormat::Jpeg)
            || classify_file(dng) != Ok(ImageFormat::Dng)
        {
            let jpeg_outcome = match classify_file(jpeg) {
                Ok(_) => self.single(jpeg),
                Err(err) => rejected(jpeg, err),
            };
            let dng_outcome = match classify_file(dng) {
                Ok(_) => self.single(dng),
                Err(err) => rejected(dng, err),
            };
            return pair_in_request_order(first, second, jpeg_outcome, dng_outcome);
        }

        let jpeg_base = match candidate_basename(jpeg) {
            Ok(base) => base,
            Err(err) => {
                return pair_in_request_order(first, second, rejected(jpeg, err), self.single(dng));
            }
        };
        let dng_base = match candidate_basename(dng) {
            Ok(base) => base,
            Err(err) => {
                return pair_in_request_order(first, second, self.single(jpeg), rejected(dng, err));
            }
        };

        let (jpeg_copy, dng_copy) =
            match persist_pair(jpeg, dng, self.dest_dir, jpeg_base, dng_base) {
                Ok(pair) => pair,
                Err(err) => {
                    // `persist_pair` never leaves a half-persisted pair behind.
                    // If the JPEG landed, import it alone; if it did not, the DNG
                    // can still be imported alone as not-analysis-ready.
                    if let Some(copy) = err.copy {
                        return pair_in_request_order(
                            first,
                            second,
                            self.record_copy(jpeg, &copy, ImageFormat::Jpeg, None, true),
                            rejected(dng, err.error),
                        );
                    }
                    return pair_in_request_order(
                        first,
                        second,
                        rejected(jpeg, err.error),
                        self.single(dng),
                    );
                }
            };

        let jpeg_file = StagedFile {
            copy: &jpeg_copy,
            candidate: jpeg,
        };
        let dng_file = StagedFile {
            copy: &dng_copy,
            candidate: dng,
        };
        let (jpeg_outcome, dng_outcome) = self.record_pair(jpeg_file, dng_file);
        pair_in_request_order(first, second, jpeg_outcome, dng_outcome)
    }

    /// Records both staged copies in one transaction and cleans up on failure.
    fn record_pair(
        &self,
        jpeg: StagedFile<'_>,
        dng: StagedFile<'_>,
    ) -> (CandidateOutcome, CandidateOutcome) {
        let (jpeg_metadata, jpeg_warning) =
            metadata_from_copy(&jpeg.copy.dest, ImageFormat::Jpeg, self.profiles);
        let (dng_metadata, dng_warning) =
            metadata_from_copy(&dng.copy.dest, ImageFormat::Dng, self.profiles);
        let jpeg_metadata = fill_missing(jpeg_metadata, &dng_metadata);

        let jpeg_id = Uuid::new_v4();
        let dng_id = Uuid::new_v4();
        let images = [
            build_image(
                jpeg_id,
                self.session_id,
                &jpeg,
                &jpeg_metadata,
                Some(dng_id),
                true,
            ),
            build_image(
                dng_id,
                self.session_id,
                &dng,
                &dng_metadata,
                Some(jpeg_id),
                true,
            ),
        ];
        match record_images(self.db, self.session_id, &images) {
            Ok(Recorded::Inserted) => (
                jpeg.imported(jpeg_id, true, jpeg_warning),
                dng.imported(dng_id, true, dng_warning),
            ),
            Ok(Recorded::Duplicate(existing)) => {
                remove_copy(&jpeg.copy.dest);
                remove_copy(&dng.copy.dest);

                // Re-import the other half on its own after discarding both staged copies.
                if existing.index == 0 {
                    (
                        duplicate(jpeg.candidate, existing.existing_image_id),
                        self.single(dng.candidate),
                    )
                } else {
                    (
                        self.single(jpeg.candidate),
                        duplicate(dng.candidate, existing.existing_image_id),
                    )
                }
            }
            Err(err) => {
                remove_copy(&jpeg.copy.dest);
                remove_copy(&dng.copy.dest);
                (
                    record_failed(jpeg.candidate, &err),
                    record_failed(dng.candidate, &err),
                )
            }
        }
    }

    /// Records an already-persisted JPEG as a standalone image.
    fn record_copy(
        &self,
        candidate: &ImportCandidate,
        copy: &CopiedFile,
        format: ImageFormat,
        sibling: Option<Uuid>,
        ready: bool,
    ) -> CandidateOutcome {
        let staged = StagedFile { copy, candidate };
        let (metadata, metadata_warning) = metadata_from_copy(&copy.dest, format, self.profiles);
        let image_id = Uuid::new_v4();
        let image = build_image(
            image_id,
            self.session_id,
            &staged,
            &metadata,
            sibling,
            ready,
        );
        match record_images(self.db, self.session_id, std::slice::from_ref(&image)) {
            Ok(Recorded::Inserted) => staged.imported(image_id, ready, metadata_warning),
            Ok(Recorded::Duplicate(existing)) => {
                remove_copy(&copy.dest);
                duplicate(candidate, existing.existing_image_id)
            }
            Err(err) => {
                remove_copy(&copy.dest);
                record_failed(candidate, &err)
            }
        }
    }
}

fn duplicate(candidate: &ImportCandidate, existing_image_id: Uuid) -> CandidateOutcome {
    CandidateOutcome::Duplicate {
        candidate_id: candidate.id.clone(),
        flag: DuplicateFlag {
            source_path: candidate.source_path.clone(),
            existing_image_id: existing_image_id.to_string(),
            content_hash: candidate.content_hash.clone(),
        },
    }
}

fn record_failed(candidate: &ImportCandidate, err: &SessionError) -> CandidateOutcome {
    rejected(
        candidate,
        ImportError::RecordFailed {
            path: candidate.source_path.clone(),
            reason: err.to_string(),
        },
    )
}

fn rejected(candidate: &ImportCandidate, reason: ImportError) -> CandidateOutcome {
    CandidateOutcome::Rejected {
        candidate_id: candidate.id.clone(),
        rejection: reject(candidate, reason),
    }
}

fn pair_in_request_order(
    first: &ImportCandidate,
    second: &ImportCandidate,
    first_outcome: CandidateOutcome,
    second_outcome: CandidateOutcome,
) -> Vec<CandidateOutcome> {
    debug_assert!(
        first_outcome.candidate_id() == first.id || first_outcome.candidate_id() == second.id
    );
    debug_assert!(
        second_outcome.candidate_id() == first.id || second_outcome.candidate_id() == second.id
    );
    if first_outcome.candidate_id() == first.id {
        vec![first_outcome, second_outcome]
    } else {
        vec![second_outcome, first_outcome]
    }
}

/// Reads metadata from a copied file and applies the drone recipe that
/// matches its make/model/firmware, if any.
///
/// A failed extraction is not a failed import: the image is recorded with
/// default (all-`None`) metadata and shows up as "incomplete metadata". The
/// format is set from the classifier, never from the parser, so a JPEG with
/// unreadable tags is still a JPEG. The recipe runs before the row (and its
/// GSD) is built, so corrected altitude and focal length reach the GSD.
fn metadata_from_copy(
    path: &Path,
    format: ImageFormat,
    profiles: &[PreparedProfile],
) -> (ImageMetadata, Option<&'static str>) {
    match extract_with_raw_tags(path) {
        Ok((metadata, tags, diagnostic)) => (
            apply_matching_profile(profiles, &tags, metadata),
            diagnostic,
        ),
        Err(err) => (
            ImageMetadata {
                format: Some(format),
                ..ImageMetadata::default()
            },
            Some(err.code()),
        ),
    }
}

/// Returns JPEG metadata with absent tags filled from the DNG.
pub(super) fn fill_missing(jpeg: ImageMetadata, dng: &ImageMetadata) -> ImageMetadata {
    ImageMetadata {
        gps_latitude: jpeg.gps_latitude.or(dng.gps_latitude),
        gps_longitude: jpeg.gps_longitude.or(dng.gps_longitude),
        gps_altitude_m: jpeg.gps_altitude_m.or(dng.gps_altitude_m),
        absolute_altitude_m: jpeg.absolute_altitude_m.or(dng.absolute_altitude_m),
        date_time_original: jpeg.date_time_original.or(dng.date_time_original),
        width: jpeg.width.or(dng.width),
        height: jpeg.height.or(dng.height),
        format: jpeg.format.or(dng.format),
        make: jpeg.make.or_else(|| dng.make.clone()),
        camera_model_name: jpeg
            .camera_model_name
            .or_else(|| dng.camera_model_name.clone()),
        exposure_time_s: jpeg.exposure_time_s.or(dng.exposure_time_s),
        f_number: jpeg.f_number.or(dng.f_number),
        iso: jpeg.iso.or(dng.iso),
        focal_length_mm: jpeg.focal_length_mm.or(dng.focal_length_mm),
        focal_length_35mm: jpeg.focal_length_35mm.or(dng.focal_length_35mm),
        flash: jpeg.flash.or(dng.flash),
        white_balance: jpeg.white_balance.or(dng.white_balance),
        metering_mode: jpeg.metering_mode.or(dng.metering_mode),
        exposure_mode: jpeg.exposure_mode.or(dng.exposure_mode),
        digital_zoom_ratio: jpeg.digital_zoom_ratio.or(dng.digital_zoom_ratio),
        color_space: jpeg.color_space.or(dng.color_space),
        orientation: jpeg.orientation.or(dng.orientation),
        relative_altitude_m: jpeg.relative_altitude_m.or(dng.relative_altitude_m),
        gimbal_roll_degree: jpeg.gimbal_roll_degree.or(dng.gimbal_roll_degree),
        gimbal_yaw_degree: jpeg.gimbal_yaw_degree.or(dng.gimbal_yaw_degree),
        gimbal_pitch_degree: jpeg.gimbal_pitch_degree.or(dng.gimbal_pitch_degree),
        flight_roll_degree: jpeg.flight_roll_degree.or(dng.flight_roll_degree),
        flight_yaw_degree: jpeg.flight_yaw_degree.or(dng.flight_yaw_degree),
        flight_pitch_degree: jpeg.flight_pitch_degree.or(dng.flight_pitch_degree),
        flight_x_speed: jpeg.flight_x_speed.or(dng.flight_x_speed),
        flight_y_speed: jpeg.flight_y_speed.or(dng.flight_y_speed),
        flight_z_speed: jpeg.flight_z_speed.or(dng.flight_z_speed),
        ..jpeg
    }
}

/// The copy and its originating candidate, bundled since [`build_image`]
/// always needs both together — folding them into one parameter keeps that
/// function's arg count under clippy's `too_many_arguments` threshold
/// without an `#[allow]`.
struct StagedFile<'a> {
    copy: &'a CopiedFile,
    candidate: &'a ImportCandidate,
}

impl StagedFile<'_> {
    fn imported(
        &self,
        image_id: Uuid,
        ready: bool,
        warning: Option<&'static str>,
    ) -> CandidateOutcome {
        CandidateOutcome::Imported(ImportedFile {
            candidate_id: self.candidate.id.clone(),
            image_id: image_id.to_string(),
            dest: self.copy.dest.display().to_string(),
            not_analysis_ready: !ready,
            warning: warning.map(|reason| ImportWarning {
                source_path: self.candidate.source_path.clone(),
                reason: reason.to_string(),
            }),
        })
    }
}

/// Builds the persisted record for one copied file.
///
/// Blur scoring is **not** done here: it decodes the full frame and used to
/// dominate the import. `blur_score` and `is_blurry` both start `None`;
/// the insert queues the row in [`super::super::blur_queue`], the background
/// task ([`super::super::blur_task::score_pending`]) fills in the score, and the
/// session-wide [`super::super::flight_session::reclassify_session_blur`] pass sets
/// `is_blurry` once scores exist.
fn build_image(
    image_id: Uuid,
    session_id: Uuid,
    staged: &StagedFile<'_>,
    metadata: &ImageMetadata,
    raw_sibling_id: Option<Uuid>,
    analysis_ready: bool,
) -> Image {
    Image {
        source_path: Some(staged.candidate.source_path.clone()),
        content_hash: Some(staged.copy.content_hash.clone()),
        file_size: Some(staged.copy.file_size),
        raw_sibling_id,
        analysis_ready: Some(analysis_ready),
        ..image_from_metadata(
            image_id,
            session_id,
            staged.copy.dest.display().to_string(),
            metadata,
        )
    }
}

/// Outcome of recording one batch.
pub(super) enum Recorded {
    /// Every row was inserted.
    Inserted,
    /// A row with the same content already exists; nothing was inserted.
    Duplicate(ExistingContent),
}

/// Inserts the records and recalculates the session range in one transaction.
pub(super) fn record_images(
    db: &Mutex<Connection>,
    session_id: Uuid,
    images: &[Image],
) -> Result<Recorded, SessionError> {
    let conn = lock_db(db)?;
    match insert_images_and_recalculate(&conn, session_id, images)? {
        None => Ok(Recorded::Inserted),
        Some(existing) => Ok(Recorded::Duplicate(existing)),
    }
}
