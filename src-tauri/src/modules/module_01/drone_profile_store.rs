//! SQLite storage for drone metadata profiles (imperative shell).
//!
//! One row per drone identity (make, model, firmware — compared with
//! [`identity_key`]); saving a recipe for an identity that already has one
//! replaces it. Recipes are stored as the canonical YAML of a validated
//! [`RecipeDocument`], so every stored row parses; a row that somehow does
//! not is skipped with a warning instead of failing an import.

use rusqlite::{params, Connection, OptionalExtension};

use super::drone_recipe::{
    identity_key, parse_recipe, prepare_profile, recipe_to_yaml, PreparedProfile,
};
use crate::models::drone_profile::{
    ContributorKind, DroneContribution, DroneProfile, DroneProfileSource, RecipeDocument,
    RecipeError,
};

/// Creates the `drone_profile` and `drone_contribution` tables if they do
/// not exist.
///
/// Additive, called from `run()` like the other module migrations.
///
/// # Errors
///
/// The SQLite error, if the statement fails.
pub fn migrate_drone_profile_schema(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS drone_profile (
            id           TEXT PRIMARY KEY,
            make_key     TEXT NOT NULL,
            model_key    TEXT NOT NULL,
            firmware_key TEXT NOT NULL DEFAULT '',
            make         TEXT NOT NULL,
            model        TEXT NOT NULL,
            firmware     TEXT,
            recipe_yaml  TEXT NOT NULL,
            source       TEXT NOT NULL DEFAULT 'user',
            created_at   TEXT NOT NULL,
            updated_at   TEXT NOT NULL,
            UNIQUE (make_key, model_key, firmware_key)
        );
        CREATE TABLE IF NOT EXISTS drone_contribution (
            id               TEXT PRIMARY KEY,
            profile_id       TEXT NOT NULL,
            payload_yaml     TEXT NOT NULL,
            contributor_kind TEXT NOT NULL DEFAULT 'anonymous',
            contributor_name TEXT,
            status           TEXT NOT NULL DEFAULT 'queued',
            created_at       TEXT NOT NULL
        );",
    )
}

/// Why a profile could not be saved.
#[derive(Debug, thiserror::Error)]
pub enum DroneProfileError {
    /// The recipe is not valid.
    #[error(transparent)]
    Recipe(#[from] RecipeError),
    /// The database refused.
    #[error("database error: {0}")]
    Db(#[from] rusqlite::Error),
}

const COLUMNS: &str = "id, make, model, firmware, recipe_yaml, source, created_at, updated_at";

fn row_to_profile(row: &rusqlite::Row<'_>) -> rusqlite::Result<DroneProfile> {
    Ok(DroneProfile {
        id: row.get(0)?,
        make: row.get(1)?,
        model: row.get(2)?,
        firmware: row.get(3)?,
        recipe_yaml: row.get(4)?,
        source: DroneProfileSource::parse(&row.get::<_, String>(5)?),
        created_at: row.get(6)?,
        updated_at: row.get(7)?,
    })
}

/// Every stored profile, ordered by make, model and firmware.
///
/// # Errors
///
/// The SQLite error, if the query fails.
pub fn list_profiles(conn: &Connection) -> rusqlite::Result<Vec<DroneProfile>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {COLUMNS} FROM drone_profile ORDER BY make_key, model_key, firmware_key"
    ))?;
    let rows = stmt.query_map([], row_to_profile)?;
    rows.collect()
}

/// Validates recipe text and stores it, replacing the profile of the same
/// drone identity (which keeps its id and `created_at`).
///
/// `now` is the RFC 3339 timestamp to record; `new_id` is used only when
/// no profile exists for the identity yet.
///
/// # Errors
///
/// [`DroneProfileError::Recipe`] for an invalid recipe (nothing is
/// written), [`DroneProfileError::Db`] if SQLite fails.
pub fn save_profile(
    conn: &Connection,
    recipe_text: &str,
    source: DroneProfileSource,
    new_id: &str,
    now: &str,
) -> Result<DroneProfile, DroneProfileError> {
    let doc = parse_recipe(recipe_text)?;
    let yaml = recipe_to_yaml(&doc)?;
    let keys = identity_keys(&doc);
    let existing: Option<String> = conn
        .query_row(
            "SELECT id FROM drone_profile
             WHERE make_key = ?1 AND model_key = ?2 AND firmware_key = ?3",
            params![keys.0, keys.1, keys.2],
            |row| row.get(0),
        )
        .optional()?;
    let id = existing.unwrap_or_else(|| new_id.to_string());
    conn.execute(
        "INSERT INTO drone_profile
            (id, make_key, model_key, firmware_key, make, model, firmware,
             recipe_yaml, source, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?10)
         ON CONFLICT (make_key, model_key, firmware_key) DO UPDATE SET
            make = excluded.make,
            model = excluded.model,
            firmware = excluded.firmware,
            recipe_yaml = excluded.recipe_yaml,
            source = excluded.source,
            updated_at = excluded.updated_at",
        params![
            id,
            keys.0,
            keys.1,
            keys.2,
            doc.drone.make,
            doc.drone.model,
            doc.drone.firmware,
            yaml,
            source.as_str(),
            now,
        ],
    )?;
    Ok(conn.query_row(
        &format!("SELECT {COLUMNS} FROM drone_profile WHERE id = ?1"),
        params![id],
        row_to_profile,
    )?)
}

fn identity_keys(doc: &RecipeDocument) -> (String, String, String) {
    (
        identity_key(&doc.drone.make),
        identity_key(&doc.drone.model),
        doc.drone
            .firmware
            .as_deref()
            .map(identity_key)
            .unwrap_or_default(),
    )
}

/// One stored profile by id.
///
/// # Errors
///
/// The SQLite error, if the query fails.
pub fn get_profile(conn: &Connection, id: &str) -> rusqlite::Result<Option<DroneProfile>> {
    conn.query_row(
        &format!("SELECT {COLUMNS} FROM drone_profile WHERE id = ?1"),
        params![id],
        row_to_profile,
    )
    .optional()
}

/// Deletes one profile; `true` when a row was removed.
///
/// # Errors
///
/// The SQLite error, if the statement fails.
pub fn delete_profile(conn: &Connection, id: &str) -> rusqlite::Result<bool> {
    Ok(conn.execute("DELETE FROM drone_profile WHERE id = ?1", params![id])? > 0)
}

/// Every stored profile parsed for import.
///
/// Best-effort: a query failure or a row whose recipe no longer parses is
/// logged and skipped, so an import never fails because of profiles.
pub fn load_prepared_profiles(conn: &Connection) -> Vec<PreparedProfile> {
    let profiles = match list_profiles(conn) {
        Ok(profiles) => profiles,
        Err(err) => {
            eprintln!("warning: drone profiles not applied to this import: {err}");
            return Vec::new();
        }
    };
    profiles
        .iter()
        .filter_map(|profile| match parse_recipe(&profile.recipe_yaml) {
            Ok(doc) => Some(prepare_profile(&profile.id, &doc)),
            Err(err) => {
                eprintln!("warning: skipping drone profile '{}': {err}", profile.id);
                None
            }
        })
        .collect()
}

const CONTRIBUTION_COLUMNS: &str =
    "id, profile_id, payload_yaml, contributor_kind, contributor_name, status, created_at";

fn row_to_contribution(row: &rusqlite::Row<'_>) -> rusqlite::Result<DroneContribution> {
    Ok(DroneContribution {
        id: row.get(0)?,
        profile_id: row.get(1)?,
        payload_yaml: row.get(2)?,
        contributor_kind: ContributorKind::parse(&row.get::<_, String>(3)?),
        contributor_name: row.get(4)?,
        status: row.get(5)?,
        created_at: row.get(6)?,
    })
}

/// Stores a contribution as `queued`, ready to be sent once the community
/// server exists.
///
/// # Errors
///
/// The SQLite error, if the statement fails.
pub fn queue_contribution(
    conn: &Connection,
    contribution: &DroneContribution,
) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO drone_contribution
            (id, profile_id, payload_yaml, contributor_kind, contributor_name, status, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            contribution.id,
            contribution.profile_id,
            contribution.payload_yaml,
            contribution.contributor_kind.as_str(),
            contribution.contributor_name,
            contribution.status,
            contribution.created_at,
        ],
    )?;
    Ok(())
}

/// Every contribution, newest first.
///
/// # Errors
///
/// The SQLite error, if the query fails.
pub fn list_contributions(conn: &Connection) -> rusqlite::Result<Vec<DroneContribution>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {CONTRIBUTION_COLUMNS} FROM drone_contribution ORDER BY created_at DESC, id"
    ))?;
    let rows = stmt.query_map([], row_to_contribution)?;
    rows.collect()
}

/// Deletes one contribution; `true` when a row was removed.
///
/// # Errors
///
/// The SQLite error, if the statement fails.
pub fn delete_contribution(conn: &Connection, id: &str) -> rusqlite::Result<bool> {
    Ok(conn.execute("DELETE FROM drone_contribution WHERE id = ?1", params![id])? > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const RECIPE: &str = "schema: aap-drone-recipe/v1
drone: { make: Autel Robotics, model: XT705 }
recipe:
  - map: { from: 'XMP:Camera:Yaw', to: heading_deg }
";

    fn db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        migrate_drone_profile_schema(&conn).unwrap();
        migrate_drone_profile_schema(&conn).unwrap();
        conn
    }

    #[test]
    fn saves_lists_replaces_and_deletes() {
        let conn = db();
        let first = save_profile(&conn, RECIPE, DroneProfileSource::User, "id-1", "t1").unwrap();
        assert_eq!(first.id, "id-1");
        assert!(first.recipe_yaml.contains("XMP:Camera:Yaw"));

        let changed = RECIPE
            .replace("heading_deg", "gimbal_yaw_degree")
            .replace("Autel Robotics", "AUTEL  robotics");
        let second =
            save_profile(&conn, &changed, DroneProfileSource::Community, "id-2", "t2").unwrap();
        assert_eq!(second.id, "id-1", "same identity keeps its id");
        assert_eq!(second.created_at, "t1");
        assert_eq!(second.updated_at, "t2");
        assert_eq!(second.source, DroneProfileSource::Community);
        assert_eq!(list_profiles(&conn).unwrap().len(), 1);

        let pinned = RECIPE.replace("model: XT705 }", "model: XT705, firmware: v2 }");
        save_profile(&conn, &pinned, DroneProfileSource::User, "id-3", "t3").unwrap();
        assert_eq!(list_profiles(&conn).unwrap().len(), 2);
        assert_eq!(load_prepared_profiles(&conn).len(), 2);

        assert!(delete_profile(&conn, "id-1").unwrap());
        assert!(!delete_profile(&conn, "id-1").unwrap());
        assert_eq!(list_profiles(&conn).unwrap().len(), 1);
    }

    #[test]
    fn contributions_queue_list_and_delete() {
        let conn = db();
        let profile = save_profile(&conn, RECIPE, DroneProfileSource::User, "p", "t").unwrap();
        assert_eq!(get_profile(&conn, "p").unwrap(), Some(profile));
        assert_eq!(get_profile(&conn, "nope").unwrap(), None);
        for (id, at) in [("c1", "2026-01-01"), ("c2", "2026-02-01")] {
            queue_contribution(
                &conn,
                &DroneContribution {
                    id: id.into(),
                    profile_id: "p".into(),
                    payload_yaml: "contribution: x".into(),
                    contributor_kind: ContributorKind::Pseudonym,
                    contributor_name: Some("drone fan".into()),
                    status: "queued".into(),
                    created_at: at.into(),
                },
            )
            .unwrap();
        }
        let listed = list_contributions(&conn).unwrap();
        assert_eq!(
            listed.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(),
            ["c2", "c1"]
        );
        assert_eq!(listed[0].contributor_kind, ContributorKind::Pseudonym);
        assert!(delete_contribution(&conn, "c1").unwrap());
        assert_eq!(list_contributions(&conn).unwrap().len(), 1);
    }

    #[test]
    fn invalid_recipes_write_nothing() {
        let conn = db();
        let err =
            save_profile(&conn, "recipe: []", DroneProfileSource::User, "x", "t").unwrap_err();
        assert!(matches!(err, DroneProfileError::Recipe(_)));
        assert!(list_profiles(&conn).unwrap().is_empty());
    }

    #[test]
    fn corrupt_rows_are_skipped_when_loading() {
        let conn = db();
        save_profile(&conn, RECIPE, DroneProfileSource::User, "ok", "t").unwrap();
        conn.execute(
            "INSERT INTO drone_profile (id, make_key, model_key, make, model, recipe_yaml, created_at, updated_at)
             VALUES ('bad', 'a', 'b', 'A', 'B', 'not: [a recipe', 't', 't')",
            [],
        )
        .unwrap();
        let loaded = load_prepared_profiles(&conn);
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].id, "ok");
    }
}
