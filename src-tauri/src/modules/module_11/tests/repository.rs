use super::support::TestDb;
use crate::modules::module_11::repository::{non_negative_count, DashboardRepository};

#[test]
fn non_negative_count_clamps_below_zero() {
    assert_eq!(non_negative_count(-3), 0);
    assert_eq!(non_negative_count(0), 0);
    assert_eq!(non_negative_count(42), 42);
}

#[test]
fn project_name_falls_back_to_the_id() {
    let db = TestDb::open_empty("repo-empty.db");
    assert_eq!(DashboardRepository::new(&db.conn).project_name("p1"), "p1");
}

#[test]
fn count_sessions_uses_diesel_orm() {
    let db = TestDb::open("repo-sessions.db");
    db.insert_project("p1", "Project");
    db.insert_session("s1", "p1", "Session 1");
    assert_eq!(
        DashboardRepository::new(&db.conn)
            .count_sessions("p1")
            .unwrap(),
        1
    );
}
