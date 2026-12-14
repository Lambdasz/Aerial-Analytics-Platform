//! Option B GeoTIFF import and streaming header/tile inspection domain.

pub mod geotiff_georef_io;
pub mod geotiff_header_io;
pub mod geotiff_radiometry_io;
pub mod geotiff_stream_io;
pub mod geotiff_struct;
pub mod orchestrator_option_b;

pub use geotiff_georef_io::extract_geotiff_georeference;
pub use geotiff_header_io::{
    extract_tiff_technical_details, find_best_overview_ifd, validate_geotiff_header_fast,
};
pub use geotiff_radiometry_io::compute_16bit_percentiles;
pub use geotiff_stream_io::stream_geotiff_to_resampler;
pub use geotiff_struct::{GeoTiffGeoreference, GeoTiffHeaderSummary};
pub use orchestrator_option_b::execute_import_option_b;
