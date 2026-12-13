//! Unit tests Diesel ORM untuk layanan persistensi konfigurasi layer (`layer_storage_io`).

use crate::modules::module_03::layers::layer_state_struct::LayerState;
use crate::modules::module_03::layers::layer_storage_io::{
    delete_saved_layer, get_saved_layers, layer_exists, save_layer,
};
use crate::modules::module_03::tests::open_in_memory_orm_db;

#[test]
fn test_layer_sqlite_crud() {
    let mut conn = open_in_memory_orm_db();

    let state = LayerState {
        layer_id: "layer_ortho_1".to_string(),
        layer_name: "Balikpapan Ortho".to_string(),
        category: "raster".to_string(),
        is_visible: true,
        opacity: 0.8,
        z_index: 2,
        source_type: Some("raster".to_string()),
        source_id: Some("ortho_001".to_string()),
    };

    save_layer(&mut conn, &state).expect("save layer");

    let layers = get_saved_layers(&mut conn).expect("get layers");
    assert_eq!(layers.len(), 1);
    assert_eq!(layers[0].layer_name, "Balikpapan Ortho");
    assert!(layers[0].is_visible);
    assert_eq!(layers[0].z_index, 2);
    assert!(layer_exists(&mut conn, "layer_ortho_1").expect("exists"));

    let deleted = delete_saved_layer(&mut conn, "layer_ortho_1").expect("delete layer");
    assert!(deleted);
    assert!(get_saved_layers(&mut conn)
        .expect("get layers empty")
        .is_empty());
}
