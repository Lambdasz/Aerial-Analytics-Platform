# Laporan Lengkap Revisi, Refaktorisasi Arsitektur, & Handoff Modul 03 (Map Explorer)

**Branch GitHub**: `feat/uji-coba-kode-nuklir/modul3` (commit implementasi: `49bb0c3`, base `main` tetap di `2e9f9df`)  
**Cakupan Perubahan**: Backend Rust (`src-tauri/src/modules/module_03/`, integrasi SQLite lintas modul di `commands/publish.rs`, `commands/plots.rs`, `modules/module_10/commands.rs`, `lib.rs`) & Frontend TypeScript (`src/modules/module-03/`).  
**Status Verifikasi Terbaru (`49bb0c3`)**: **PASS** — **539** unit test (`lib`) passed, **6** doc-test passed (5 ignored), Clippy 0 warning, `cargo fmt --check` pass, ESLint 0 error, Prettier pass.

---

## 1. Ringkasan Eksekutif

Dokumentasi ini merangkum **7 poin revisi arsitektur awal** sekaligus **Revisi Lanjutan #1 dan #4** yang telah dikerjakan dan di-push ke branch `feat/uji-coba-kode-nuklir/modul3`:

### A. 7 Poin Revisi Arsitektur Inti

1. **Perhitungan metrik anotasi dipindah sepenuhnya ke backend Rust** (`annotation_builder_logic.rs`) lengkap dengan validasi koordinat WGS84, persistensi SQLite, dan _auto-backfill_ idempoten untuk baris anotasi lama.
2. **Input `create_aoi` diringkas dengan struct terstruktur** (`CreateAoiInput`) menggantikan 7 parameter lepas.
3. **Koneksi database SQLite dipusatkan** pada satu modul utilitas [`db_io.rs`](file:///Users/azrlb23/Documents/Aerial-Analytics-Platform/src-tauri/src/modules/module_03/db_io.rs) (`get_db_connection`, `with_db_connection`, `init_global_db`, `with_global_db_connection`).
4. **DTO penyimpanan AOI diperbarui ke format flat relasional SQLite** (`SaveAoiRequest` di `aoi_ipc_struct.rs`) tanpa mematahkan kontrak GeoJSON `AoiFeature` yang dikonsumsi Modul 09 & Plugin (Skenario A — _0% breaking change_).
5. **Storage lama `map_storage/` dan seluruh kode penyimpanan JSON legacy dihapus bersih**, termasuk 5 berkas JSON `sp_result/`, `migrate_legacy_json_to_sqlite`, `save_layer_disk`, serta cache disk JSON di `state.rs`. Publikasi hasil spasial dari Modul 2, 9, dan 10 kini langsung tersimpan ke SQLite.
6. **Sumber foto Modul 03 tersambung ke tabel `image` Modul 01** (`drone_photo_storage_io.rs::get_photos`).
7. **Pemisahan tegas `*_struct.rs` / `*_logic.rs` / `*_io.rs` & perbaikan bug import TIFF/JPEG/PNG**, termasuk perbaikan bug `JobSedangBerjalan` (dengan `JobRegistrationGuard`) serta perbaikan resolusi URL overlay Leaflet via `convertFileSrc`.

### B. Revisi Lanjutan (#1 dan #4)

- **Revisi Lanjutan #1 — Fungsi Handler Terpusat untuk Tauri IPC Command, Serialize, & Deserialize**:
  Dibuat modul [`ipc_handler.rs`](file:///Users/azrlb23/Documents/Aerial-Analytics-Platform/src-tauri/src/modules/module_03/ipc_handler.rs) berisi higher-order handler command (`handle_command`, `handle_write_command`, `handle_db_command`, `handle_db_write_command`, `handle_db_write_and_emit`) dan helper JSON (`serialize_json`, `serialize_json_pretty`, `deserialize_json`, `to_json_value`, `from_json_value`). Seluruh 6 berkas `*_ipc_cmd.rs` serta `aoi_storage_io.rs` & `annotation_storage_io.rs` sudah diarahkan ke handler ini.
- **Revisi Lanjutan #4 — Kepastian & Dokumentasi `f64::to_radians` / `f64::to_degrees`**:
  Dipastikan bahwa `f64::to_radians` dan `f64::to_degrees` adalah **method bawaan pustaka standar Rust (`core::f64`, stabil sejak Rust 1.7.0)**, bukan fungsi buatan sendiri, dan didokumentasikan pada keempat berkas penggunaannya.

---

## 2. Alur Arsitektur Setelah Revisi

```mermaid
flowchart TD
    subgraph Frontend ["Frontend React (src/modules/module-03/)"]
        UI_ANNO["AnnotationCardItem & popupHtml<br/>(Baca metrik langsung dari backend)"]
        UI_AOI["services/api.ts::saveAoi<br/>(Kirim flat SaveAoiRequest)"]
        UI_IMG["spatialLayerBuilder.ts<br/>(resolveFeaturePhoto / convertFileSrc)"]
    end

    subgraph IPC ["Tauri IPC Commands (*_ipc_cmd.rs -> ipc_handler.rs)"]
        HANDLER["ipc_handler.rs<br/>(handle_*command, serialize_json, deserialize_json)"]
        CMD_ANNO["annotation_ipc_cmd.rs"]
        CMD_AOI["aoi_ipc_cmd.rs"]
        CMD_LAYER["layer_ipc_cmd.rs"]
        CMD_PHOTO["drone_photo_ipc_cmd.rs"]
        CMD_SP["sp_result_ipc_cmd.rs"]
        CMD_ORTHO["ortho_import_ipc_cmd.rs<br/>(+ JobRegistrationGuard)"]
    end

    subgraph PureLogic ["Pure Logic (*_logic.rs — Zero I/O, Zero Struct)"]
        L_ANNO["annotation_builder_logic.rs<br/>(WGS84 + Haversine + Spherical Excess)"]
        L_AOI["aoi_builder_logic.rs<br/>(CreateAoiInput -> AoiFeature)"]
        L_SP["sp_result_feature_id_logic.rs"]
    end

    subgraph Storage ["Persistence Layer (*_io.rs + db_io.rs)"]
        DBIO["db_io.rs<br/>(Koneksi SQLite Terpusat)"]
        SQLITE[("SQLite aerial.db<br/>aoi, annotation, layer, photo,<br/>sp_result, sp_result_feature + image (M1)")]
        RASTER[("<app-data-dir>/map_storage/images/<br/>(Hanya biner raster: display.jpg/png, original.tif)")]
    end

    UI_ANNO --> CMD_ANNO
    UI_AOI --> CMD_AOI
    UI_IMG --> RASTER

    CMD_ANNO --> HANDLER
    CMD_AOI --> HANDLER
    CMD_LAYER --> HANDLER
    CMD_PHOTO --> HANDLER
    CMD_SP --> HANDLER

    HANDLER --> L_ANNO --> DBIO
    HANDLER --> L_AOI --> DBIO
    HANDLER --> DBIO
    HANDLER --> L_SP --> DBIO
    CMD_ORTHO --> RASTER
    CMD_ORTHO --> DBIO

    DBIO --> SQLITE
```

---

## 3. Rincian Lengkap Pekerjaan per Poin Revisi

### Revisi Awal 1 — Perhitungan Metrik Anotasi di Backend & Backfill Data Lama

- **Masalah Awal**: Panjang garis (`calculateLineLengthMeters`) dan luas poligon (`calculateGeodesicAreaMeters`) anotasi masih dihitung di frontend (`lib/geoJson.ts`), bukan di backend.
- **Perubahan**:
  - [`annotation_entity_struct.rs`](file:///Users/azrlb23/Documents/Aerial-Analytics-Platform/src-tauri/src/modules/module_03/annotations/annotation_entity_struct.rs): Menambahkan `calculated_area_sq_m: Option<f64>` dan `calculated_length_m: Option<f64>`.
  - [`annotation_builder_logic.rs`](file:///Users/azrlb23/Documents/Aerial-Analytics-Platform/src-tauri/src/modules/module_03/annotations/annotation_builder_logic.rs): Menambahkan `compute_annotation_metrics`, validasi koordinat WGS84 (`validate_coordinate` / `validate_polygon`), `create_annotation`, dan `recompute_annotation_metrics`.
  - [`schema.rs`](file:///Users/azrlb23/Documents/Aerial-Analytics-Platform/src-tauri/src/modules/module_03/schema.rs): Menambahkan kolom `calculated_area_sq_m` & `calculated_length_m`, migrasi kolom aditif `ensure_annotation_metric_columns`, serta fungsi `backfill_annotation_metrics` idempoten yang otomatis mengisi ulang baris anotasi lama yang bernilai `NULL`.
  - [`annotation_storage_io.rs`](file:///Users/azrlb23/Documents/Aerial-Analytics-Platform/src-tauri/src/modules/module_03/annotations/annotation_storage_io.rs) & [`annotation_ipc_cmd.rs`](file:///Users/azrlb23/Documents/Aerial-Analytics-Platform/src-tauri/src/modules/module_03/annotations/annotation_ipc_cmd.rs): Menyimpan, membaca, dan menghitung ulang metrik saat create maupun update.
  - Frontend [`types/layer.ts`](file:///Users/azrlb23/Documents/Aerial-Analytics-Platform/src/modules/module-03/types/layer.ts), [`AnnotationCardItem.tsx`](file:///Users/azrlb23/Documents/Aerial-Analytics-Platform/src/modules/module-03/molecules/annotation/AnnotationCardItem.tsx), dan [`popupHtml.ts`](file:///Users/azrlb23/Documents/Aerial-Analytics-Platform/src/modules/module-03/lib/popupHtml.ts): Langsung menampilkan `calculated_length_m` & `calculated_area_sq_m` dari backend.

### Revisi Awal 2 — Struct Input & Output `create_aoi`

- **Masalah Awal**: `pub fn create_aoi` di `aoi_builder_logic.rs` menerima 7 argumen lepas.
- **Perubahan**:
  - [`aoi_entity_struct.rs`](file:///Users/azrlb23/Documents/Aerial-Analytics-Platform/src-tauri/src/modules/module_03/aoi/aoi_entity_struct.rs): Mendefinisikan `pub struct CreateAoiInput` (termasuk `project_id` & `session_id`).
  - [`aoi_builder_logic.rs`](file:///Users/azrlb23/Documents/Aerial-Analytics-Platform/src-tauri/src/modules/module_03/aoi/aoi_builder_logic.rs): Mengubah signature menjadi `pub fn create_aoi(input: CreateAoiInput) -> AoiFeature` beserta doctest terbaru.
  - Memperbarui pemanggil di `aoi_ipc_cmd.rs` dan unit test di `geometry/mod.rs`.

### Revisi Awal 3 — Fungsi Terpusat Koneksi Database SQLite

- **Masalah Awal**: Helper `fn lock_err(...)` dan `state.db.lock().map_err(lock_err)?` diduplikasi di 5 berkas `*_ipc_cmd.rs`.
- **Perubahan**:
  - Membuat [`db_io.rs`](file:///Users/azrlb23/Documents/Aerial-Analytics-Platform/src-tauri/src/modules/module_03/db_io.rs) (83 baris) dengan `get_db_connection`, `with_db_connection`, `init_global_db`, dan `with_global_db_connection`.
  - Mendaftarkan `init_global_db(Arc::clone(&db))` di [`lib.rs`](file:///Users/azrlb23/Documents/Aerial-Analytics-Platform/src-tauri/src/lib.rs).
  - Menghapus seluruh duplikasi `lock_err` & `state.db.lock()` di `aoi_ipc_cmd.rs`, `annotation_ipc_cmd.rs`, `layer_ipc_cmd.rs`, `drone_photo_ipc_cmd.rs`, dan `sp_result_ipc_cmd.rs`.

### Revisi Awal 4 — Pembaruan Struct DTO & Penyimpanan SQLite AOI (Skenario A)

- **Masalah Awal**: `SaveAoiRequest` di `aoi_ipc_struct.rs` masih membungkus format GeoJSON legacy (`map_storage/aois/{id}.json`), dan `aoi_storage_io.rs` meng-hardcode `project_id = NULL, session_id = NULL`.
- **Analisis Dampak Lintas Modul**:
  - **Modul 09** (`PlotAnalyticsPanel.tsx` & `Module09Page.tsx`) mengimpor `getSavedAois` dan `AoiFeature` untuk fitur _"Add plots from saved AOIs"_.
  - **Modul 02 & Plugin 04–08** mewajibkan format GeoJSON Feature/Polygon untuk kontrak AOI.
- **Keputusan & Implementasi (Skenario A — Paling Aman)**:
  - [`aoi_ipc_struct.rs`](file:///Users/azrlb23/Documents/Aerial-Analytics-Platform/src-tauri/src/modules/module_03/aoi/aoi_ipc_struct.rs): Mengubah `SaveAoiRequest` menjadi flat SQLite DTO (`aoiId`, `projectId`, `sessionId`, `name`, `aoiType`, `polygon`, `createdAt`), sembari mempertahankan `AoiFeature` sebagai output `get_saved_aois` (**0% breaking change** ke Modul 09 & Plugin).
  - [`aoi_storage_io.rs`](file:///Users/azrlb23/Documents/Aerial-Analytics-Platform/src-tauri/src/modules/module_03/aoi/aoi_storage_io.rs): Menyimpan & membaca `project_id` + `session_id` dan menghitung ulang luas/keliling saat update.
  - [`services/api.ts`](file:///Users/azrlb23/Documents/Aerial-Analytics-Platform/src/modules/module-03/services/api.ts) & [`types/aoi.ts`](file:///Users/azrlb23/Documents/Aerial-Analytics-Platform/src/modules/module-03/types/aoi.ts): Mengirim payload flat `SaveAoiRequest` pada `saveAoi`.

### Revisi Awal 5 — Penghapusan Total Folder `map_storage/` & Seluruh Kode Storage JSON Legacy

- **Folder & Berkas Dihapus Permanen**:
  - Menghapus folder `map_storage/` (46 berkas tracked) dari Git dan disk.
  - Menghapus 5 berkas legacy JSON `sp_result/`: `sp_result_patch_io.rs`, `sp_result_quarantine_io.rs`, `sp_result_reader_io.rs`, `sp_result_storage_io.rs`, `sp_result_writer_io.rs`.
  - Menghapus `migrate_legacy_json_to_sqlite` dari `schema.rs`, `mod.rs`, dan `lib.rs`.
  - Menghapus `save_layer_disk`, `delete_saved_layer_disk`, dan `get_layers_dir` dari [`layer_storage_io.rs`](file:///Users/azrlb23/Documents/Aerial-Analytics-Platform/src-tauri/src/modules/module_03/layers/layer_storage_io.rs).
  - Menghapus seluruh cache disk JSON legacy dari [`state.rs`](file:///Users/azrlb23/Documents/Aerial-Analytics-Platform/src-tauri/src/modules/module_03/state.rs).
- **Perbaikan Kritis Lintas Modul**:
  - [`commands/publish.rs`](file:///Users/azrlb23/Documents/Aerial-Analytics-Platform/src-tauri/src/commands/publish.rs) (Modul 2), [`commands/plots.rs`](file:///Users/azrlb23/Documents/Aerial-Analytics-Platform/src-tauri/src/commands/plots.rs) (Modul 9), dan [`modules/module_10/commands.rs`](file:///Users/azrlb23/Documents/Aerial-Analytics-Platform/src-tauri/src/modules/module_10/commands.rs) (Modul 10) kini menyimpan hasil spasial langsung ke **SQLite** (`sqlite_store::save_spatial_result`) alih-alih JSON legacy.
  - [`storage_utils.rs`](file:///Users/azrlb23/Documents/Aerial-Analytics-Platform/src-tauri/src/modules/module_03/storage_utils.rs): Root penyimpanan biner raster dipindahkan ke `<app-data-dir>/map_storage` (via `init_storage_root` di `lib.rs`) dengan fallback direktori temp OS saat unit test — tidak akan pernah membuat folder `map_storage/` di root repositori.
  - [`ortho_storage_io.rs`](file:///Users/azrlb23/Documents/Aerial-Analytics-Platform/src-tauri/src/modules/module_03/ortho_source/ortho_storage_io.rs): Registrasi dan penghapusan layer orthomosaic kini diarahkan ke tabel SQLite `layer` via `db_io::with_global_db_connection`.

### Revisi Awal 6 — Koneksi ke Sumber Foto Modul 01

- **Masalah Awal**: `drone_photo_storage_io.rs` hanya membaca tabel `photo` terisolasi dan meng-hardcode `session_id = NULL, image_id = NULL`.
- **Perubahan**:
  - [`drone_photo_struct.rs`](file:///Users/azrlb23/Documents/Aerial-Analytics-Platform/src-tauri/src/modules/module_03/photos/drone_photo_struct.rs): Menambahkan `session_id: Option<String>` dan `image_id: Option<String>`.
  - [`drone_photo_storage_io.rs`](file:///Users/azrlb23/Documents/Aerial-Analytics-Platform/src-tauri/src/modules/module_03/photos/drone_photo_storage_io.rs): `get_photos` kini membaca foto geotagged (`location_lat IS NOT NULL AND location_lon IS NOT NULL AND COALESCE(analysis_ready, 1) = 1`) langsung dari tabel `image` Modul 01, menggabungkannya tanpa duplikat dengan tabel `photo`, serta diuji via `test_get_photos_reads_module_01_image_source`.

### Revisi Awal 7 — Perbaikan Bug Import TIFF/JPEG/PNG & Pemisahan Struct Tegas

- **Perbaikan Bug**:
  1. [`ortho_import_ipc_cmd.rs`](file:///Users/azrlb23/Documents/Aerial-Analytics-Platform/src-tauri/src/modules/module_03/ortho_source/ortho_import_ipc_cmd.rs): Memasang `JobRegistrationGuard::new(worker_job_id.clone())` di dalam worker thread sehingga slot job otomatis dilepas saat impor selesai/gagal/panic (sebelumnya `release_job` tidak pernah dipanggil dan mengunci impor berikutnya dengan error `JobSedangBerjalan`).
  2. [`spatialLayerBuilder.ts`](file:///Users/azrlb23/Documents/Aerial-Analytics-Platform/src/modules/module-03/lib/leaflet/spatialLayerBuilder.ts): Menggunakan `resolveFeaturePhoto(rawUrl, null)` (`convertFileSrc`) di `resolveImageOverlayUrl` agar overlay raster di `<app-data-dir>/map_storage/images/` ter-render dengan aman melalui protokol `asset://` Tauri.
- **Pemisahan Tegas `*_struct.rs` / `*_logic.rs` / `*_io.rs` (0 Struct di `*_logic.rs`)**:
  - [`sp_result/sp_result_feature_id_logic.rs`](file:///Users/azrlb23/Documents/Aerial-Analytics-Platform/src-tauri/src/modules/module_03/sp_result/sp_result_feature_id_logic.rs) — pure function `get_feature_id`.
  - [`ortho_source/clipper_struct.rs`](file:///Users/azrlb23/Documents/Aerial-Analytics-Platform/src-tauri/src/modules/module_03/ortho_source/clipper_struct.rs) — `ClipperError`, `PixelBBox`, `SliceWindow`.
  - [`ortho_source/geotiff_struct.rs`](file:///Users/azrlb23/Documents/Aerial-Analytics-Platform/src-tauri/src/modules/module_03/ortho_source/geotiff_struct.rs) — `GeoTiffHeaderSummary`, `GeoTiffGeoreference`.
  - [`ortho_source/jpeg_decoder_struct.rs`](file:///Users/azrlb23/Documents/Aerial-Analytics-Platform/src-tauri/src/modules/module_03/ortho_source/jpeg_decoder_struct.rs) — `JpegIdctDecoded`.
  - [`ortho_source/resampler_struct.rs`](file:///Users/azrlb23/Documents/Aerial-Analytics-Platform/src-tauri/src/modules/module_03/ortho_source/resampler_struct.rs) — `ChannelCount`, `HorizContribution`, `ColMapping`, `ActiveRowAccumulator`, `ResampledImage`, `StreamingResampler`.
  - [`ortho_source/world_file_struct.rs`](file:///Users/azrlb23/Documents/Aerial-Analytics-Platform/src-tauri/src/modules/module_03/ortho_source/world_file_struct.rs) — `WorldFileParameters`, `WorldFileResult`.
  - [`ortho_source/pipeline/adaptive_encoder_struct.rs`](file:///Users/azrlb23/Documents/Aerial-Analytics-Platform/src-tauri/src/modules/module_03/ortho_source/pipeline/adaptive_encoder_struct.rs) — `AdaptiveEncodeResult`, `CancellableWriter`, `PngEncodeSettings`.
  - [`ortho_source/ortho_import_ipc_struct.rs`](file:///Users/azrlb23/Documents/Aerial-Analytics-Platform/src-tauri/src/modules/module_03/ortho_source/ortho_import_ipc_struct.rs) — menambahkan `InstanceStatus` & `GeotiffInspectionResult`.

### Revisi Lanjutan #1 — Handler Terpusat Tauri IPC Command, Serialize, dan Deserialize

- **Tujuan**: Membungkus pola berulang pada command Tauri IPC Modul 03 (guard instance primer, pengambilan koneksi SQLite dari `AppState`, pemetaan error domain ke `CommandError`, emisi event Tauri, serta serialisasi/deserialisasi `serde_json`) ke satu modul handler higher-order.
- **Perubahan**:
  - Membuat [`ipc_handler.rs`](file:///Users/azrlb23/Documents/Aerial-Analytics-Platform/src-tauri/src/modules/module_03/ipc_handler.rs) (184 baris) dan mengekspornya di [`mod.rs`](file:///Users/azrlb23/Documents/Aerial-Analytics-Platform/src-tauri/src/modules/module_03/mod.rs):
    - `handle_command`: menjalankan command baca-saja/murni dan memetakan `E: Into<CommandError>`.
    - `handle_write_command`: menjalankan `require_primary_instance()?` lalu command mutasi.
    - `handle_db_command`: menjalankan operasi SQLite baca-saja lewat `db_io::with_db_connection`.
    - `handle_db_write_command`: menjalankan `require_primary_instance()?` lalu operasi SQLite tulis lewat `db_io::with_db_connection`.
    - `handle_db_write_and_emit`: menjalankan `require_primary_instance()?`, operasi SQLite tulis, lalu memancarkan event Tauri dengan payload `P: Serialize + Clone`.
    - Utilitas JSON: `serialize_json`, `serialize_json_pretty`, `deserialize_json`, `to_json_value`, `from_json_value` dengan pemetaan error ke `MapControllerError`.
    - Unit test baru (`ipc_handler::tests`): `handle_command_maps_ok_and_err`, `handle_db_command_executes_sqlite_query`, `serialize_and_deserialize_json_round_trip`, dan `json_value_conversion_round_trip`.
  - Mengarahkan 6 berkas `*_ipc_cmd.rs` ke `ipc_handler`: [`layer_ipc_cmd.rs`](file:///Users/azrlb23/Documents/Aerial-Analytics-Platform/src-tauri/src/modules/module_03/layers/layer_ipc_cmd.rs), [`annotation_ipc_cmd.rs`](file:///Users/azrlb23/Documents/Aerial-Analytics-Platform/src-tauri/src/modules/module_03/annotations/annotation_ipc_cmd.rs), [`geometry_ipc_cmd.rs`](file:///Users/azrlb23/Documents/Aerial-Analytics-Platform/src-tauri/src/modules/module_03/geometry/geometry_ipc_cmd.rs), [`drone_photo_ipc_cmd.rs`](file:///Users/azrlb23/Documents/Aerial-Analytics-Platform/src-tauri/src/modules/module_03/photos/drone_photo_ipc_cmd.rs), [`aoi_ipc_cmd.rs`](file:///Users/azrlb23/Documents/Aerial-Analytics-Platform/src-tauri/src/modules/module_03/aoi/aoi_ipc_cmd.rs), dan [`sp_result_ipc_cmd.rs`](file:///Users/azrlb23/Documents/Aerial-Analytics-Platform/src-tauri/src/modules/module_03/sp_result/sp_result_ipc_cmd.rs).
  - Mengarahkan `serde_json::to_string` / `serde_json::from_str` pada [`aoi_storage_io.rs`](file:///Users/azrlb23/Documents/Aerial-Analytics-Platform/src-tauri/src/modules/module_03/aoi/aoi_storage_io.rs) dan [`annotation_storage_io.rs`](file:///Users/azrlb23/Documents/Aerial-Analytics-Platform/src-tauri/src/modules/module_03/annotations/annotation_storage_io.rs) ke `ipc_handler::serialize_json` dan `ipc_handler::deserialize_json`.

### Revisi Lanjutan #4 — Kepastian Status `f64::to_radians` & `f64::to_degrees`

- **Temuan Verifikasi**: Dari seluruh codebase Modul 03, tidak ada definisi fungsi custom `to_radians` atau `to_degrees`. Seluruh pemanggilan memakai method bawaan **pustaka standar Rust (`core::f64`)** yang sudah stabil sejak Rust 1.7.0 (ekuivalen matematis dengan `deg * (PI / 180.0)` dan `rad * (180.0 / PI)`).
- **Perubahan Dokumentasi**: Menambahkan catatan penjelasan pada header doc-comment (`//!`) di keempat berkas pemanggilnya:
  - [`haversine_distance_logic.rs`](file:///Users/azrlb23/Documents/Aerial-Analytics-Platform/src-tauri/src/modules/module_03/geometry/haversine_distance_logic.rs)
  - [`spherical_excess_logic.rs`](file:///Users/azrlb23/Documents/Aerial-Analytics-Platform/src-tauri/src/modules/module_03/geometry/spherical_excess_logic.rs)
  - [`geospatial_projection_logic.rs`](file:///Users/azrlb23/Documents/Aerial-Analytics-Platform/src-tauri/src/modules/module_03/geometry/geospatial_projection_logic.rs)
  - [`ortho_classification_logic.rs`](file:///Users/azrlb23/Documents/Aerial-Analytics-Platform/src-tauri/src/modules/module_03/ortho_source/ortho_classification_logic.rs)

---

## 4. Rekapitulasi White-Box Testing & Quality Gates

Seluruh pemeriksaan di bawah ini dijalankan ulang pada branch `feat/uji-coba-kode-nuklir/modul3` tepat sebelum commit `49bb0c3`:

| Gerbang Pengujian     | Perintah                                          |                   Hasil                   |
| :-------------------- | :------------------------------------------------ | :---------------------------------------: |
| Rust Unit & E2E Tests | `cargo test --manifest-path src-tauri/Cargo.toml` |  **PASS** — 539 passed, 0 failed (`lib`)  |
| Rust Doc-Tests        | `cargo test --manifest-path src-tauri/Cargo.toml` | **PASS** — 6 passed, 0 failed (5 ignored) |
| Rust Clippy           | `npm run lint:rust` (`-D warnings`)               |           **PASS** — 0 warning            |
| Rust Format           | `npm run format:rust:check`                       |                 **PASS**                  |
| ESLint Strict TS/TSX  | `npm run lint`                                    |       **PASS** — 0 error, 0 warning       |
| Prettier Format       | `npm run format:check`                            |                 **PASS**                  |

_(Catatan: build produksi frontend `npm run build` diverifikasi lulus pada akhir seluruh perubahan TypeScript Modul 03; Revisi Lanjutan #1 dan #4 hanya menyentuh kode Rust dan komentar dokumentasi.)_

---

## 5. Catatan untuk Pengujian Black-Box (Azriel & Tim)

1. **Uji Alur Impor Ganda**: Impor minimal 2 citra berturut-turut (JPG/PNG Opsi A lalu GeoTIFF Opsi B) untuk memastikan `JobRegistrationGuard` melepas lock dengan benar dan overlay tampil di peta via `asset://`.
2. **Uji Foto Sumber Modul 01**: Impor foto drone ber-GPS di Modul 01, lalu buka Modul 03 (Map Explorer) untuk memverifikasi marker & thumbnail foto muncul di peta.
3. **Uji Anotasi & AOI**: Buat & edit anotasi (Titik/Garis/Poligon) serta AOI, lalu cek nilai panjang/luas di kartu & popup peta, serta cek fitur **"Add plots from saved AOIs"** di Modul 09.

---

## 6. Ringkasan Handoff & Sisa Revisi untuk Tim

### Status Git Saat Ini

- Branch remote target: **`feat/uji-coba-kode-nuklir/modul3`** (sudah di-push di commit `49bb0c3`).
- Branch `main`: **tidak disentuh** (tetap di `2e9f9df`).
- Perintah untuk tim mengambil pekerjaan terbaru:

```bash
git fetch origin
git checkout feat/uji-coba-kode-nuklir/modul3
git pull origin feat/uji-coba-kode-nuklir/modul3
```

### Sisa Revisi (Belum Dikerjakan — Lanjutan Tim)

| No  | Poin Revisi Lanjutan                                                                                                   | Status           |
| :-: | :--------------------------------------------------------------------------------------------------------------------- | :--------------- |
| #2  | Pemahaman & catatan materi _lifetime_, _borrowing_, _side-effect_, dan _pure function_ pada Rust Modul 03              | Belum dikerjakan |
| #3  | Pemetaan kegunaan setiap fungsi bawaan Rust yang dipakai (mis. `to_radians`, `sin`, `cos`, dll.)                       | Belum dikerjakan |
| #5  | Audit & pengurangan penggunaan `mut` di kode Rust Modul 03 serta perbandingan dengan `Clone` sesuai praktik fungsional | Belum dikerjakan |
| #6  | Paralelisasi perhitungan matematika/geometri (mis. komputasi trigonometri `sin`/`cos`/`tan` paralel, bukan sekuensial) | Belum dikerjakan |

---

## 7. Versi 2 — Refaktorisasi Praktik Rust, Migrasi Sisa Ortho JSON ke SQLite, Rayon Selektif, & Perbaikan Regresi Map Explorer

**Basis**: Kelanjutan di atas commit `49bb0c3` / `1b10a39` pada branch `feat/uji-coba-kode-nuklir/modul3` (belum di-commit di working tree).  
**Cakupan Berkas**: `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock`, `src-tauri/tauri.conf.json`, `src-tauri/src/lib.rs`, modul backend `src-tauri/src/modules/module_03/`, pemanggil lintas modul (`src-tauri/src/commands/plots.rs`, `src-tauri/src/commands/publish.rs`, `src-tauri/src/modules/module_10/commands.rs`), serta frontend (`src/modules/module-03/lib/fieldResolution.ts`, `src/modules/module-03/lib/leaflet/spatialLayerBuilder.ts`, `src/modules/module-03/organisms/SavedOrthoImageLayer.tsx`).  
**Status Verifikasi Terbaru**: **PASS** — **542** unit test Rust passed (`0 failed`), **6** doc-test passed (**5** ignored bawaan), `cargo clippy --all-targets -- -D warnings` 0 warning, `cargo fmt -- --check` pass, `npm run lint` 0 error & 0 warning, `npm run format:check` pass, dan `npm run build` (`tsc && vite build`) pass.

---

### A. Ringkasan Perubahan pada Versi 2

1. **Paralelisasi Rayon Selektif (Khusus Resampling Piksel In-Memory)**
   - Menambahkan dependensi `rayon = "1"` di [`src-tauri/Cargo.toml`](file:///home/bhisma/Documents/GitHub/Aerial-Analytics-Platform/src-tauri/Cargo.toml).
   - Memaralelkan resampling buffer piksel in-memory (`resample_buffer_parallel`) dengan `.par_chunks_mut()` pada [`streaming_resampler_logic.rs`](file:///home/bhisma/Documents/GitHub/Aerial-Analytics-Platform/src-tauri/src/modules/module_03/ortho_source/streaming_resampler_logic.rs), sambil tetap menjaga jalur decoding PNG non-interlaced menggunakan `StreamingResampler` berbasis baris ber-RAM $O(1)$.
   - Memaralelkan ekspansi kanal grayscale→RGB/RGBA (`expand_grayscale_to_rgb_parallel`, `expand_grayscale_alpha_to_rgba_parallel`) dan box-filter RGB (`resample_rgb_buffer_parallel`, `resample_rgb_image_box_filter`, `resample_dynamic_image_box_filter`) di [`image_resampling_logic.rs`](file:///home/bhisma/Documents/GitHub/Aerial-Analytics-Platform/src-tauri/src/modules/module_03/ortho_source/pipeline/image_resampling_logic.rs).
   - **Keputusan arsitektur**: Perhitungan geometri kecil (`spherical_excess_logic.rs`, `haversine_distance_logic.rs`, `geospatial_projection_logic.rs`) **sengaja tetap sekuensial** karena untuk poligon/garis berjumlah titik sedikit, overhead spawn/sinkronisasi thread Rayon lebih besar daripada biaya komputasinya.

2. **Best Practice Rust: Borrowing (`&T`), Immutability, & Konstanta Standar**
   - **Borrowing pada fungsi persistensi SQLite** (menghilangkan kepemilikan paksa, `mut aoi`, serta `.clone()` yang tidak perlu pada pemanggil & test):
     - [`aoi_storage_io.rs`](file:///home/bhisma/Documents/GitHub/Aerial-Analytics-Platform/src-tauri/src/modules/module_03/aoi/aoi_storage_io.rs) (`save_aoi(&Connection, &AoiFeature) -> Result<(), MapControllerError>`) & [`aoi_ipc_cmd.rs`](file:///home/bhisma/Documents/GitHub/Aerial-Analytics-Platform/src-tauri/src/modules/module_03/aoi/aoi_ipc_cmd.rs).
     - [`annotation_storage_io.rs`](file:///home/bhisma/Documents/GitHub/Aerial-Analytics-Platform/src-tauri/src/modules/module_03/annotations/annotation_storage_io.rs) (`save_annotation` & `update_annotation` meminjam `&AnnotationFeature`) & [`annotation_ipc_cmd.rs`](file:///home/bhisma/Documents/GitHub/Aerial-Analytics-Platform/src-tauri/src/modules/module_03/annotations/annotation_ipc_cmd.rs).
     - [`layer_storage_io.rs`](file:///home/bhisma/Documents/GitHub/Aerial-Analytics-Platform/src-tauri/src/modules/module_03/layers/layer_storage_io.rs) (`save_layer(&Connection, &LayerState) -> Result<(), MapControllerError>`).
     - [`drone_photo_storage_io.rs`](file:///home/bhisma/Documents/GitHub/Aerial-Analytics-Platform/src-tauri/src/modules/module_03/photos/drone_photo_storage_io.rs) (`save_photo(&Connection, &PhotoMetadata) -> Result<(), MapControllerError>`) & [`drone_photo_ipc_cmd.rs`](file:///home/bhisma/Documents/GitHub/Aerial-Analytics-Platform/src-tauri/src/modules/module_03/photos/drone_photo_ipc_cmd.rs).
     - [`sqlite_store.rs`](file:///home/bhisma/Documents/GitHub/Aerial-Analytics-Platform/src-tauri/src/modules/module_03/sp_result/sqlite_store.rs) (`save_spatial_result(&Connection, &LayerPayload) -> Result<(), MapControllerError>`) beserta pemanggilnya di [`sp_result_ipc_cmd.rs`](file:///home/bhisma/Documents/GitHub/Aerial-Analytics-Platform/src-tauri/src/modules/module_03/sp_result/sp_result_ipc_cmd.rs), [`commands/publish.rs`](file:///home/bhisma/Documents/GitHub/Aerial-Analytics-Platform/src-tauri/src/commands/publish.rs), [`commands/plots.rs`](file:///home/bhisma/Documents/GitHub/Aerial-Analytics-Platform/src-tauri/src/commands/plots.rs), dan [`modules/module_10/commands.rs`](file:///home/bhisma/Documents/GitHub/Aerial-Analytics-Platform/src-tauri/src/modules/module_10/commands.rs).
   - **Immutability & Iterator Fungsional**: Mengganti variabel `mut` dan loop akumulator imperatif menjadi `.fold()`, `.try_fold()`, `.windows(2)`, `.sum()`, serta struct-update syntax di [`spherical_excess_logic.rs`](file:///home/bhisma/Documents/GitHub/Aerial-Analytics-Platform/src-tauri/src/modules/module_03/geometry/spherical_excess_logic.rs), [`geospatial_projection_logic.rs`](file:///home/bhisma/Documents/GitHub/Aerial-Analytics-Platform/src-tauri/src/modules/module_03/geometry/geospatial_projection_logic.rs), [`annotation_builder_logic.rs`](file:///home/bhisma/Documents/GitHub/Aerial-Analytics-Platform/src-tauri/src/modules/module_03/annotations/annotation_builder_logic.rs) (plus menambah doc comment `///` pada `vec_to_coordinate` & `to_polygon`), [`layer_state_logic.rs`](file:///home/bhisma/Documents/GitHub/Aerial-Analytics-Platform/src-tauri/src/modules/module_03/layers/layer_state_logic.rs), dan [`sp_result_logic.rs`](file:///home/bhisma/Documents/GitHub/Aerial-Analytics-Platform/src-tauri/src/modules/module_03/sp_result/sp_result_logic.rs).
   - **Konstanta `std::f64::consts`**: Mengganti `PI / 4.0` → `FRAC_PI_4` dan `PI / 2.0` → `FRAC_PI_2` di [`geospatial_projection_logic.rs`](file:///home/bhisma/Documents/GitHub/Aerial-Analytics-Platform/src-tauri/src/modules/module_03/geometry/geospatial_projection_logic.rs).

3. **Penghapusan Sisa Ketergantungan JSON Disk & Pemisahan Side-Effect I/O**
   - **Migrasi 100% siklus hidup ortho ke SQLite** di [`ortho_storage_io.rs`](file:///home/bhisma/Documents/GitHub/Aerial-Analytics-Platform/src-tauri/src/modules/module_03/ortho_source/ortho_storage_io.rs):
     - `update_ortho_image`, `get_ortho_cascade_summary` (`get_ortho_cascade_summary_with_conn`), `delete_ortho_image_single` (memakai transaksi SQLite `unchecked_transaction`), `reconcile_storage_layers` (`reconcile_storage_layers_in_dir` & `reconcile_storage_layers_with_conn`), dan `register_ortho_layer` kini sepenuhnya memakai tabel SQLite `layer` dan `annotation` (menghapus akses sisa ke `layers/{id}.json` dan `annotations/*.json`).
     - Menambahkan helper `update_layer_name` & `layer_exists` di [`layer_storage_io.rs`](file:///home/bhisma/Documents/GitHub/Aerial-Analytics-Platform/src-tauri/src/modules/module_03/layers/layer_storage_io.rs), serta `count_annotations_by_image_id` & `delete_annotations_by_image_id` di [`annotation_storage_io.rs`](file:///home/bhisma/Documents/GitHub/Aerial-Analytics-Platform/src-tauri/src/modules/module_03/annotations/annotation_storage_io.rs).
     - Memperbarui pembersihan unit test di [`image_pipeline.rs`](file:///home/bhisma/Documents/GitHub/Aerial-Analytics-Platform/src-tauri/src/modules/module_03/ortho_source/image_pipeline.rs) agar menghapus layer via SQLite `delete_saved_layer`.
   - **Pemisahan tegas pure logic vs filesystem/waktu**:
     - Memisahkan operasi `std::fs` dekoder JPEG/PNG dari `image_resampling_logic.rs` ke [`image_decoder_io.rs`](file:///home/bhisma/Documents/GitHub/Aerial-Analytics-Platform/src-tauri/src/modules/module_03/ortho_source/pipeline/image_decoder_io.rs) (diekspor di [`pipeline/mod.rs`](file:///home/bhisma/Documents/GitHub/Aerial-Analytics-Platform/src-tauri/src/modules/module_03/ortho_source/pipeline/mod.rs), diimpor oleh [`orchestrator_option_a.rs`](file:///home/bhisma/Documents/GitHub/Aerial-Analytics-Platform/src-tauri/src/modules/module_03/ortho_source/pipeline/orchestrator_option_a.rs)).
     - Memisahkan operasi `std::fs` pencari/pembaca world file & `.prj` dari [`world_file_parser_logic.rs`](file:///home/bhisma/Documents/GitHub/Aerial-Analytics-Platform/src-tauri/src/modules/module_03/ortho_source/world_file_parser_logic.rs) (`compute_world_file_envelope` murni tanpa `std::fs`) ke [`world_file_io.rs`](file:///home/bhisma/Documents/GitHub/Aerial-Analytics-Platform/src-tauri/src/modules/module_03/ortho_source/world_file_io.rs) (alias `world_file_reader` diperbarui di [`ortho_source/mod.rs`](file:///home/bhisma/Documents/GitHub/Aerial-Analytics-Platform/src-tauri/src/modules/module_03/ortho_source/mod.rs)).
     - Memindahkan efek samping `SystemTime::now()` dan pembentukan `created_at` dari [`drone_exif_logic.rs`](file:///home/bhisma/Documents/GitHub/Aerial-Analytics-Platform/src-tauri/src/modules/module_03/photos/drone_exif_logic.rs) (`parse_exif` menerima `id` dan `created_at` sebagai input eksplisit) ke handler command [`drone_photo_ipc_cmd.rs`](file:///home/bhisma/Documents/GitHub/Aerial-Analytics-Platform/src-tauri/src/modules/module_03/photos/drone_photo_ipc_cmd.rs).

4. **Perbaikan 3 Bug Regresi Tampilan Peta & Startup (Linux + Frontend)**
   - **Scope `assetProtocol` Linux ([`tauri.conf.json`](file:///home/bhisma/Documents/GitHub/Aerial-Analytics-Platform/src-tauri/tauri.conf.json))**: Mengubah `assetProtocol.scope` dari `["**/map_storage/**"]` menjadi `["$APPDATA/map_storage/**"]`. Pada Tauri v2 target Unix/Linux, `require_literal_leading_dot` bernilai `true` secara default sehingga glob `**` memblokir direktori `.local` (`~/.local/share/...`); `$APPDATA` diekspansi literal sehingga berkas display & thumbnail dapat dimuat tanpa error 403.
   - **Urutan startup backend ([`lib.rs`](file:///home/bhisma/Documents/GitHub/Aerial-Analytics-Platform/src-tauri/src/lib.rs))**: Memindahkan resolusi `app_data_dir()` dan `init_storage_root(app_data.join("map_storage"))` ke awal `.setup(...)` **sebelum** `acquire_global_instance_lock()` dan `cleanup_stale_import_jobs()` agar `.app.lock` dan `.jobs/` konsisten berada di `<app-data-dir>/map_storage/` (tidak jatuh ke fallback `/tmp/aerial-analytics-map-storage/`), sementara `reconcile_storage_layers()` tetap dijalankan setelah `init_global_db()`.
   - **Race condition `cachedStorageRoot` & refresh overlay frontend**: Menambahkan `subscribeStorageRoot` dan menahan resolusi URL Tauri saat `activeRoot` belum siap pada [`fieldResolution.ts`](file:///home/bhisma/Documents/GitHub/Aerial-Analytics-Platform/src/modules/module-03/lib/fieldResolution.ts) serta [`spatialLayerBuilder.ts`](file:///home/bhisma/Documents/GitHub/Aerial-Analytics-Platform/src/modules/module-03/lib/leaflet/spatialLayerBuilder.ts), lalu melacak URL aktif dan memanggil `existingOverlay.setUrl(resolvedUrl)` di [`SavedOrthoImageLayer.tsx`](file:///home/bhisma/Documents/GitHub/Aerial-Analytics-Platform/src/modules/module-03/organisms/SavedOrthoImageLayer.tsx).

---

### B. Audit Status Task & Sisa Pekerjaan Hingga Saat Ini

#### 1. Evaluasi Ulang Sisa Revisi dari Versi 1 (`#2`, `#3`, `#5`, `#6`)

| No  | Poin Revisi Lanjutan                                                                                                   | Status Terkini                        | Bukti / Catatan Teknis                                                                                                                                                                           |
| :-: | :--------------------------------------------------------------------------------------------------------------------- | :------------------------------------ | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| #2  | Pemahaman & catatan materi _lifetime_, _borrowing_, _side-effect_, dan _pure function_ pada Rust Modul 03              | **Selesai (Kode)** / Catatan Opsional | Seluruh `save_*` sudah meminjam `&T`, serta side-effect I/O/waktu dipisah ke `world_file_io.rs`, `image_decoder_io.rs`, dan `drone_photo_ipc_cmd.rs`.                                            |
| #3  | Pemetaan kegunaan setiap fungsi bawaan Rust yang dipakai (mis. `to_radians`, `sin`, `cos`, dll.)                       | **Belum dikerjakan**                  | Baru mencakup dokumentasi `f64::to_radians` & `f64::to_degrees` dari Revisi #4; daftar pemetaan fungsi standar lainnya (`sin`, `cos`, dll.) belum dibuat.                                        |
| #5  | Audit & pengurangan penggunaan `mut` di kode Rust Modul 03 serta perbandingan dengan `Clone` sesuai praktik fungsional | **Selesai**                           | `mut` dan `.clone()` dihilangkan dari `spherical_excess_logic`, `geospatial_projection_logic`, `annotation_builder_logic`, `layer_state_logic`, `sp_result_logic`, dan seluruh `save_*` storage. |
| #6  | Paralelisasi komputasi (piksel citra vs geometri kecil)                                                                | **Selesai (Selektif)**                | Rayon `.par_chunks_mut()` aktif di resampling piksel citra (`streaming_resampler_logic`, `image_resampling_logic`); geometri kecil sengaja tetap sekuensial.                                     |

#### 2. Item Lain yang Belum Dikerjakan / Sengaja Ditunda

- **Pengecualian berkas `ortho_source/` > 300 baris**: Berkas besar seperti `geotiff_reader_io.rs` sengaja belum dipecah demi menjaga stabilitas parsing GeoTIFF.
- **UX Auto-center peta untuk orthomosaic baru (Bug #4)**: `AutoCenterOnImages.tsx` baru memusatkan peta ke marker foto sesi Modul 1 (`image` SQLite), belum menggeser viewport otomatis ke koordinat orthomosaic yang baru diimpor jika berada di luar viewport default Kariangau (sengaja ditunda sesuai arahan).
- **Isu keamanan/teknis terbuka dari audit repositori**:
  - `delete_saved_image` di `ortho_storage_io.rs` masih menggabungkan argumen `category` ke path direktori legacy tanpa validasi `..`.
  - `cancel_import_job` di `ortho_import_ipc_cmd.rs` belum memanggil `require_primary_instance()`.
  - `inspect_geotiff_header` di `ortho_import_ipc_cmd.rs` belum membatasi direktori/ekstensi file input secara eksplisit.
  - Verifikasi biner rilis produksi (`tauri build`) di seluruh OS target belum diuji manual.

---

### C. Versi 2.1 — Penyelesaian Task #3 (Pemetaan Fungsi & Konstanta Bawaan Rust)

- **Dokumen Referensi Baru**: [`PEMETAAN_FUNGSI_BAWAAN_RUST.md`](file:///home/bhisma/Documents/GitHub/Aerial-Analytics-Platform/src/modules/module-03/docs/PEMETAAN_FUNGSI_BAWAAN_RUST.md) — memetakan seluruh fungsi, method, konstanta, dan trait pustaka standar Rust (`core` / `std`) yang terverifikasi dipakai pada kode produksi di 79 berkas `.rs` `src-tauri/src/modules/module_03/`, dikelompokkan dalam 5 kategori prioritas (Matematika/Konstanta `f64`, Iterator/Slice Fungsional, Konkurensi/Lock/RAII `Drop`, Filesystem/Path/I/O/Waktu, serta Koleksi/Trait/Combinator Error).
- **Doc-Comment Header (`//!`)**: Menambahkan atau melengkapi catatan fungsi bawaan Rust (`//!`) secara ringkas tanpa mengubah logika pada 13 berkas inti Modul 03 (`haversine_distance_logic.rs`, `spherical_excess_logic.rs`, `geospatial_projection_logic.rs`, `geometry_validation_logic.rs`, `annotation_builder_logic.rs`, `layer_state_logic.rs`, `streaming_resampler_logic.rs`, `image_resampling_logic.rs`, `db_io.rs`, `ipc_handler.rs`, `storage_utils.rs`, `process_instance_lock_io.rs`, dan `job_lifecycle_io.rs`).
- **Status Task #3 Diperbarui**: **Selesai** (menggantikan status `Belum dikerjakan` pada tabel evaluasi di atas).
