//! Shared data models for aerial image metadata (Module 1).
//!
//! Re-exports the most commonly used types so consumers can write
//! `use crate::models::{ImageFormat, ImageMetadata}`.

pub mod background_task;
pub mod drone_profile;
/// Matching of imported files against images already in the library.
pub mod duplicate_match;
pub mod image;
pub mod photo_frame;
pub mod session;

pub use image::ImageFormat;
pub use image::ImageMetadata;
pub use session::{Image, Project, Session, SessionStatus};
