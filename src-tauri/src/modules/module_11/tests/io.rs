use std::fs;

use crate::modules::module_11::io::write_timestamped_file;

#[test]
fn writes_into_a_new_directory() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("exports");
    let path = write_timestamped_file(&dir, "plots", "geojson", "{}").unwrap();
    assert!(path.starts_with(&dir));
    assert!(path
        .file_name()
        .unwrap()
        .to_string_lossy()
        .starts_with("plots_"));
    assert_eq!(fs::read_to_string(path).unwrap(), "{}");
}
