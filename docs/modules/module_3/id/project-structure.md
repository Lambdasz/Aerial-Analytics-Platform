# Struktur Proyek: Modul 03 (Aerial Image Map Explorer)

Dokumen ini menyediakan inventarisasi struktural komprehensif seluruh berkas, folder, dan jalur penyimpanan yang terkait dengan **Modul 03 (Aerial Image Map Explorer)**.

---

## 1. Backend Rust Source Tree (`src-tauri/src/modules/module_03/`)

Kode sumber backend untuk Modul 03 diorganisir secara modular di bawah `src-tauri/src/modules/module_03/`. Logika bisnis dipartisi ke dalam submodul domain terdedikasi:

```text
src-tauri/src/modules/module_03/
├── mod.rs                        # Modul fasad utama, deklarasi submodul, dan pub use re-export
├── storage.rs                    # Primitif penyimpanan filesystem langsung dan inisialisasi folder
├── storage_commands.rs           # Fasad perintah Tauri IPC yang diekspor ulang untuk operasi storage
├── storage_utils.rs              # Utilitas resolusi path (get_storage_root, sanitize_filename)
├── error.rs                      # Definisi enum MapControllerError dan OrthoImportError
├── state.rs                      # Cache in-memory write-through Module03State dan sinkronisasi
├── types.rs                      # Struct Rust bersama yang digunakan lintas domain Modul 03
├── aoi/                          # Domain Area of Interest (AOI)
│   ├── mod.rs                    # Definisi submodul dan ekspor publik
│   ├── commands.rs               # Handler perintah Tauri IPC untuk operasi AOI
│   ├── store.rs                  # Persistensi filesystem, CRUD, dan kalkulasi ulang metrik
│   ├── types.rs                  # Struct data AOI (AoiPolygon, AoiFeature, AoiMetrics)
│   └── builder.rs                # Konstruksi poligon geometris murni dan perhitungan metrik
├── annotations/                  # Domain Anotasi Spasial
│   ├── mod.rs                    # Definisi submodul dan ekspor publik
│   ├── commands.rs               # Handler perintah Tauri IPC untuk anotasi
│   ├── store.rs                  # Persistensi filesystem untuk anotasi di map_storage/annotations/
│   └── types.rs                  # AnnotationFeature, AnnotationProperties, dan bentuk GeoJSON
├── geometry/                     # Perhitungan & validasi Geometri Geospasial
│   ├── mod.rs                    # Definisi submodul, ekspor, dan unit test
│   ├── calculations.rs           # Luas Shoelace, keliling geodesik, dan matematika titik tengah
│   └── validation.rs             # Validator rentang koordinat WGS84 dan topologi poligon
├── layers/                       # Metadata Map Layer dan state visualisasi
│   ├── mod.rs                    # Definisi submodul dan ekspor publik
│   ├── commands.rs               # Handler perintah Tauri IPC untuk state layer
│   ├── store.rs                  # Persistensi filesystem untuk layer di map_storage/layers/
│   ├── types.rs                  # LayerState, LayerType, dan properti tampilan
│   └── pure.rs                   # Fungsi transformasi murni pada koleksi layer
├── ortho_source/                 # Mesin GeoTIFF ortomosaik & pembuatan tile raster
│   ├── mod.rs                    # Definisi submodul dan ekspor publik
│   ├── commands.rs               # Perintah Tauri IPC untuk impor orto, daftar, dan inspeksi
│   ├── ortho_storage_io.rs       # Manajemen direktori biner citra, SQLite `ortho_image`, dan cascade delete
│   ├── types.rs                  # StoredImageMetadata, ImportDualModePayload, JobRecord
│   ├── instance_lock.rs          # Kunci konkurensi proses (.app.lock) dan pengawal single-instance
│   ├── job_manager.rs            # Pelacakan job latar belakang aktif dan registri CancellationToken
│   ├── geotiff_reader.rs         # Parsing header GeoTIFF murni Rust, tag, dan deteksi CRS
│   ├── projection.rs             # Matematika konversi koordinat UTM ke WGS84
│   ├── tiler.rs                  # Generator tile piramida mendalam (tingkat zoom 10-18)
│   └── image_pipeline.rs         # Supervisor impor latar belakang asinkron untuk ingesti dual-mode
├── photos/                       # Domain penanda foto tangkapan drone
│   ├── mod.rs                    # Definisi submodul dan ekspor publik
│   ├── commands.rs               # Perintah Tauri IPC untuk daftar penanda foto
│   ├── store.rs                  # Pembaca filesystem untuk foto drone
│   └── types.rs                  # PhotoMetadata, DroneImageMetadata, koordinat GPS
└── sp_result/                    # Domain inspeksi Hasil Spasial
    ├── mod.rs                    # Definisi submodul dan ekspor publik
    ├── commands.rs               # Perintah Tauri IPC untuk CRUD hasil analisis spasial
    ├── types.rs                  # SpatialResultItem, FeatureEditPayload, DisplayPreference
    ├── reader.rs                 # Pemindaian disk, parsing JSON, dan ingesti pohon direktori
    ├── writer.rs                 # Serialisasi atomik dan penulisan disk untuk hasil analisis
    ├── patch.rs                  # Penambalan properti in-place, preferensi tampilan, dan sinkronisasi foto
    └── cleanup.rs                # Manajemen karantina (.trash_*) dan penghapusan bertingkat
```

### Purpose of Backend Files

| Directory / File      | Domain / Scope      | Responsibilities & Architectural Role                                              |
| :-------------------- | :------------------ | :--------------------------------------------------------------------------------- |
| `mod.rs`              | Fasad Utama         | Mendeklarasikan 10 submodul, menerapkan lint crate, dan mengekspos API publik      |
| `storage.rs`          | Primitif Storage    | Memastikan pembuatan direktori akar storage (`aois/`, `images/`, dll.)             |
| `storage_commands.rs` | Fasad IPC           | Mengekspos `get_storage_root_path` dan mengekspor ulang command domain storage     |
| `storage_utils.rs`    | Resolusi Path       | Menghitung akar penyimpanan kanonikal dan menyaring path yang tidak aman           |
| `error.rs`            | Pemodelan Error     | Memetakan error domain ke `CommandError` lintas batas Tauri IPC                    |
| `state.rs`            | Cache Memori        | Cache thread-safe `Arc<RwLock<HashMap>>` dengan sinkronisasi write-through ke disk |
| `types.rs`            | Model Bersama       | Struct dasar bersama (misalnya `ImportBoundsPayload`)                              |
| `aoi/*`               | Submodul AOI        | Membuat, menghitung ulang metrik, memvalidasi, dan menyimpan poligon AOI pengguna  |
| `annotations/*`       | Anotasi             | Mengelola anotasi vektor (titik, garis, poligon) dengan batasan ukuran 64 KB       |
| `geometry/*`          | Matematika Geometri | Perhitungan murni untuk luas geodesik, keliling, dan kotak pembatas (bounds)       |
| `layers/*`            | State Layer         | Mengontrol visibilitas layer, opasitas, dan persistensi urutan tumpukan layer      |
| `ortho_source/*`      | Ortomosaik          | Validasi GeoTIFF, pemotongan tile dual-mode, pelacakan job, dan lock proses        |
| `photos/*`            | Foto Drone          | Menginspeksi dan mendaftarkan penanda titik tangkapan foto drone ber-geotag        |
| `sp_result/*`         | Hasil Spasial       | Memuat hasil deteksi/klasifikasi, menambal properti, dan menyinkronkan foto        |

---

## 2. Frontend React Source Tree (`src/modules/module-03/`)

Aplikasi frontend untuk Modul 03 berada di dalam `src/modules/module-03/`, terstruktur ketat mengikuti prinsip **Desain Atomik**:

```text
src/modules/module-03/
├── index.ts                      # Titik masuk modul yang mengekspor ulang komponen utama dan hook
├── REQUIREMENTS.md               # Spesifikasi kebutuhan fitur
├── RULES_MAP_FR.md               # Panduan pengkodean frontend (Leaflet, state, desain atomik)
├── atoms/                        # Primitif UI atomik terkecil
│   └── StatusBadge.tsx           # Lencana status yang menampilkan status online, aktif, atau sinkron
├── molecules/                    # Komposisi komponen UI sederhana
│   ├── AoiCardItem.tsx           # Kartu AOI individual di sidebar dengan aksi zoom/hapus
│   ├── AoiCreateForm.tsx         # Formulir inline untuk memberi nama dan gaya draf poligon AOI
│   ├── AoiDetailModal.tsx        # Modal yang menampilkan metrik rinci (luas, keliling, koordinat)
│   ├── DeleteAoiDialog.tsx       # Dialog konfirmasi untuk penghapusan AOI
│   ├── DeleteConfirmDialog.tsx   # Dialog konfirmasi generik untuk tindakan destruktif
│   ├── EditAoiModal.tsx          # Modal untuk mengedit nama dan properti AOI yang ada
│   ├── EditSpResultModal.tsx     # Editor komprehensif untuk hasil spasial dan sinkronisasi foto
│   ├── FeatureDetailCard.tsx     # Kartu inspektor properti fitur di sidebar
│   ├── LayerCardItem.tsx         # Item layer di sidebar dengan sakelar visibilitas/opasitas
│   ├── MapSearchBar.tsx          # Kolom pencarian input untuk menemukan koordinat atau fitur
│   ├── MeasureResultCard.tsx     # Kartu melayang yang menampilkan pengukuran jarak/luas aktif
│   ├── OrthoCardItem.tsx         # Kartu ortomosaik yang menampilkan thumbnail, dimensi, dan aksi
│   ├── OrthoDeleteModal.tsx      # Modal ringkasan penghapusan cascade dan konfirmasi
│   ├── OrthoDetailModal.tsx      # Penampil metadata teknis untuk berkas ortomosaik
│   ├── OrthoEditModal.tsx        # Modal untuk menyesuaikan nama dan bounds citra ortomosaik
│   ├── OrthoUploadModal.tsx      # Modal dual-mode untuk mengunggah dan memotong tile ortomosaik
│   ├── PhotoCardItem.tsx         # Kartu thumbnail untuk foto drone ber-geotag individual
│   ├── ResultPhoto.tsx           # Komponen gambar terstandarisasi dengan penanganan fallback
│   └── SpatialResultItem.tsx     # Node pohon yang merepresentasikan layer hasil analisis spasial
├── organisms/                    # Bagian UI kompleks yang tersusun dari molekul dan atom
│   ├── AoiToolbar.tsx            # Toolbar kiri yang mengelola pembuatan AOI, daftar, dan alat bantu
│   ├── DrawingControlBar.tsx     # Lapisan kontrol gambar Geoman untuk kanvas peta
│   ├── ImageGallerySidebar.tsx   # Panel sidebar penelusuran foto hasil tangkapan drone ber-geotag
│   ├── LayerManager.tsx          # Hierarki layer, slider opasitas, dan daftar anotasi
│   ├── ManagedMapLayers.tsx      # Perender layer Leaflet deklaratif untuk vektor dan raster
│   ├── MapCanvas.tsx             # Kontainer peta interaktif Leaflet dan pengaturan tile
│   ├── MapLeftPanel.tsx          # Kontainer sidebar kiri bertab (AOI, Layer, Hasil, Orto)
│   ├── MapViewControlBar.tsx     # Toolbar peta melayang (zoom, pusatkan, ukur, peta dasar)
│   ├── OrthoImportPanel.tsx      # Panel unggah ortomosaik dan pemantau progres job
│   ├── SpatialResultDetail.tsx   # Tampilan inspeksi rinci untuk hasil spasial yang dipilih
│   └── SpatialResultTree.tsx     # Tampilan pohon hierarkis hasil klasifikasi spasial
├── pages/                        # Komposisi tingkat halaman
│   └── MapPage.tsx               # Halaman utama yang memuat kanvas peta, kontrol, dan laci kiri
├── hooks/                        # Custom hook React yang membungkus state dan efek samping
│   ├── useAOI.ts                 # Hook siklus hidup state lengkap untuk poligon Area of Interest
│   ├── useAnnotations.ts         # Hook yang mengelola anotasi vektor buatan pengguna
│   ├── useImageMarkers.ts        # Hook yang memuat dan menyimpan cache titik GPS foto drone
│   ├── useLeafletGeoman.ts       # Hook integrasi yang menghubungkan event toolbar Leaflet-Geoman
│   └── useSpatialResultLayers.ts # Hook yang mengambil, memformat, dan mengaktifkan hasil spasial
├── services/                     # Lapisan abstraksi IPC dan jaringan
│   ├── api.ts                    # 38 fungsi bertipe yang membungkus pemanggilan Tauri invokeMap
│   └── error.ts                  # Pembungkus invokeMap terstandarisasi dan normalisasi error
├── types/                        # Antarmuka domain TypeScript dan definisi tipe
│   ├── aoi.ts                    # Definisi entitas AOI dan geometri
│   ├── index.ts                  # Re-export terpusat untuk semua tipe
│   ├── layers.ts                 # Antarmuka LayerState, LayerType, dan visibilitas
│   ├── map.ts                    # Konfigurasi bounds, koordinat, dan tampilan peta Leaflet
│   ├── ortho.ts                  # Metadata ortomosaik, payload unggah, dan rekaman job
│   └── spatialResult.ts          # Hasil spasial, properti fitur, dan gaya tampilan
├── lib/                          # Fungsi pembantu algoritmik murni dan utilitas
│   ├── aoiCalculations.ts        # Matematika luas, keliling, dan bounding box di sisi client
│   ├── fieldResolution.ts        # Resolusi atribut, penamaan tampilan, dan resolusi URL gambar
│   ├── geoJson.ts                # Normalisasi GeoJSON dan konversi koordinat
│   ├── measurement.ts            # Perhitungan pengukuran dinamis selama proses menggambar
│   ├── popupBuilder.ts           # Pembangun popup HTML untuk penanda peta dan poligon
│   └── leaflet/                  # Pembangun geometri khusus Leaflet
│       ├── aoiLayerBuilder.ts    # Merender lapisan poligon Leaflet interaktif untuk AOI
│       └── spatialLayerBuilder.ts # Mengonversi fitur GeoJSON menjadi layer vektor Leaflet bergaya
├── config/                       # Konfigurasi statis
│   └── mapConfig.ts              # Penyedia tile basemap (OSM, Satelit) dan zoom bawaan
├── store/                        # Penyimpan state lintas komponen
│   └── ImageSyncContext.tsx      # Penyedia konteks penyorotan gambar aktif yang tersinkronisasi
└── docs/                         # Spesifikasi internal dan dokumen referensi
    ├── Proyek.md                 # Salinan spesifikasi proyek PBL 2026
    ├── README_UMUM.md            # Gambaran umum visualisasi aerial
    └── README_modul3.md          # Catatan teknis kebutuhan Modul 03
```

### Purpose of Frontend Categories

| Folder / Layer | Responsibility         | Key Rules & Constraints                                            |
| :------------- | :--------------------- | :----------------------------------------------------------------- |
| `atoms/`       | Elemen UI dasar        | Bersifat stateless murni; menerima props dan merender UI           |
| `molecules/`   | Gabungan dari atom     | Berfokus pada satu tugas (misal kartu item, formulir modal)        |
| `organisms/`   | Komponen gabungan      | Mengoordinasikan hook state dengan molekul anak; memancarkan aksi  |
| `pages/`       | Tata letak halaman     | Menyusun organisme menjadi alur kerja layar penuh yang responsif   |
| `hooks/`       | Bisnis & State Peta    | Membungkus state React, callback termemoize, dan panggilan IPC     |
| `services/`    | Transportasi Tauri IPC | Semua komunikasi diarahkan melalui `invokeMap` di dalam `error.ts` |
| `lib/`         | Algoritma Murni        | Fungsi utilitas deterministik tanpa elemen UI atau efek samping    |

---

## 3. Arsitektur Penyimpanan (SQLite `aerial.db` + Aset Biner `map_storage/`)

Seluruh metadata terstruktur, vektor, konfigurasi layer, dan riwayat job Modul 03 disimpan di database relasional **SQLite (`<app-data-dir>/aerial.db`)** melalui **Diesel ORM** (mode `WAL`, `PRAGMA foreign_keys = ON`). **Tidak ada persistent storage berbasis berkas JSON di disk.**

Direktori biner `<app-data-dir>/map_storage/` (override: `AAP_STORAGE_DIR`) hanya menampung berkas biner citra dan berkas kunci proses:

```text
<app-data-dir>/
├── aerial.db                     # Database SQLite utama (8 tabel Modul 03: aoi, annotation, layer,
│                                 # photo, sp_result, sp_result_feature, ortho_image, import_job)
└── map_storage/
    ├── .app.lock                 # Berkas kunci kontrol konkurensi single-instance (PID aktif)
    └── images/                   # Direktori penyimpanan berkas biner raster ortomosaik
        ├── {image_id}/           # Folder aset biner untuk satu citra ortomosaik
        │   ├── original.{ext}    # Berkas asli (opsional, jika save_original = true)
        │   └── display.{png|jpg} # Pratinjau display optimal WebGL/Leaflet
        ├── result_image/         # Foto hasil analitik non-georeferensi untuk galeri
        ├── .staging_{job_id}/    # Folder staging RAII sementara (dibersihkan otomatis jika gagal/crash)
        └── .trash_{id}_{ts}/     # Folder karantina 2-fase sementara saat penghapusan citra
```

### Matriks Kepemilikan & Siklus Hidup Penyimpanan

| Target Penyimpanan              | Media / Format       | Produsen (Writer)               | Konsumen (Reader)               | Aturan Retensi & Siklus Hidup                                                     |
| :------------------------------ | :------------------- | :------------------------------ | :------------------------------ | :-------------------------------------------------------------------------------- |
| `aerial.db` → `aoi`             | SQLite (Diesel ORM)  | `aoi_storage_io.rs`             | `aoi_storage_io.rs`, UI         | Disimpan/diperbarui via upsert; dihapus saat aksi pengguna                        |
| `aerial.db` → `annotation`      | SQLite (Diesel ORM)  | `annotation_storage_io.rs`      | `annotation_storage_io.rs`, UI  | Disimpan/diperbarui via upsert; ikut terhapus cascade saat citra terikat dihapus  |
| `aerial.db` → `layer`           | SQLite (Diesel ORM)  | `layer_storage_io.rs`, `ortho`  | `layer_storage_io.rs`, UI       | Disinkronkan transaksional dengan `ortho_image` & `sp_result`; auto-heal startup  |
| `aerial.db` → `photo` & `image` | SQLite (Diesel ORM)  | `drone_photo_storage_io.rs`, M1 | `drone_photo_storage_io.rs`, UI | Menggabungkan citra geotagged Modul 1 dan foto mandiri Modul 3                    |
| `aerial.db` → `sp_result*`      | SQLite (Diesel ORM)  | `sp_result/sqlite_store.rs`     | `sp_result/sqlite_store.rs`, UI | Transaksi ACID untuk header layer + seluruh fitur; mendukung edit atribut manual  |
| `aerial.db` → `ortho_image`     | SQLite (Diesel ORM)  | `ortho_storage_io.rs`, pipeline | `ortho_storage_io.rs`, clipper  | Menyimpan metadata operasional, bounds WGS84, dan arsip `technical_metadata`      |
| `aerial.db` → `import_job`      | SQLite (Diesel ORM)  | `job_lifecycle_io.rs`, pipeline | `ortho_import_ipc_cmd.rs`, UI   | Retensi 20 job terbaru; status `running` otomatis diubah jadi `interrupted` crash |
| `map_storage/.app.lock`         | Teks (PID)           | `process_instance_lock_io.rs`   | Semua instans                   | Dibuat saat peluncuran; mencegah konflik tulis antar-jendela                      |
| `map_storage/images/{id}/*`     | Biner (TIFF/PNG/JPG) | `orchestrator_option_{a,b}.rs`  | Leaflet, `clipper.rs`           | Staging atomik saat impor; karantina 2-fase (`.trash_*`) saat hapus               |
