//! Struktur data spasial, kotak batas WGS84, sel zonasi grid, serta kueri/hasil per-plot.

/// Titik koordinat geografis WGS84 (`lon`, `lat`) dalam derajat desimal.
pub struct GeoPoint {
    /// Bujur (*longitude*) dalam derajat desimal.
    pub lon: f64,
    /// Lintang (*latitude*) dalam derajat desimal.
    pub lat: f64,
}

/// Kotak batas georeferensi `[min_lon, min_lat, max_lon, max_lat]` pada sistem koordinat WGS84.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GeoBounds(pub [f64; 4]);

impl GeoBounds {
    /// Mengembalikan array koordinat batas `[min_lon, min_lat, max_lon, max_lat]`.
    pub const fn as_array(self) -> [f64; 4] {
        self.0
    }
}

/// Konteks spasial gabungan antara batas geografis dan dimensi raster citra.
pub struct RasterExtent {
    /// Batas geografis citra `[min_lon, min_lat, max_lon, max_lat]`.
    pub bounds: GeoBounds,
    /// Lebar citra dalam piksel.
    pub width: usize,
    /// Tinggi citra dalam piksel.
    pub height: usize,
}

/// Spesifikasi ukuran dimensi grid zonasi spasial (`grid_size x grid_size`).
pub struct GridSpec {
    /// Lebar citra sumber dalam piksel.
    pub width: usize,
    /// Tinggi citra sumber dalam piksel.
    pub height: usize,
    /// Jumlah pembagian grid pada masing-masing sumbu.
    pub grid_size: usize,
}

/// Koordinat baris dan kolom satu sel zonasi spasial.
pub struct GridCoord {
    /// Indeks baris sel (`0..grid_size`).
    pub row: usize,
    /// Indeks kolom sel (`0..grid_size`).
    pub col: usize,
}

/// Hasil agregasi kondisi kanopi dalam satu sel grid zonasi (Submodul M6.6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GridCell {
    /// Indeks baris sel pada grid.
    pub row: usize,
    /// Indeks kolom sel pada grid.
    pub col: usize,
    /// Batas koordinat piksel horizontal awal (inklusif).
    pub x0: usize,
    /// Batas koordinat piksel vertikal awal (inklusif).
    pub y0: usize,
    /// Batas koordinat piksel horizontal akhir (eksklusif).
    pub x1: usize,
    /// Batas koordinat piksel vertikal akhir (eksklusif).
    pub y1: usize,
    /// Jumlah piksel kanopi aktif di dalam sel.
    pub canopy_pixels: usize,
    /// Total seluruh piksel di dalam sel.
    pub total_pixels: usize,
    /// Jumlah piksel kanopi berkelas *Vigorous*.
    pub vigorous: usize,
    /// Jumlah piksel kanopi berkelas *Moderate Stress*.
    pub moderate: usize,
    /// Jumlah piksel kanopi berkelas *Severe Stress*.
    pub severe: usize,
}

/// Permintaan evaluasi satu plot poligon dari parameter `plots`.
#[derive(Debug, Clone)]
pub struct PlotRequest {
    /// Pengenal unik plot (misalnya `"A"` atau `"plot_1"`).
    pub plot_id: String,
    /// Daftar titik simpul poligon `(lon, lat)` dalam WGS84.
    pub ring: Vec<(f64, f64)>,
}

/// Pembungkus konteks pinjaman kueri evaluasi satu plot terhadap mask selektor pikselnya.
pub struct PlotQuery<'a> {
    /// Pengenal unik plot.
    pub plot_id: &'a str,
    /// Larik boolean selektor piksel sepanjang `width * height`.
    pub keep: &'a [bool],
}

/// Alias pasangan pengenal plot dan daftar titik simpul poligon WGS84.
pub type PlotRingEntry = (String, Vec<(f64, f64)>);

/// Ringkasan kondisi vegetasi pada satu plot poligon (Submodul M6.7).
#[derive(Debug, Clone, PartialEq)]
pub struct PlotResult {
    /// Pengenal unik plot.
    pub plot_id: String,
    /// Jumlah piksel kanopi aktif di dalam plot.
    pub canopy_pixels: usize,
    /// Total piksel yang tercakup di dalam poligon plot.
    pub total_pixels: usize,
    /// Rata-rata nilai VARI kanopi di dalam plot.
    pub mean_vari: f64,
    /// Persentase kanopi berstatus *Vigorous* di dalam plot.
    pub vigorous_pct: f64,
    /// Persentase kanopi berstatus *Moderate Stress* di dalam plot.
    pub moderate_pct: f64,
    /// Persentase kanopi berstatus *Severe Stress* di dalam plot.
    pub severe_pct: f64,
    /// Label kondisi dominan di dalam plot.
    pub dominant_condition: String,
}
