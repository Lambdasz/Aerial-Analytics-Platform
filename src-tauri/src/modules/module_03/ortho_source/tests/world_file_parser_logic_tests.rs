use crate::modules::module_03::error::OrthoImportError;
use crate::modules::module_03::ortho_source::import_raster::world_file_parser_logic::compute_world_file_envelope;

#[test]
fn test_world_file_rotation_tolerance_accepts_small_roundoff() {
    let content = "0.00001\n0.0000005\n-0.0000003\n-0.00001\n106.8\n-6.2\n";
    let res = compute_world_file_envelope(content, None, 100, 100);
    assert!(
        res.is_ok(),
        "Roundoff kecil (5e-7, -3e-7) harus ditoleransi: {:?}",
        res.err()
    );
}

#[test]
fn test_world_file_rotation_tolerance_rejects_large_rotation() {
    let content = "0.00001\n0.05\n-0.05\n-0.00001\n106.8\n-6.2\n";
    let res = compute_world_file_envelope(content, None, 100, 100);
    assert!(
        res.is_err(),
        "Rotasi besar (0.05) harus ditolak dengan RotasiTidakDidukung"
    );
    match res.unwrap_err() {
        OrthoImportError::RotasiTidakDidukung(_) => {}
        other => panic!(
            "Harus mengembalikan RotasiTidakDidukung, bukan: {:?}",
            other
        ),
    }
}
