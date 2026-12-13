//! Unit tests murni (zero I/O) untuk isolasi `project_id` & `session_id` (`session_scope_logic`).

use std::collections::HashSet;

use crate::modules::module_03::session_scope_logic::{
    filter_scoped_entities, normalize_scope_query, resolve_persisted_scope,
};

#[derive(Debug, Clone, PartialEq, Eq)]
struct StubEntity {
    id: &'static str,
    project_id: Option<&'static str>,
    session_id: Option<&'static str>,
}

fn archived(ids: &[&str]) -> HashSet<String> {
    ids.iter().map(|s| (*s).to_string()).collect()
}

#[test]
fn test_normalize_scope_query_trims_and_nullifies_blank() {
    let q = normalize_scope_query(Some("  proj_1  "), Some("   "), false, false);
    assert_eq!(q.project_id.as_deref(), Some("proj_1"));
    assert_eq!(q.session_id, None);
    assert!(!q.project_level_only);
    assert!(!q.include_archived);
}

#[test]
fn test_resolve_persisted_scope_preserves_existing_on_edit() {
    assert_eq!(
        resolve_persisted_scope(None, Some("  "), Some("proj_1"), Some("ses_1")),
        (Some("proj_1".to_string()), Some("ses_1".to_string()))
    );
    assert_eq!(
        resolve_persisted_scope(Some("proj_2"), Some("ses_2"), Some("proj_1"), Some("ses_1")),
        (Some("proj_2".to_string()), Some("ses_2".to_string()))
    );
}

#[test]
fn test_project_isolation_excludes_other_projects_and_legacy_null() {
    let items = vec![
        StubEntity {
            id: "a1",
            project_id: Some("p1"),
            session_id: Some("s1"),
        },
        StubEntity {
            id: "a2",
            project_id: Some("p2"),
            session_id: Some("s2"),
        },
        StubEntity {
            id: "legacy",
            project_id: None,
            session_id: None,
        },
    ];
    let query = normalize_scope_query(Some("p1"), None, false, false);
    let kept = filter_scoped_entities(items, &query, &archived(&[]), |e| {
        (e.project_id, e.session_id)
    });
    let ids: Vec<&str> = kept.iter().map(|e| e.id).collect();
    assert_eq!(ids, vec!["a1"]);
}

#[test]
fn test_single_session_scope_filters_exact_session() {
    let items = vec![
        StubEntity {
            id: "s1_item",
            project_id: Some("p1"),
            session_id: Some("s1"),
        },
        StubEntity {
            id: "s2_item",
            project_id: Some("p1"),
            session_id: Some("s2"),
        },
        StubEntity {
            id: "proj_level",
            project_id: Some("p1"),
            session_id: None,
        },
    ];
    let query = normalize_scope_query(Some("p1"), Some("s1"), false, false);
    let kept = filter_scoped_entities(items, &query, &archived(&[]), |e| {
        (e.project_id, e.session_id)
    });
    let ids: Vec<&str> = kept.iter().map(|e| e.id).collect();
    assert_eq!(ids, vec!["s1_item"]);
}

#[test]
fn test_all_active_sessions_excludes_archived_and_keeps_project_level() {
    let items = vec![
        StubEntity {
            id: "active_item",
            project_id: Some("p1"),
            session_id: Some("s_active"),
        },
        StubEntity {
            id: "archived_item",
            project_id: Some("p1"),
            session_id: Some("s_arch"),
        },
        StubEntity {
            id: "proj_level",
            project_id: Some("p1"),
            session_id: None,
        },
    ];
    let query = normalize_scope_query(Some("p1"), None, false, false);
    let kept = filter_scoped_entities(items, &query, &archived(&["s_arch"]), |e| {
        (e.project_id, e.session_id)
    });
    let ids: Vec<&str> = kept.iter().map(|e| e.id).collect();
    assert_eq!(ids, vec!["active_item", "proj_level"]);
}

#[test]
fn test_project_level_only_returns_only_unscoped_session_items() {
    let items = vec![
        StubEntity {
            id: "s1_item",
            project_id: Some("p1"),
            session_id: Some("s1"),
        },
        StubEntity {
            id: "proj_level",
            project_id: Some("p1"),
            session_id: None,
        },
    ];
    let query = normalize_scope_query(Some("p1"), None, true, false);
    let kept = filter_scoped_entities(items, &query, &archived(&[]), |e| {
        (e.project_id, e.session_id)
    });
    let ids: Vec<&str> = kept.iter().map(|e| e.id).collect();
    assert_eq!(ids, vec!["proj_level"]);
}

#[test]
fn test_include_archived_allows_archived_session_entities() {
    let items = vec![StubEntity {
        id: "archived_item",
        project_id: Some("p1"),
        session_id: Some("s_arch"),
    }];
    let query = normalize_scope_query(Some("p1"), Some("s_arch"), false, true);
    let kept = filter_scoped_entities(items, &query, &archived(&["s_arch"]), |e| {
        (e.project_id, e.session_id)
    });
    assert_eq!(kept.len(), 1);
}
