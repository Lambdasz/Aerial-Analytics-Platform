//! Error types for drone metadata profiles.
//!
//! Persistent storage lives in [`super::orm::SessionStore`] (Diesel ORM).

use super::error::SessionError;
use crate::models::drone_profile::RecipeError;

/// Why a profile could not be saved.
#[derive(Debug, thiserror::Error)]
pub enum DroneProfileError {
    /// The recipe is not valid.
    #[error(transparent)]
    Recipe(#[from] RecipeError),
    /// The database refused.
    #[error(transparent)]
    Db(#[from] SessionError),
}

#[cfg(test)]
mod tests {
    use rusqlite::Connection;

    use super::*;
    use crate::models::drone_profile::{ContributorKind, DroneContribution, DroneProfileSource};
    use crate::modules::module_01::orm::SessionStore;

    const RECIPE: &str = "schema: aap-drone-recipe/v1
drone: { make: Autel Robotics, model: XT705 }
recipe:
  - map: { from: 'XMP:Camera:Yaw', to: heading_deg }
";

    struct TestDb {
        _dir: tempfile::TempDir,
        conn: Connection,
        store: SessionStore,
    }

    fn db() -> TestDb {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("drone_profiles.db");
        let store = SessionStore::new(path.clone());
        store.run_migrations().unwrap();
        store.run_migrations().unwrap();
        let conn = Connection::open(&path).unwrap();
        TestDb {
            _dir: dir,
            conn,
            store,
        }
    }

    #[test]
    fn saves_lists_replaces_and_deletes() {
        let env = db();
        let first = env
            .store
            .save_drone_profile(RECIPE, DroneProfileSource::User, "id-1", "t1")
            .unwrap();
        assert_eq!(first.id, "id-1");
        assert!(first.recipe_yaml.contains("XMP:Camera:Yaw"));

        let changed = RECIPE
            .replace("heading_deg", "gimbal_yaw_degree")
            .replace("Autel Robotics", "AUTEL  robotics");
        let second = env
            .store
            .save_drone_profile(&changed, DroneProfileSource::Community, "id-2", "t2")
            .unwrap();
        assert_eq!(second.id, "id-1", "same identity keeps its id");
        assert_eq!(second.created_at, "t1");
        assert_eq!(second.updated_at, "t2");
        assert_eq!(second.source, DroneProfileSource::Community);
        assert_eq!(env.store.list_drone_profiles().unwrap().len(), 1);

        let pinned = RECIPE.replace("model: XT705 }", "model: XT705, firmware: v2 }");
        env.store
            .save_drone_profile(&pinned, DroneProfileSource::User, "id-3", "t3")
            .unwrap();
        assert_eq!(env.store.list_drone_profiles().unwrap().len(), 2);
        assert_eq!(env.store.load_prepared_drone_profiles().len(), 2);

        assert!(env.store.delete_drone_profile("id-1").unwrap());
        assert!(!env.store.delete_drone_profile("id-1").unwrap());
        assert_eq!(env.store.list_drone_profiles().unwrap().len(), 1);
    }

    #[test]
    fn contributions_queue_list_and_delete() {
        let env = db();
        let profile = env
            .store
            .save_drone_profile(RECIPE, DroneProfileSource::User, "p", "t")
            .unwrap();
        assert_eq!(env.store.get_drone_profile("p").unwrap(), Some(profile));
        assert_eq!(env.store.get_drone_profile("nope").unwrap(), None);
        [("c1", "2026-01-01"), ("c2", "2026-02-01")]
            .into_iter()
            .for_each(|(id, at)| {
                env.store
                    .queue_drone_contribution(&DroneContribution {
                        id: id.into(),
                        profile_id: "p".into(),
                        payload_yaml: "contribution: x".into(),
                        contributor_kind: ContributorKind::Pseudonym,
                        contributor_name: Some("drone fan".into()),
                        status: "queued".into(),
                        created_at: at.into(),
                    })
                    .unwrap();
            });
        let listed = env.store.list_drone_contributions().unwrap();
        assert_eq!(
            listed.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(),
            ["c2", "c1"]
        );
        assert_eq!(listed[0].contributor_kind, ContributorKind::Pseudonym);
        assert!(env.store.delete_drone_contribution("c1").unwrap());
        assert_eq!(env.store.list_drone_contributions().unwrap().len(), 1);
    }

    #[test]
    fn invalid_recipes_write_nothing() {
        let env = db();
        let err = env
            .store
            .save_drone_profile("recipe: []", DroneProfileSource::User, "x", "t")
            .unwrap_err();
        assert!(matches!(err, DroneProfileError::Recipe(_)));
        assert!(env.store.list_drone_profiles().unwrap().is_empty());
    }

    #[test]
    fn corrupt_rows_are_skipped_when_loading() {
        let env = db();
        env.store
            .save_drone_profile(RECIPE, DroneProfileSource::User, "ok", "t")
            .unwrap();
        env.conn
            .execute(
                "INSERT INTO drone_profile (id, make_key, model_key, make, model, recipe_yaml, created_at, updated_at)
                 VALUES ('bad', 'a', 'b', 'A', 'B', 'not: [a recipe', 't', 't')",
                [],
            )
            .unwrap();
        let loaded = env.store.load_prepared_drone_profiles();
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].id, "ok");
    }
}
