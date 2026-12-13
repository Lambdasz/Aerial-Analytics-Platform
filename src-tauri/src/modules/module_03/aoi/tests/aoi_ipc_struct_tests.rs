//! Serialization/deserialization unit tests for Area of Interest IPC DTOs (`aoi_ipc_struct`).

use crate::modules::module_03::aoi::aoi_ipc_struct::SaveAoiRequest;

#[test]
fn test_save_aoi_request_deserializes_flat_camel_case_dto() {
    let json = r#"{
        "aoiId": "aoi_001",
        "projectId": "proj_1",
        "sessionId": "sess_1",
        "name": "Blok A",
        "aoiType": "Sawit",
        "polygon": [[[116.833, -1.270], [116.834, -1.270], [116.834, -1.271], [116.833, -1.270]]],
        "createdAt": "2026-11-29T00:00:00Z"
    }"#;
    let req: SaveAoiRequest = serde_json::from_str(json).expect("valid flat SaveAoiRequest");
    assert_eq!(req.aoi_id, "aoi_001");
    assert_eq!(req.project_id.as_deref(), Some("proj_1"));
    assert_eq!(req.session_id.as_deref(), Some("sess_1"));
    assert_eq!(req.name, "Blok A");
}
