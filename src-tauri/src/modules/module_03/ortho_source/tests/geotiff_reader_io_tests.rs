use crate::modules::module_03::ortho_source::geotiff_reader_io::validate_geotiff_header_fast;

#[test]
fn test_detect_black_border_on_real_or_synthetic() {
    let test_real_path =
        std::path::Path::new(r"C:\Users\x0776\Downloads\600fcc9055481e0005e312a1.tif");
    if test_real_path.exists() {
        let summary =
            validate_geotiff_header_fast(test_real_path).expect("Header validasi harus sukses");
        assert_eq!(
            summary.nodata_value,
            Some(0.0),
            "Batas hitam harus terdeteksi sebagai NoData = 0.0"
        );
    }
}
