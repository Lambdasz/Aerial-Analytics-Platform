//! Option A raster import domain (JPG/PNG decoding and external georeferencing).

pub mod exif_metadata_io;
pub mod image_decoder_io;
pub mod jpeg_decoder_struct;
pub mod jpeg_decoder_wrapper_io;
pub mod orchestrator_option_a;
pub mod raster_import_struct;
pub mod sidecar_json_io;
pub mod world_file_io;
pub mod world_file_parser_logic;
pub mod world_file_struct;

pub use orchestrator_option_a::execute_import_option_a;
