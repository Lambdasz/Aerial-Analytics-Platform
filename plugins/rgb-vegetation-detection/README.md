# RGB Vegetation Detection (Module 4)

Plugin for the Aerial Analytics Platform, written in Rust in a functional style
(pure calculation functions, `Result`-based errors, side effects only at the I/O edges).
It follows the Module 2 plugin contract (`plugins/template`) and
supports the ExG / ExR / VARI vegetation indices.

## Struktur dan alur analisis

| File                                    | Tanggung jawab                                                                                                                                                                                                                                                                                                              |
| --------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `plugin.yaml`                           | Kontrak plugin dengan Modul 2 dan contoh payload serta hasil.                                                                                                                                                                                                                                                               |
| `src/main.rs` dan `src/cli.rs`          | Baca flag CLI dan teruskan `--input` serta `--output` ke controller.                                                                                                                                                                                                                                                        |
| `src/controller.rs`                     | Baca payload, panggil perhitungan dan I/O, lalu tulis hasil YAML.                                                                                                                                                                                                                                                           |
| `src/payload.rs`                        | Baca parameter dan metadata dari payload. Urutan batas peta adalah `image_bounds`, AOI, `metadata.bounds` (footprint dari aplikasi), lalu GPS dan GSD; geometrinya dari crate bersama `aap-geo` (`crates/aap-geo`). GSD diambil dari `metadata.gsd_m` (dihitung Module 1), baru kalau tidak ada diestimasi dari ketinggian. |
| `src/domain/analysis.rs`                | Hitung indeks ExG, ExR, atau VARI, threshold menjadi mask, hitung statistik, dan bentuk overlay.                                                                                                                                                                                                                            |
| `src/domain/geometry.rs`                | Hitung batas polygon atau batas foto dari GPS dan GSD.                                                                                                                                                                                                                                                                      |
| `src/io/image_io.rs`                    | Buka JPEG, PNG, atau TIFF dan simpan mask serta overlay sebagai PNG.                                                                                                                                                                                                                                                        |
| `src/contract_check.rs`                 | Pemeriksaan input murni yang disalin identik ke tiap plugin RGB: parameter payload terhadap `plugin.yaml` yang di-embed, dan penolakan JPEG yang gambarnya tidak lengkap. Dipanggil oleh `payload.rs` dan `io/image_io.rs`.                                                                                                 |
| `src/domain/models.rs` dan `src/lib.rs` | Definisikan tipe citra, statistik, dan error, lalu ekspor fungsi yang dipakai kedua biner.                                                                                                                                                                                                                                  |
| `src/io/health.rs`                      | Baca identitas plugin dan buat respons `--healthcheck`.                                                                                                                                                                                                                                                                     |
| `src/bin/experiment.rs`                 | Uji mask dari satu folder gambar dengan `detect_vegetation` yang juga dipakai controller.                                                                                                                                                                                                                                   |

```text
main(--input, --output) → run_analysis → AnalysisRequest → load_image
  → detect_vegetation → count_green_pixels / analyze_green_pixels
  → generate_mask_artifact / visualize_detection / save_rgb_artifact
  → bounds → result.yaml
```

- **Input dan output.** `run_analysis` menerima path payload dan hasil. `detect_vegetation` menerima `&RgbArray`, nama metode, dan threshold, lalu mengembalikan `Result<Vec<u8>>`. Mask berisi `0/1` selama analisis dan ditulis sebagai PNG `0/255`. Metrik `green_coverage` adalah jumlah piksel vegetasi. Statistik hijau dihitung dari seluruh citra.
- **Borrowing dan lifetime.** `AnalysisRequest<'a>` meminjam data dari `serde_json::Value` milik controller. Rust memastikan request dipakai selama JSON itu masih hidup. Analisis membaca citra dan mask melalui `&RgbArray` dan `&[u8]`. Saat eksperimen membaca PNG mask, `into_raw()` memindahkan buffer milik gambar tanpa menyalinnya.
- **Pure function, efek samping, dan derive.** Perhitungan memakai `map`, `fold`, dan `collect` tanpa state bersama yang berubah. I/O file ada di controller, `image_io`, dan pembacaan manifest. `#[derive]` ditempatkan pada tipe yang membutuhkannya. `Copy` dipakai pada enum metode agar worker dapat memakai nilai kecil itu langsung.
- **Rayon.** Indeks, threshold, mask, overlay, hitungan piksel, dan statistik kanal hijau memakai iterator paralel. Statistik dihitung per blok dan digabung menurut urutan citra agar hasil konsisten saat jumlah thread berubah.

## Building the Binary

### Linux / macOS

```bash
cargo build --release --manifest-path plugins/rgb-vegetation-detection/Cargo.toml
mkdir -p plugins/rgb-vegetation-detection/bin
cp plugins/rgb-vegetation-detection/target/release/main plugins/rgb-vegetation-detection/bin/
```

### Windows (PowerShell)

```powershell
cargo build --release --manifest-path plugins\rgb-vegetation-detection\Cargo.toml
if (!(Test-Path plugins\rgb-vegetation-detection\bin)) { New-Item -ItemType Directory -Path plugins\rgb-vegetation-detection\bin }
Copy-Item plugins\rgb-vegetation-detection\target\release\main.exe plugins\rgb-vegetation-detection\bin\
```

## Public functions (Module 2 interface)

1. `./plugins/rgb-vegetation-detection/bin/main --healthcheck` prints a healthy/unhealthy JSON and exits 0/1.
2. `./plugins/rgb-vegetation-detection/bin/main --input <payload.yaml> --output <result.yaml>` runs the analysis,
   prints a completion line to stdout, and writes the YAML result file. On error it writes `status: "failure"` and exits 1.

## Test locally

Run from the repository root:

```bash
cargo test --manifest-path plugins/rgb-vegetation-detection/Cargo.toml

./plugins/rgb-vegetation-detection/bin/main --healthcheck

./plugins/rgb-vegetation-detection/bin/main \
  --input /tmp/payload.yaml \
  --output /tmp/test_result.yaml
```
