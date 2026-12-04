//! Lapisan Model (*MVC Model*) berisi konstanta ilmiah, tipe galat, objek domain,
//! struktur spasial, serta akumulator *fold* yang sepenuhnya *immutable*.

pub mod accumulators;
pub mod constants;
pub mod domain;
pub mod error;
pub mod spatial;

pub use accumulators::{
    ConditionAccumulator, PlotAccumulator, SpectralMeanAccumulator, SpectralVarianceAccumulator,
    VariAccumulator,
};
pub use constants::*;
pub use domain::{
    AnalysisInput, ArtifactRecord, BinaryMask, BrowningFilter, CanopyContext, CanopyFilterConfig,
    CanopyMaskSource, CanopyView, ColorStats, ConditionClass, ConditionStats, ConditionThresholds,
    HslPixel, Module4Metrics, NormalizedRgb, PipelineConfig, VegetationAnalysisOutput,
    YellowingFilter,
};
pub use error::{AnalysisError, PluginError, Result};
pub use spatial::{
    GeoBounds, GeoPoint, GridCell, GridCoord, GridSpec, PlotQuery, PlotRequest, PlotResult,
    PlotRingEntry, RasterExtent,
};
