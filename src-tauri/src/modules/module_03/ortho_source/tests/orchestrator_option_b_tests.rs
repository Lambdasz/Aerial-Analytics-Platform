//! Unit test integrasi untuk orkestrator impor Opsi B (GeoTIFF dengan transparansi border hitam).

use std::fs;

use crate::modules::module_03::db_io::with_global_db_connection;
use crate::modules::module_03::ortho_source::job_manager::CancellationToken;
use crate::modules::module_03::ortho_source::pipeline::execute_import_option_b;
use crate::modules::module_03::ortho_source::store::{
    delete_ortho_db_records_with_conn, get_images_dir,
};
use crate::modules::module_03::ortho_source::types::ImportDualModePayload;
use crate::modules::module_03::tests::ensure_test_global_orm_db;

#[test]
fn test_import_option_b_with_black_border_transparency() {
    let tiff_path = std::path::Path::new(r"C:\Users\x0776\Downloads\600fcc9055481e0005e312a1.tif");
    if !tiff_path.exists() {
        return;
    }
    ensure_test_global_orm_db();

    let job_id = format!("job_test_trans_{}", chrono::Utc::now().timestamp_millis());
    let payload = ImportDualModePayload {
        mode: "B".to_string(),
        file_path: tiff_path.to_string_lossy().to_string(),
        save_original: false,
        manual_bounds: None,
        custom_filename: Some("Test Transparent GeoTIFF".to_string()),
    };

    let result = execute_import_option_b(&job_id, payload, CancellationToken::new())
        .expect("Eksekusi Opsi B dengan transparansi harus berhasil");

    assert_eq!(
        result.extension, "png",
        "Format display harus PNG dengan transparansi"
    );
    assert!(
        result.display_size_bytes.unwrap() <= 10 * 1024 * 1024,
        "Ukuran PNG harus <= 10 MiB"
    );

    let image_dir = get_images_dir().join(&result.id);
    let display_png = image_dir.join("display.png");
    assert!(display_png.exists(), "Berkas display.png harus ada");
    assert!(
        !image_dir.join("meta.json").exists(),
        "Tidak boleh menulis meta.json legacy"
    );
    assert!(
        !image_dir.join("metadata.json").exists(),
        "Tidak boleh menulis metadata.json legacy"
    );

    let img = image::open(&display_png)
        .expect("Gagal membuka display.png")
        .to_rgba8();
    let corner_px = img.get_pixel(0, 0);
    assert_eq!(
        corner_px[3], 0,
        "Piksel sudut (0,0) harus memiliki Alpha = 0 (transparan)"
    );

    let _ = fs::remove_dir_all(&image_dir);
    let _ = with_global_db_connection(|conn| {
        let _ = delete_ortho_db_records_with_conn(conn, &result.id)?;
        Ok(())
    });
}
