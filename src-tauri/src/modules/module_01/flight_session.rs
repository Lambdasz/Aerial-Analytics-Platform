//! Flight Session Management (Module 1.4).
//!
//! Persists projects, sessions and their images in SQLite. Capture ranges
//! derive from the camera timestamps of images in each session.
//!
//! [`image_from_metadata`] builds a record without touching the database.
//! [`insert_image`] writes it and [`get_images_by_session`] reads it back.

use chrono::{NaiveDateTime, Utc};
use rusqlite::{params, Connection, OptionalExtension, Row};
use uuid::Uuid;

use super::db_rows::{StoredImage, StoredProject, StoredSession};
use super::error::SessionError;
use crate::models::image::ImageMetadata;
use crate::models::{Image, Project, Session, SessionStatus};

/// Canonical storage order, shared by projections and table creation.
const IMAGE_SCHEMA: &[(&str, &str)] = &[
    ("id", "TEXT PRIMARY KEY"),
    ("session_id", "TEXT NOT NULL REFERENCES session(id)"),
    ("file_path", "TEXT NOT NULL UNIQUE"),
    ("location_lat", "REAL"),
    ("location_lon", "REAL"),
    ("captured_at", "TEXT"),
    ("gps_altitude_m", "REAL"),
    ("width", "INTEGER"),
    ("height", "INTEGER"),
    ("format", "TEXT"),
    ("make", "TEXT"),
    ("camera_model", "TEXT"),
    ("source_path", "TEXT"),
    ("content_hash", "TEXT"),
    ("file_size", "INTEGER"),
    ("raw_sibling_id", "TEXT"),
    ("analysis_ready", "INTEGER"),
    ("blur_score", "REAL"),
    ("is_blurry", "INTEGER"),
    ("heading_deg", "REAL"),
    ("exposure_status", "TEXT"),
    ("focal_length_mm", "REAL"),
    ("focal_length_35mm", "INTEGER"),
    ("relative_altitude_m", "REAL"),
    ("gsd_m", "REAL"),
    ("gsd_source", "TEXT"),
    ("heading_checked", "INTEGER"),
];

static IMAGE_COLUMNS: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
    IMAGE_SCHEMA
        .iter()
        .map(|(name, _)| *name)
        .collect::<Vec<_>>()
        .join(", ")
});

static IMAGE_TABLE_COLUMNS_DDL: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
    IMAGE_SCHEMA
        .iter()
        .map(|(name, ddl)| format!("{name} {ddl}"))
        .collect::<Vec<_>>()
        .join(", ")
});

fn is_image_column(name: &str) -> bool {
    IMAGE_SCHEMA.iter().any(|(column, _)| *column == name)
}

/// Index used by project-scope duplicate detection, which looks images up by
/// content hash.
const IMAGE_CONTENT_HASH_INDEX: &str = "idx_image_content_hash";

/// One `PRAGMA table_info` row, as far as a rebuild needs it.
struct ColumnInfo {
    name: String,
    type_: String,
    notnull: i64,
    default: Option<String>,
    /// 1-based position in the primary key, `0` when not part of it.
    pk: i64,
}

/// Quotes an identifier so a column name that needs quoting cannot break
/// the generated DDL.
fn quote_ident(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

/// Column DDL for an existing column, preserved across a rebuild so custom
/// columns keep their type, `NOT NULL`, and default.
///
/// The default is always parenthesised: `PRAGMA table_info` reports an
/// expression default (`DEFAULT (datetime('now'))`) without its parentheses,
/// and `DEFAULT (<literal>)` is valid for constants too. CHECK and REFERENCES
/// clauses require validation by [`reject_unrebuildable_columns`] before rebuilding.
fn column_ddl(column: &ColumnInfo) -> String {
    let mut ddl = format!("{} {}", quote_ident(&column.name), column.type_);
    if column.notnull != 0 {
        ddl.push_str(" NOT NULL");
    }
    if let Some(default) = &column.default {
        ddl.push_str(&format!(" DEFAULT ({default})"));
    }
    ddl
}

/// Why not Diesel: this is `PRAGMA table_info`. Diesel's query builder has no
/// PRAGMA; `sql_query` would run it, but that is still handwritten SQL.
fn table_info(conn: &Connection, table: &str) -> Result<Vec<ColumnInfo>, SessionError> {
    let mut stmt = conn.prepare(&format!("PRAGMA table_info({table})"))?;
    let columns = stmt
        .query_map([], |row| {
            Ok(ColumnInfo {
                name: row.get(1)?,
                type_: row.get(2)?,
                notnull: row.get(3)?,
                default: row.get(4)?,
                pk: row.get(5)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(columns)
}

/// Why not Diesel: the query itself could be written with Diesel, but it is a step
/// of the rusqlite migration and only has that connection. A second (Diesel)
/// connection would split `recover_image_table`'s check from its drop, and could
/// not see the in-memory databases the migration tests use.
fn table_exists(conn: &Connection, table: &str) -> Result<bool, SessionError> {
    Ok(conn
        .query_row(
            "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1",
            params![table],
            |row| row.get::<_, i64>(0),
        )
        .optional()?
        .is_some())
}

/// Returns SQL words outside quoted strings, identifiers, and comments.
/// Used for SQLite features that are not visible through PRAGMA metadata.
fn unquoted_sql_words(sql: &str) -> Vec<String> {
    let bytes = sql.as_bytes();
    let mut words = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'\'' | b'"' | b'`' => {
                let quote = bytes[i];
                i += 1;
                while i < bytes.len() {
                    if bytes[i] == quote {
                        if i + 1 < bytes.len() && bytes[i + 1] == quote {
                            i += 2;
                        } else {
                            i += 1;
                            break;
                        }
                    } else {
                        i += 1;
                    }
                }
            }
            b'[' => {
                i += 1;
                while i < bytes.len() && bytes[i] != b']' {
                    i += 1;
                }
                i = (i + 1).min(bytes.len());
            }
            b'-' if bytes.get(i + 1) == Some(&b'-') => {
                i += 2;
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
            }
            b'/' if bytes.get(i + 1) == Some(&b'*') => {
                i += 2;
                while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                    i += 1;
                }
                i = (i + 2).min(bytes.len());
            }
            byte if byte.is_ascii_alphabetic() || byte == b'_' => {
                let start = i;
                i += 1;
                while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                    i += 1;
                }
                words.push(sql[start..i].to_ascii_uppercase());
            }
            _ => i += 1,
        }
    }
    words
}

fn available_rowid_alias(names: &[&str]) -> Option<&'static str> {
    ["rowid", "_rowid_", "oid"]
        .into_iter()
        .find(|alias| !names.iter().any(|name| name.eq_ignore_ascii_case(alias)))
}

/// Indexes a table rebuild would otherwise lose: user-defined ones on the
/// `image` table, as `(name, original_sql)` pairs.
///
/// `sql IS NULL` marks auto-created indexes (constraint enforcement); the new
/// table recreates those itself. Only explicit `CREATE INDEX` statements are
/// captured here so the migration can replay them.
///
/// Why not Diesel: the query itself could be written with Diesel, but its only use
/// is the rebuild in `migrate_image_schema`, which runs on the rusqlite connection
/// and replays the returned `CREATE INDEX` text as raw SQL.
fn user_indexes_on_image(conn: &Connection) -> Result<Vec<(String, String)>, SessionError> {
    let mut stmt = conn.prepare(
        "SELECT name, sql FROM sqlite_master
         WHERE type = 'index' AND tbl_name = 'image' AND sql IS NOT NULL
         ORDER BY name",
    )?;
    let indexes = stmt
        .query_map([], |row| {
            let name: String = row.get(0)?;
            let sql: String = row.get(1)?;
            Ok((name, sql))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(indexes)
}

/// Why not Diesel: the query itself could be written with Diesel, but the table
/// name is chosen at run time and the answer decides what the rusqlite migration
/// drops, so it reads on that same connection.
fn table_is_empty(conn: &Connection, table: &str) -> Result<bool, SessionError> {
    let quoted = quote_ident(table);
    Ok(conn
        .query_row(&format!("SELECT 1 FROM {quoted} LIMIT 1"), [], |row| {
            row.get::<_, i64>(0)
        })
        .optional()?
        .is_none())
}

/// Runs `body` inside one immediate transaction, rolling back on error.
///
/// Uses explicit BEGIN/COMMIT rather than rusqlite's `Transaction` because
/// this module's public functions take `&Connection` and must keep doing
/// so. `IMMEDIATE` takes the write lock up front, so the DDL sequence below
/// it cannot interleave with another writer.
///
/// Why not Diesel: Diesel has `immediate_transaction`, but only for its own
/// connection. This one must wrap statements sent on the rusqlite connection
/// (the migration here and `blur_queue`).
pub(super) fn with_immediate_transaction<T>(
    conn: &Connection,
    body: impl FnOnce(&Connection) -> Result<T, SessionError>,
) -> Result<T, SessionError> {
    conn.execute("BEGIN IMMEDIATE", [])?;
    match body(conn) {
        Ok(value) => match conn.execute("COMMIT", []) {
            Ok(_) => Ok(value),
            Err(err) => {
                // A failed COMMIT leaves the transaction open on the shared
                // connection, which would break every later BEGIN.
                let _ = conn.execute("ROLLBACK", []);
                Err(err.into())
            }
        },
        Err(err) => {
            let _ = conn.execute("ROLLBACK", []);
            Err(err)
        }
    }
}

/// Fails before a rebuild when a custom column carries a constraint the
/// rebuild cannot reproduce, so the migration errors instead of silently
/// weakening the table.
///
/// Why not Diesel: it inspects the table definition (`PRAGMA index_list` and
/// `index_info`, foreign keys, triggers, the stored DDL text). Diesel's query
/// builder has no PRAGMA, so most of this cannot be asked for through it.
fn reject_unrebuildable_columns(
    conn: &Connection,
    columns: &[ColumnInfo],
) -> Result<(), SessionError> {
    let refuse = |name: &str, what: &str| {
        SessionError::MigrationRefused(format!(
            "image column '{name}' participates in an unsupported {what}"
        ))
    };
    // SQLite does not expose CHECK expressions or collations through table_info.
    // Conservatively leave such a table intact when a rebuild is needed.
    let ddl: String = conn.query_row(
        "SELECT sql FROM sqlite_schema WHERE type = 'table' AND name = 'image'",
        [],
        |row| row.get(0),
    )?;
    for word in unquoted_sql_words(&ddl) {
        if [
            "CHECK",
            "COLLATE",
            "GENERATED",
            "STRICT",
            "WITHOUT",
            "CONFLICT",
            "AUTOINCREMENT",
            "DEFERRABLE",
        ]
        .iter()
        .any(|keyword| word.eq_ignore_ascii_case(keyword))
        {
            return Err(SessionError::MigrationRefused(format!(
                "image table contains {word}"
            )));
        }
    }
    let unsupported: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM pragma_foreign_key_list('image')
           WHERE \"from\" != 'session_id' OR \"table\" != 'session' OR \"to\" IS NOT 'id'
              OR on_delete != 'NO ACTION' OR on_update != 'NO ACTION')
         OR EXISTS (SELECT 1 FROM pragma_table_xinfo('image') WHERE hidden != 0)
         OR EXISTS (SELECT 1 FROM sqlite_schema WHERE type = 'trigger' AND tbl_name = 'image')
         OR EXISTS (SELECT 1 FROM sqlite_schema s JOIN pragma_foreign_key_list(s.name) fk
                    WHERE s.type = 'table' AND fk.\"table\" = 'image' COLLATE NOCASE)",
        [],
        |row| row.get(0),
    )?;
    if unsupported {
        return Err(SessionError::MigrationRefused("image table has a foreign key, generated column, or trigger that the rebuild cannot preserve".into()));
    }
    if let Some(column) = columns.iter().find(|c| c.name != "id" && c.pk != 0) {
        return Err(refuse(&column.name, "PRIMARY KEY"));
    }
    let mut indexes = conn.prepare("PRAGMA index_list(image)")?;
    let unique_indexes = indexes
        .query_map([], |row| {
            Ok((row.get::<_, String>(1)?, row.get::<_, String>(3)?))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    for (index, origin) in unique_indexes {
        if origin != "u" {
            continue;
        }
        let mut info = conn.prepare(&format!("PRAGMA index_info({})", quote_ident(&index)))?;
        let indexed = info
            .query_map([], |row| row.get::<_, Option<String>>(2))?
            .collect::<Result<Vec<_>, _>>()?;
        if indexed.len() != 1 || indexed[0].as_deref() != Some("file_path") {
            return Err(refuse(
                &indexed.into_iter().flatten().collect::<Vec<_>>().join(", "),
                "UNIQUE constraint",
            ));
        }
    }
    Ok(())
}

/// Recovers an `image` table left half-migrated by a killed rebuild.
///
/// An interrupted migration used to leave the only copy of the rows in
/// `image_new`. `CREATE TABLE IF NOT EXISTS image` then created an empty
/// table on the next start and those rows were stranded. This runs before
/// that create, in one transaction, so a kill during recovery rolls back
/// instead of losing either table.
///
/// - no `image_new`: nothing to do
/// - `image` missing: `image_new` becomes `image`
/// - `image` still has rows: `image` is the pre-DROP original, so the
///   leftover copy is dropped
/// - `image` is empty and `image_new` has rows: `image` is the table created
///   after the crash, so the rows in `image_new` win
/// - both empty: the leftover copy is dropped
///
/// Why not Diesel: it runs `DROP TABLE` and `ALTER TABLE ... RENAME`. Diesel's
/// query builder reads and writes rows; it cannot change tables.
fn recover_image_table(conn: &Connection) -> Result<(), SessionError> {
    if !table_exists(conn, "image_new")? {
        return Ok(());
    }
    // Keep the old table only when it is the real one: it exists and is
    // either non-empty, or the leftover copy is empty too.
    let keep_old = table_exists(conn, "image")?
        && (table_is_empty(conn, "image_new")? || !table_is_empty(conn, "image")?);
    with_immediate_transaction(conn, |conn| {
        if keep_old {
            conn.execute("DROP TABLE image_new", [])?;
        } else {
            if table_exists(conn, "image")? {
                conn.execute("DROP TABLE image", [])?;
            }
            conn.execute("ALTER TABLE image_new RENAME TO image", [])?;
        }
        Ok(())
    })
}

/// Creates the project, session, image and blur queue tables and upgrades legacy
/// image storage. Returns a migration error if rebuilding would lose a constraint.
///
/// Why not Diesel: it runs `CREATE TABLE` and `CREATE INDEX`. Diesel's query
/// builder cannot create them, and Diesel migrations are SQL files anyway.
pub fn init_schema(conn: &Connection) -> Result<(), SessionError> {
    conn.execute(
        "CREATE TABLE IF NOT EXISTS project (
            id          TEXT PRIMARY KEY,
            name        TEXT NOT NULL,
            description TEXT,
            created_at  TEXT NOT NULL,
            updated_at  TEXT NOT NULL
        )",
        [],
    )?;
    conn.execute(
        "CREATE TABLE IF NOT EXISTS session (
            id          TEXT PRIMARY KEY,
            project_id  TEXT NOT NULL,
            name        TEXT NOT NULL,
            date_start  TEXT,
            date_end    TEXT,
            status      TEXT NOT NULL CHECK (status IN ('active', 'archived')) DEFAULT 'active',
            created_at  TEXT NOT NULL,
            updated_at  TEXT NOT NULL
        )",
        [],
    )?;
    recover_image_table(conn)?;
    conn.execute(
        &format!(
            "CREATE TABLE IF NOT EXISTS image ({})",
            IMAGE_TABLE_COLUMNS_DDL.as_str()
        ),
        [],
    )?;
    migrate_image_schema(conn)?;
    // Created after the migration: a rebuild drops the old table's indexes,
    // so this also restores the index on upgraded databases.
    conn.execute(
        &format!("CREATE INDEX IF NOT EXISTS {IMAGE_CONTENT_HASH_INDEX} ON image(content_hash)"),
        [],
    )?;
    super::blur_queue::migrate_blur_queue_schema(conn)?;
    backfill_legacy_session_dates(conn)?;
    super::blur_queue::queue_legacy_exposure_backfill(conn)?;
    Ok(())
}

/// One-time backfill for sessions whose historic date fields represented
/// session creation rather than image capture. A marker makes startup work
/// constant after migration, and this update deliberately leaves activity
/// timestamps alone.
///
/// Why not Diesel: it creates `schema_migration` (`CREATE TABLE`, which the query
/// builder cannot do) and must mark and update in one transaction during the
/// rusqlite migration.
fn backfill_legacy_session_dates(conn: &Connection) -> Result<(), SessionError> {
    with_immediate_transaction(conn, |conn| {
        conn.execute(
            "CREATE TABLE IF NOT EXISTS schema_migration (
                name TEXT PRIMARY KEY
            )",
            [],
        )?;
        conn.execute(
            "UPDATE session
           SET date_start = (SELECT MIN(replace(captured_at, ' ', 'T')) FROM image
                             WHERE image.session_id = session.id AND captured_at IS NOT NULL),
               date_end = (SELECT MAX(replace(captured_at, ' ', 'T')) FROM image
                           WHERE image.session_id = session.id AND captured_at IS NOT NULL)
         WHERE NOT EXISTS (SELECT 1 FROM schema_migration
                           WHERE name = 'session_capture_date_range_v1')",
            [],
        )?;
        conn.execute(
            "INSERT OR IGNORE INTO schema_migration(name)
             VALUES ('session_capture_date_range_v1')",
            [],
        )?;
        Ok(())
    })
}

/// Upgrades a legacy `image` table to the current schema, preserving
/// every existing row.
///
/// Missing nullable columns are added with `ALTER TABLE`. Other legacy tables
/// are rebuilt.
///
/// A legacy table is detected by introspection (`PRAGMA table_info`):
/// either a canonical column is absent, or `location_lat`, `location_lon`,
/// or `captured_at` still carries a `NOT NULL` constraint (SQLite cannot
/// drop such a constraint with `ALTER TABLE`, hence the rebuild). The
/// upgrade copies every existing column, so rows keep their data and the new
/// metadata columns are `NULL`. That includes the copy-on-import provenance
/// columns (`source_path`, `content_hash`, `file_size`, `raw_sibling_id`,
/// `analysis_ready`): an upgraded row keeps pointing at its original
/// `file_path` and is not rewritten.
///
/// Idempotent: a table already on the current schema is left untouched,
/// including any columns a user added beyond the canonical set — an extra
/// column is not a migration. The rebuild runs in one transaction, so a
/// crash rolls it back instead of publishing a half-moved table. (A crash
/// before this function ran at all is handled by `recover_image_table`,
/// which `init_schema` calls first.)
///
/// # Purity
///
/// Impure — DDL and data copy against the database.
///
/// # Why not Diesel
///
/// `ALTER TABLE ADD COLUMN`, `DROP`, `RENAME` and a table rebuild whose column
/// list is only known at run time. Diesel's `table!` is fixed at compile time and
/// its query builder cannot change tables.
pub fn migrate_image_schema(conn: &Connection) -> Result<(), SessionError> {
    if !table_exists(conn, "image")? {
        conn.execute(
            &format!("CREATE TABLE image ({})", IMAGE_TABLE_COLUMNS_DDL.as_str()),
            [],
        )?;
        return Ok(());
    }

    let columns = table_info(conn, "image")?;
    let names: Vec<&str> = columns.iter().map(|c| c.name.as_str()).collect();
    // Current means every canonical column is present and the three
    // location columns are nullable. Extra columns do not force a rebuild.
    let nullable_locations = columns
        .iter()
        .filter(|c| {
            matches!(
                c.name.as_str(),
                "location_lat" | "location_lon" | "captured_at"
            )
        })
        .all(|c| c.notnull == 0);
    let missing: Vec<_> = IMAGE_SCHEMA
        .iter()
        .filter(|(name, _)| !names.contains(name))
        .collect();
    // Plain nullable columns are added in place. A rebuild is refused once
    // other tables reference `image`, and is not needed for them.
    if nullable_locations
        && missing
            .iter()
            .all(|(_, ddl)| matches!(*ddl, "TEXT" | "REAL" | "INTEGER"))
    {
        return with_immediate_transaction(conn, |conn| {
            for (name, ddl) in missing {
                conn.execute(&format!("ALTER TABLE image ADD COLUMN {name} {ddl}"), [])?;
            }
            Ok(())
        });
    }

    reject_unrebuildable_columns(conn, &columns)?;

    // Copy the canonical columns the old table already has, plus anything
    // else it carries, so no user column is dropped by the rebuild.
    let mut shared: Vec<String> = IMAGE_SCHEMA
        .iter()
        .map(|(name, _)| name)
        .filter(|name| names.contains(*name))
        .map(|name| quote_ident(name))
        .collect();
    let mut extra_ddl: Vec<String> = Vec::new();
    for column in &columns {
        if !is_image_column(&column.name) {
            extra_ddl.push(column_ddl(column));
            shared.push(quote_ident(&column.name));
        }
    }
    if !names.contains(&"id") {
        return Err(SessionError::MigrationRefused(
            "image table lacks an id column".to_string(),
        ));
    }
    let shared_list = shared.join(", ");
    // Preserve the hidden row identifier when one of SQLite's aliases remains
    // available. User views or external SQL may rely on rowid gaps/values.
    let rowid_column = available_rowid_alias(&names).map(quote_ident);
    let insert_list = rowid_column
        .as_ref()
        .map(|rowid| format!("{rowid}, {shared_list}"))
        .unwrap_or_else(|| shared_list.clone());
    let select_list = rowid_column
        .as_ref()
        .map(|rowid| format!("{rowid}, {shared_list}"))
        .unwrap_or_else(|| shared_list.clone());
    let mut ddl = IMAGE_TABLE_COLUMNS_DDL.to_string();
    if !extra_ddl.is_empty() {
        ddl.push_str(",\n            ");
        ddl.push_str(&extra_ddl.join(",\n            "));
    }

    // Indexes with `sql IS NULL` are auto-created (UNIQUE etc.) and come back
    // with the table. Only user-defined ones need explicit re-creation.
    let user_indexes = user_indexes_on_image(conn)?;

    // One transaction: either the whole table moves or nothing does.
    // User indexes are re-created from their original SQL inside the same
    // transaction: `DROP TABLE` drops an index with it, and losing one after
    // a schema upgrade would quietly make duplicate detection or file-path
    // lookups table scans.
    with_immediate_transaction(conn, |conn| {
        conn.execute("DROP TABLE IF EXISTS image_new", [])?;
        conn.execute(&format!("CREATE TABLE image_new ({ddl})"), [])?;
        conn.execute(
            &format!("INSERT INTO image_new ({insert_list}) SELECT {select_list} FROM image"),
            [],
        )?;
        conn.execute("DROP TABLE image", [])?;
        conn.execute("ALTER TABLE image_new RENAME TO image", [])?;
        for (_, index_sql) in user_indexes {
            conn.execute(&index_sql, [])?;
        }
        Ok(())
    })
}

/// Creates the initial values for a new session.
pub(super) fn new_session(project_id: Uuid, name: Option<String>) -> Session {
    let now = Utc::now();
    Session {
        id: Uuid::new_v4(),
        project_id,
        name: name.unwrap_or_else(|| default_session_name(now.naive_utc())),
        date_start: None,
        date_end: None,
        status: SessionStatus::Active,
        created_at: now,
        updated_at: now,
    }
}

/// Fetches a single session by id.
///
/// # Purity
///
/// Impure — reads from the database.
///
/// # Errors
///
/// [`SessionError::NotFound`] if no session with that id exists.
/// [`SessionError::Db`] on any other database error.
pub fn get_session(conn: &Connection, session_id: Uuid) -> Result<Session, SessionError> {
    conn.query_row(
        "SELECT id, project_id, name, date_start, date_end, status, created_at, updated_at
         FROM session WHERE id = ?1",
        params![session_id.to_string()],
        row_to_session,
    )
    .optional()?
    .ok_or(SessionError::NotFound { session_id })
}

/// Lists every flight session belonging to `project_id`, ordered by capture date
/// (dated sessions first) and then creation time.
///
/// # Purity
///
/// Impure — reads from the database.
pub fn get_sessions_by_project(
    conn: &Connection,
    project_id: Uuid,
) -> Result<Vec<Session>, SessionError> {
    get_project(conn, project_id)?;
    let mut stmt = conn.prepare(
        "SELECT id, project_id, name, date_start, date_end, status, created_at, updated_at
         FROM session
         WHERE project_id = ?1
         ORDER BY date_start IS NULL, date_start, created_at",
    )?;
    let sessions = stmt
        .query_map(params![project_id.to_string()], row_to_session)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(sessions)
}

/// The row that already holds an imported image's content.
///
/// Returned by `SessionStore::insert_images_and_recalculate` when a second import of the
/// same bytes (a concurrent run, or a re-import) reaches the insert after the
/// plan was made.
pub(crate) struct ExistingContent {
    /// Index into the inserted batch.
    pub index: usize,
    /// Image that already stores those bytes, in the same project.
    pub existing_image_id: Uuid,
}

// ─────────────────────────────────────────────────────────────────────
// Project persistence
// ─────────────────────────────────────────────────────────────────────

/// Creates the initial values for a new project.
pub(super) fn new_project(name: String, description: Option<String>) -> Project {
    let now = Utc::now();
    Project {
        id: Uuid::new_v4(),
        name,
        description,
        created_at: now,
        updated_at: now,
    }
}

/// Fetches a single project by id.
///
/// # Purity
///
/// Impure — reads from the database.
pub fn get_project(conn: &Connection, project_id: Uuid) -> Result<Project, SessionError> {
    conn.query_row(
        "SELECT id, name, description, created_at, updated_at
         FROM project WHERE id = ?1",
        params![project_id.to_string()],
        row_to_project,
    )
    .optional()?
    .ok_or(SessionError::ProjectNotFound { project_id })
}

fn row_to_project(row: &Row) -> rusqlite::Result<Project> {
    StoredProject::from_sqlite(row)?.into_model()
}

/// Builds a persistable [`Image`] record from already-extracted metadata.
///
/// Pure, total (never fails).
///
/// # Arguments
///
/// * `image_id` — id for the new record (generated by the caller).
/// * `session_id` — session the image is imported into.
/// * `file_path` — absolute destination path of the copied file.
/// * `metadata` — output of `crate::modules::module_01::metadata_extractor::extract_metadata`.
///   Absent tags become `NULL` columns; the record is always built, even
///   when every field is missing.
///
/// The copy-on-import provenance columns (`source_path`, `content_hash`,
/// `file_size`, `raw_sibling_id`, `analysis_ready`) start as `None`: the
/// import I/O layer fills them in once the copy exists and the stem pair is
/// known. `blur_score`/`is_blurry` likewise start as `None`: scoring reads
/// pixels from the copy, so it only happens once the copy exists. A record
/// built here is otherwise complete.
pub fn image_from_metadata(
    image_id: Uuid,
    session_id: Uuid,
    file_path: String,
    metadata: &ImageMetadata,
) -> Image {
    let gsd = super::gsd::estimate_gsd(&super::gsd::GsdInput::from_metadata(metadata));
    super::footprint::with_footprint(Image {
        id: image_id,
        session_id,
        file_path,
        location_lat: metadata.gps_latitude,
        location_lon: metadata.gps_longitude,
        captured_at: metadata.date_time_original,
        gps_altitude_m: metadata.gps_altitude_m,
        width: metadata.width,
        height: metadata.height,
        format: metadata.format.map(|format| format.as_str().to_string()),
        make: metadata.make.clone(),
        camera_model: metadata.camera_model_name.clone(),
        source_path: None,
        content_hash: None,
        file_size: None,
        raw_sibling_id: None,
        analysis_ready: None,
        blur_score: None,
        is_blurry: None,
        heading_deg: super::camera_heading::camera_heading_deg(metadata),
        exposure_status: None,
        focal_length_mm: metadata.focal_length_mm.map(f64::from),
        focal_length_35mm: metadata.focal_length_35mm,
        relative_altitude_m: metadata.relative_altitude_m,
        gsd_m: gsd.map(|g| g.gsd_m),
        gsd_source: Some(
            gsd.map_or(super::gsd::GSD_UNAVAILABLE, |g| g.source.as_str())
                .to_string(),
        ),
        footprint_bounds: None,
    })
}

/// Test fixture: writes a row through the raw connection. The app inserts
/// through `SessionStore`.
#[cfg(test)]
pub fn insert_image(conn: &Connection, image: &Image) -> Result<(), SessionError> {
    conn.execute(
        "INSERT INTO image (id, session_id, file_path, location_lat, location_lon, \
            captured_at, gps_altitude_m, width, height, format, make, camera_model, \
            source_path, content_hash, file_size, raw_sibling_id, analysis_ready, \
            blur_score, is_blurry, heading_deg, exposure_status, focal_length_mm, \
            focal_length_35mm, relative_altitude_m, gsd_m, gsd_source, heading_checked)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24, ?25, ?26, 1)",
        params![
            image.id.to_string(),
            image.session_id.to_string(),
            image.file_path,
            image.location_lat,
            image.location_lon,
            image.captured_at.map(naive_to_db),
            image.gps_altitude_m,
            image.width.map(i64::from),
            image.height.map(i64::from),
            image.format,
            image.make,
            image.camera_model,
            image.source_path,
            image.content_hash,
            image.file_size.and_then(|size| i64::try_from(size).ok()),
            image.raw_sibling_id.map(|id| id.to_string()),
            image.analysis_ready.map(i64::from),
            image.blur_score,
            image.is_blurry.map(i64::from),
            image.heading_deg,
            image.exposure_status,
            image.focal_length_mm,
            image.focal_length_35mm.map(i64::from),
            image.relative_altitude_m,
            image.gsd_m,
            image.gsd_source,
        ],
    )?;
    Ok(())
}

/// Fetches a single persisted image by id, including its stored metadata.
///
/// # Purity
///
/// Impure — reads from the database.
///
/// # Errors
///
/// [`SessionError::ImageNotFound`] if no image with that id exists.
/// [`SessionError::Db`] on any other database error.
pub fn get_image(conn: &Connection, image_id: Uuid) -> Result<Image, SessionError> {
    conn.query_row(
        &format!("SELECT {} FROM image WHERE id = ?1", IMAGE_COLUMNS.as_str()),
        params![image_id.to_string()],
        row_to_image,
    )
    .optional()?
    .ok_or(SessionError::ImageNotFound { image_id })
}

/// Finds a persisted image by the absolute library path stored in
/// `image.file_path`. `None` when the path is not tracked (e.g. an image
/// outside the app library).
///
/// # Purity
///
/// Impure — reads from the database.
pub fn find_image_by_path(
    conn: &Connection,
    file_path: &str,
) -> Result<Option<Image>, SessionError> {
    Ok(conn
        .query_row(
            &format!(
                "SELECT {} FROM image WHERE file_path = ?1",
                IMAGE_COLUMNS.as_str()
            ),
            params![file_path],
            row_to_image,
        )
        .optional()?)
}

/// Lists every persisted image belonging to a session, in file-path order.
///
/// # Purity
///
/// Impure — reads from the database.
pub fn get_images_by_session(
    conn: &Connection,
    session_id: Uuid,
) -> Result<Vec<Image>, SessionError> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {} FROM image WHERE session_id = ?1 ORDER BY file_path",
        IMAGE_COLUMNS.as_str()
    ))?;
    let images = stmt
        .query_map(params![session_id.to_string()], row_to_image)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(images)
}

/// Derives a session's `(date_start, date_end)` as the min/max `captured_at`
/// across a set of images.
///
/// Images without a capture time (missing `DateTimeOriginal`) are skipped.
///
/// # Purity
///
/// Pure, total (never fails).
///
/// # Returns
///
/// `None` when `images` is empty or none of them has a capture time.
pub(super) fn compute_date_range(images: &[Image]) -> Option<(NaiveDateTime, NaiveDateTime)> {
    let mut iter = images.iter().filter_map(|img| img.captured_at);
    let first = iter.next()?;
    let (min, max) = iter.fold((first, first), |(min, max), t| (min.min(t), max.max(t)));
    Some((min, max))
}

/// Generates a default session name from a timestamp, e.g. `"Session -
/// 2026-09-18 07:12"`. The user can rename the session.
///
/// # Purity
///
/// Pure, total (never fails).
fn default_session_name(at: NaiveDateTime) -> String {
    format!("Session - {}", at.format("%Y-%m-%d %H:%M"))
}

fn row_to_session(row: &Row) -> rusqlite::Result<Session> {
    StoredSession::from_sqlite(row)?.into_model()
}

fn row_to_image(row: &Row) -> rusqlite::Result<Image> {
    StoredImage::from_sqlite(row)?.into_model()
}

/// Canonical text encoding for timezone-naive timestamps in SQLite
/// (`date_start`, `date_end`, `captured_at`).
///
/// `NaiveDateTime::to_string` emits a space separator that `str::parse`
/// cannot read back, so timestamps must go through this helper instead.
pub(super) fn naive_to_db(dt: NaiveDateTime) -> String {
    dt.format("%Y-%m-%dT%H:%M:%S").to_string()
}

/// Parses a timestamp column written by [`naive_to_db`]. Also accepts the
/// legacy space-separated form (with optional fractional seconds) written
/// by legacy databases.
pub(super) fn naive_from_db(s: &str) -> Result<NaiveDateTime, chrono::ParseError> {
    NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S%.f")
        .or_else(|_| NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S%.f"))
}

#[cfg(test)]
mod tests;
