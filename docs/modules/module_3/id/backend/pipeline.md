# Alur Kerja & Konkurensi Backend: Modul 03

Dokumen ini merinci pipeline operasional, supervisor konkurensi latar belakang, dan mekanisme rekonsiliasi filesystem yang diimplementasikan di dalam backend **Modul 03 (Aerial Image Map Explorer)**.

---

## 1. Storage to Frontend Pipeline (Read Direction)

Pipeline pembacaan mengalirkan entitas disk yang tersimpan ke dalam memori secara aman dan meneruskannya melintasi batas Tauri IPC tanpa menimbulkan risiko kepanikan (panic) aplikasi akibat data yang rusak:

```text
[ Penyimpanan Disk: map_storage/ ]
           |
           | 1. fs::read_dir() / fs::read_to_string()
           v
[ Pembaca Submodul (reader.rs / store.rs) ]
           |
           +---> JSON Valid?
           |     YA    -> Deserialisasi ke struct domain (misal SpatialResultItem)
           |     TIDAK -> Tangkap error, tandai is_corrupted = true, isolasi error
           |
           v
[ Sinkronisasi Cache Memori (state.rs: Module03State) ]
           |
           | 2. RwLock::write() -> Memperbarui cache pencarian in-memory
           v
[ Handler Perintah Tauri (commands.rs) ]
           |
           | 3. Serialisasi ke serde_json::Value
           v
[ Penerima IPC Frontend (invokeMap) ]
```

---

## 2. Frontend to Storage Pipeline (Write & Mutate Direction)

Setiap mutasi state menerapkan kebijakan Write-Through yang ketat dengan penggantian filesystem secara atomik:

```text
[ Payload Mutasi Frontend (Permintaan IPC) ]
                       |
                       | 1. Handler IPC di commands.rs
                       v
[ Verifikasi Kunci Instans Utama ]
                       |
                       +---> Apakah Proses Utama? (instance_lock::require_primary_instance)
                       |     TIDAK -> Kembalikan Err(CommandError: ACCESS_DENIED)
                       |     YA    -> Lanjutkan
                       v
[ Validasi Parameter & Geometri ]
  - Verifikasi rentang koordinat WGS84 (-90..90, -180..180)
  - Verifikasi batas atas ukuran JSON (<= 64 KB untuk anotasi/AOI)
                       |
                       v
[ Persistensi Disk Atomik (write_atomic) ]
  - Tulis payload ke buffer efemeral: temp_{uuid}.tmp
  - Flush buffer berkas sistem operasi (sync_all)
  - Penggantian nama atomik: temp_{uuid}.tmp -> target.json
                       |
                       v
[ Pembaruan Cache Memori (state.rs) ]
  - Dapatkan kunci tulis pada Arc<RwLock<HashMap<...>>>
  - Masukkan entitas yang telah berkomitmen
                       |
                       v
[ Kembalikan Payload Sukses melintasi IPC ]
```

---

## 3. Dual-Mode Orthomosaic Ingestion Pipeline

Mengimpor ortomosaik aerial dibagi menjadi dua mode tergantung pada kebutuhan pengguna:

```text
[ Pengguna Memilih Berkas GeoTIFF di UI ]
                       |
                       v
[ inspect_geotiff_header() ]
  - Validasi tag cepat (lebar, tinggi, kedalaman bit, kode CRS)
  - Konversi bounds dari UTM / CRS terproyeksi ke WGS84
                       |
                       v
[ Pengguna Memilih Mode A atau Mode B di OrthoUploadModal ]
                       |
       +---------------+---------------+
       |                               |
       v                               v
[ Mode A: Fast Copy ]       [ Mode B: Auto Tiling ]
  - Salin asli ke images/     - Alokasikan job_id & CancellationToken
  - Simpan ke `ortho_image`   - Catat status awal di SQLite `import_job`
  - Daftar `layer` (ACID)     - Spawn worker thread asinkron
  - Selesai dalam < 500 ms    - Dekode & encode display PNG/JPG
                              - Perbarui progres tahap di SQLite `import_job`
                              - Commit `ortho_image` + `layer` + `import_job` (ACID)
```

---

## 4. Startup Storage Reconciliation & Auto-Heal

Saat backend diinisialisasi, `ortho_source::store::reconcile_storage_layers()` melakukan audit antara SQLite (`aerial.db`) dan aset biner di `map_storage/images/`:

1. **Migrasi Satu-Kali & Pembersihan JSON Legacy**:
   - Jika masih ada `meta.json` / `metadata.json` dari versi lama, datanya dipindahkan ke tabel SQLite `ortho_image` (`INSERT OR IGNORE`) lalu berkas JSON lama dihapus dari disk.
2. **Penyelesaian Karantina (`.trash_*`)**:
   - Memindai sisa direktori `.trash_{id}_{timestamp}`.
   - Jika baris `ortho_image` atau `layer` masih ada di SQLite, memulihkan folder karantina kembali ke `images/{id}/`.
   - Jika sudah terhapus di SQLite, menghapus folder karantina secara permanen.
3. **Auto-Heal Layer Hilang (Kasus A)**:
   - Jika ada baris di tabel SQLite `ortho_image` yang belum memiliki entri di tabel `layer`, membuat ulang baris layer raster default di SQLite.
4. **Pembersihan Layer Yatim (Kasus B)**:
   - Jika baris raster di tabel SQLite `layer` tidak lagi memiliki baris di `ortho_image` maupun berkas di `images/result_image/`, menghapus baris layer yatim untuk mencegah layer hantu di Leaflet.

---

## 5. Process Concurrency & Instance Locking Pipeline

```text
Peluncuran Aplikasi (run di lib.rs)
         |
         v
Periksa map_storage/.app.lock
         |
         +---> Berkas lock TIDAK ada?
         |     Klaim kunci -> Tulis PID OS saat ini -> Menjadi UTAMA (PRIMARY).
         |
         +---> Berkas lock ada?
               |
               +---> Apakah proses PID benar-benar aktif berjalan?
                     TIDAK (Stale Lock) -> Timpa dengan PID saat ini -> Menjadi UTAMA.
                     YA -> Tandai instans sebagai SEKUNDER (Mode Baca-Saja).
```
