//! Matches JPEG/DNG siblings by file name under the destination's folding rules.

use itertools::Itertools;

use unicode_normalization::UnicodeNormalization;

use crate::models::image::{ImageFormat, ImportCandidate};

use super::{classify_file, dest_basename};

/// How the destination filesystem decides that two file names are the same
/// file. The caller knows the target; the choice is per platform because the
/// filesystems genuinely differ.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NameFolding {
    /// Names are the same only when byte-identical (most Linux filesystems).
    Exact,
    /// NTFS: names that differ only by case are the same (per-character
    /// simple upper-casing, as the volume's `$UpCase` table does). No
    /// Unicode normalization: composed and decomposed accents are distinct
    /// files.
    Ntfs,
    /// APFS/HFS+ in their default case-insensitive mode: names that differ
    /// only by case or by canonical (NFC/NFD) form are the same. Case folding
    /// is simple, per character, so `ß` stays distinct from `ss`.
    Apfs,
}

/// The name-folding policy of the filesystem this build writes to.
///
/// The import destination is the app's library folder inside the OS
/// app-data directory, which sits on the platform's default filesystem:
/// NTFS on Windows, APFS on macOS, and a case-sensitive Linux filesystem
/// elsewhere (where `Exact` is the only safe choice, since the build cannot
/// know whether the data directory is on ext4, btrfs, or a case-insensitive
/// mount).
///
/// # Purity
///
/// Pure, total (never fails).
pub(crate) fn folding_for_os() -> NameFolding {
    if cfg!(target_os = "windows") {
        NameFolding::Ntfs
    } else if cfg!(target_os = "macos") {
        NameFolding::Apfs
    } else {
        NameFolding::Exact
    }
}

/// Pairs `.jpg`/`.jpeg` candidates with the `.dng` of the same stem.
///
/// # Purity
///
/// Pure. Does not read the disk.
///
/// # Returns
///
/// `(jpeg_candidate_id, dng_candidate_id)` for every stem that has exactly
/// one JPEG and one DNG, ordered by folded stem. A stem with two JPEGs or
/// two DNGs is ambiguous and produces no pair: guessing would attach the
/// wrong raw file to the wrong preview. `folding` decides which stems count
/// as the same name, matching the destination filesystem.
pub(crate) fn pair_raw_siblings(
    candidates: &[ImportCandidate],
    folding: NameFolding,
) -> Vec<(String, String)> {
    let groups = candidates
        .iter()
        .filter_map(|candidate| {
            let (stem, extension) = fold_stem_and_extension(&candidate.file_name, folding)?;
            let format = match extension.as_str() {
                "jpg" | "jpeg" => ImageFormat::Jpeg,
                "dng" => ImageFormat::Dng,
                _ => return None,
            };
            Some((stem, (format, candidate)))
        })
        .into_group_map();

    groups
        .into_iter()
        .sorted_by(|(left, _), (right, _)| left.cmp(right))
        .filter_map(|(_, group)| match group.as_slice() {
            [(ImageFormat::Jpeg, jpeg), (ImageFormat::Dng, dng)]
            | [(ImageFormat::Dng, dng), (ImageFormat::Jpeg, jpeg)] => {
                Some((jpeg.id.clone(), dng.id.clone()))
            }
            _ => None,
        })
        .collect()
}

/// Splits a file name into its folded stem key and lowercase extension, or
/// `None` when [`dest_basename`] would reject the name or it has no
/// extension — the same exclusion [`pair_raw_siblings`] applies to every
/// candidate, factored out so [`find_retroactive_sibling`] can match against
/// it with the exact same rule.
fn fold_stem_and_extension(file_name: &str, folding: NameFolding) -> Option<(String, String)> {
    let base = dest_basename(file_name)?;
    let (stem, extension) = base.rsplit_once('.')?;
    if stem.is_empty() {
        return None;
    }
    Some((fold_name(stem, folding), extension.to_ascii_lowercase()))
}

/// Finds the one existing, unpaired image in `existing` whose source file
/// name folds to the same stem as `candidate`'s and whose format is the
/// opposite of `candidate_format` — the retroactive counterpart to
/// [`pair_raw_siblings`], for a same-stem sibling that was imported in an
/// earlier, separate batch (so it never appeared in `candidates` together
/// with this one).
///
/// # Purity
///
/// Pure. `existing` is already loaded from the database by the caller.
///
/// # Returns
///
/// `None` when:
/// - `candidate` has no extension, or `batch` has more than one candidate of
///   `candidate_format` sharing its stem — `pair_raw_siblings` already
///   leaves a stem like that unpaired in-batch (e.g. `A.JPG` and `A.jpeg`
///   imported together) because it cannot tell which one an opposite-format
///   file belongs to; guessing here would make the same mistake, just
///   against an existing row instead of another candidate.
/// - no match, or an ambiguous one (more than one), in `existing`.
pub(crate) fn find_retroactive_sibling(
    candidate: &ImportCandidate,
    candidate_format: ImageFormat,
    batch: &[ImportCandidate],
    existing: &[(uuid::Uuid, ImageFormat, String)],
    folding: NameFolding,
) -> Option<uuid::Uuid> {
    let needed_format = match candidate_format {
        ImageFormat::Jpeg => ImageFormat::Dng,
        ImageFormat::Dng => ImageFormat::Jpeg,
    };
    let (stem, _extension) = fold_stem_and_extension(&candidate.file_name, folding)?;

    let same_stem_same_format_in_batch = batch
        .iter()
        .filter(|other| {
            classify_file(other) == Ok(candidate_format)
                && fold_stem_and_extension(&other.file_name, folding)
                    .map(|(other_stem, _)| other_stem)
                    .as_deref()
                    == Some(stem.as_str())
        })
        .count();
    if same_stem_same_format_in_batch > 1 {
        return None;
    }

    let matching_images = existing.iter().filter(|(_, format, file_name)| {
        *format == needed_format
            && fold_stem_and_extension(file_name, folding)
                .map(|(other_stem, _)| other_stem)
                .as_deref()
                == Some(stem.as_str())
    });
    let (id, _, _) = matching_images.exactly_one().ok()?;
    Some(*id)
}

/// Maps a character through its single-character case mapping, leaving it
/// unchanged when the mapping expands to several characters (`ß`, `İ`).
fn simple_case(c: char, mapping: impl Fn(char) -> String) -> char {
    let mapped = mapping(c);
    mapped.chars().exactly_one().unwrap_or(c)
}

/// The comparison key of a basename under `folding`.
fn fold_name(base: &str, folding: NameFolding) -> String {
    match folding {
        NameFolding::Exact => base.to_string(),
        NameFolding::Ntfs => base
            .chars()
            .map(|c| simple_case(c, |c| c.to_uppercase().collect()))
            .collect(),
        NameFolding::Apfs => base
            .nfd()
            .map(|c| simple_case(c, |c| c.to_lowercase().collect()))
            .collect(),
    }
}
