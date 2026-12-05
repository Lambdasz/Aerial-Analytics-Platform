//! Exposure check (M1-30): flags over- and under-exposed images from the
//! share of clipped pixels.
//!
//! Unlike blur, the thresholds are absolute: a whole session shot too bright
//! must still be flagged, so there is no session-relative baseline.

use image::GrayImage;

/// Luma at or above this counts as a blown highlight.
const HIGHLIGHT_LUMA: u8 = 250;
/// Luma at or below this counts as a crushed shadow.
const SHADOW_LUMA: u8 = 5;
/// An image is flagged when more than this share of pixels is clipped.
/// A starting value: tune against real flight sessions.
const CLIPPED_FRACTION_LIMIT: f64 = 0.25;

pub(crate) const OVER: &str = "over";
pub(crate) const UNDER: &str = "under";
pub(crate) const NORMAL: &str = "normal";

/// Classifies a grayscale buffer as [`OVER`], [`UNDER`] or [`NORMAL`].
/// `None` for an empty buffer. When both ends exceed the limit, the larger
/// share wins.
pub(crate) fn classify_exposure(gray: &GrayImage) -> Option<&'static str> {
    let total = gray.as_raw().len();
    if total == 0 {
        return None;
    }
    let (shadows, highlights) = gray.as_raw().iter().fold((0usize, 0usize), |(s, h), &v| {
        (
            s + usize::from(v <= SHADOW_LUMA),
            h + usize::from(v >= HIGHLIGHT_LUMA),
        )
    });
    let limit = total as f64 * CLIPPED_FRACTION_LIMIT;
    Some(if highlights as f64 > limit && highlights >= shadows {
        OVER
    } else if shadows as f64 > limit {
        UNDER
    } else {
        NORMAL
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 100 pixels: `dark` black, `bright` white, the rest mid-gray.
    fn gray(dark: u32, bright: u32) -> GrayImage {
        GrayImage::from_fn(100, 1, |x, _| {
            image::Luma([if x < dark {
                0
            } else if x < dark + bright {
                255
            } else {
                128
            }])
        })
    }

    #[test]
    fn classifies_by_clipped_share() {
        assert_eq!(classify_exposure(&gray(0, 0)), Some(NORMAL));
        assert_eq!(classify_exposure(&gray(0, 26)), Some(OVER));
        assert_eq!(classify_exposure(&gray(26, 0)), Some(UNDER));
        assert_eq!(classify_exposure(&gray(25, 25)), Some(NORMAL));
        assert_eq!(classify_exposure(&gray(30, 60)), Some(OVER));
        assert_eq!(classify_exposure(&gray(60, 30)), Some(UNDER));
    }

    #[test]
    fn empty_image_has_no_verdict() {
        assert_eq!(classify_exposure(&GrayImage::new(0, 0)), None);
    }
}
