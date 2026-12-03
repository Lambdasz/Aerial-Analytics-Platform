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

use super::blur_detection::SessionBlurStats;
use super::error::SessionError;
use crate::models::image::{ImageFormat, ImageMetadata};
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
    Ok(())
}

/// One-time backfill for sessions whose historic date fields represented
/// session creation rather than image capture. A marker makes startup work
/// constant after migration, and this update deliberately leaves activity
/// timestamps alone.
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
    let current = IMAGE_SCHEMA.iter().all(|(name, _)| names.contains(name))
        && columns
            .iter()
            .filter(|c| {
                matches!(
                    c.name.as_str(),
                    "location_lat" | "location_lon" | "captured_at"
                )
            })
            .all(|c| c.notnull == 0);
    if current {
        return Ok(());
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

/// Creates a new, empty session (no images assigned yet).
///
/// # Purity
///
/// Impure — writes a new row.
///
/// # Arguments
///
/// * `conn` — open SQLite connection.
/// * `project_id` — the parent project this session belongs to.
/// * `name` — explicit session name; when `None`, a default name is
///   generated from the current time via `default_session_name`.
///
/// # Errors
///
/// * [`SessionError::ProjectNotFound`] if `project_id` does not match any existing project.
/// * [`SessionError::Db`] if the insert fails.
pub fn create_session(
    conn: &Connection,
    project_id: Uuid,
    name: Option<String>,
) -> Result<Session, SessionError> {
    get_project(conn, project_id)?;

    let now = Utc::now();
    let session = Session {
        id: Uuid::new_v4(),
        project_id,
        name: name.unwrap_or_else(|| default_session_name(now.naive_utc())),
        date_start: None,
        date_end: None,
        status: SessionStatus::Active,
        created_at: now,
        updated_at: now,
    };

    conn.execute(
        "INSERT INTO session (id, project_id, name, date_start, date_end, status, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            session.id.to_string(),
            session.project_id.to_string(),
            session.name,
            Option::<String>::None,
            Option::<String>::None,
            session.status.as_str(),
            session.created_at.to_rfc3339(),
            session.updated_at.to_rfc3339(),
        ],
    )?;

    Ok(session)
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

/// Lists every session belonging to a project.
///
/// # Purity
///
/// Impure.
pub fn get_sessions_by_project(
    conn: &Connection,
    project_id: Uuid,
) -> Result<Vec<Session>, SessionError> {
    let mut stmt = conn.prepare(
        "SELECT id, project_id, name, date_start, date_end, status, created_at, updated_at
         FROM session WHERE project_id = ?1 ORDER BY date_start IS NULL, date_start, created_at",
    )?;
    let sessions = stmt
        .query_map(params![project_id.to_string()], row_to_session)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(sessions)
}

/// Overwrites a session's auto-generated name with a user-provided one.
///
/// # Purity
///
/// Impure.
pub fn update_session_name(
    conn: &Connection,
    session_id: Uuid,
    new_name: String,
) -> Result<Session, SessionError> {
    let now = Utc::now();
    let rows = conn.execute(
        "UPDATE session SET name = ?1, updated_at = ?2 WHERE id = ?3",
        params![new_name, now.to_rfc3339(), session_id.to_string()],
    )?;
    require_changed(rows, session_id)?;
    get_session(conn, session_id)
}

/// Transitions a session between `active` and `archived`.
///
/// # Purity
///
/// Impure.
pub fn update_session_status(
    conn: &Connection,
    session_id: Uuid,
    status: SessionStatus,
) -> Result<Session, SessionError> {
    let now = Utc::now();
    let rows = conn.execute(
        "UPDATE session SET status = ?1, updated_at = ?2 WHERE id = ?3",
        params![status.as_str(), now.to_rfc3339(), session_id.to_string()],
    )?;
    require_changed(rows, session_id)?;
    get_session(conn, session_id)
}

/// Associates an already-imported image with a session.
///
/// # Purity
///
/// Impure. Also triggers [`recalculate_session_date_range`] for the target
/// session, since adding an image can shift `date_start`/`date_end`, and for
/// the previous one when it still exists. Everything runs in one
/// transaction: on error nothing is changed.
pub fn assign_image_to_session(
    conn: &Connection,
    session_id: Uuid,
    image_id: Uuid,
) -> Result<(), SessionError> {
    // One transaction: the move and both recalculations commit together, so
    // a failure never leaves the image moved while the caller sees an error.
    with_immediate_transaction(conn, |conn| {
        let previous_session_id: String = conn
            .query_row(
                "SELECT session_id FROM image WHERE id = ?1",
                params![image_id.to_string()],
                |row| row.get(0),
            )
            .optional()?
            .ok_or(SessionError::ImageNotFound { image_id })?;

        conn.execute(
            "UPDATE image SET session_id = ?1 WHERE id = ?2",
            params![session_id.to_string(), image_id.to_string()],
        )?;
        super::blur_queue::queue_finalization(conn, session_id)?;

        recalculate_session_date_range(conn, session_id)?;

        if let Some(previous) = Uuid::parse_str(&previous_session_id)
            .ok()
            .filter(|previous| *previous != session_id)
        {
            super::blur_queue::queue_finalization(conn, previous)?;
            // The previous session may be gone (the image row outlived a
            // `delete_session`); there is nothing to recalculate then.
            match recalculate_session_date_range(conn, previous) {
                Ok(()) | Err(SessionError::NotFound { .. }) => {}
                Err(err) => return Err(err),
            }
        }
        Ok(())
    })
}

/// Recomputes `date_start`/`date_end` for a session from the `captured_at`
/// of every image currently assigned to it.
///
/// # Purity
///
/// Impure (reads images, writes the session) — but delegates the actual
/// min/max computation to the pure `compute_date_range`.
///
/// # Errors
///
/// [`SessionError::NotFound`] if the session doesn't exist. A session with
/// zero dated images assigned has an unknown capture range (`NULL` for both
/// dates), not a creation-time placeholder or stale dates.
pub fn recalculate_session_date_range(
    conn: &Connection,
    session_id: Uuid,
) -> Result<(), SessionError> {
    let exists: Option<i64> = conn
        .query_row(
            "SELECT 1 FROM session WHERE id = ?1",
            params![session_id.to_string()],
            |row| row.get(0),
        )
        .optional()?;
    let Some(_) = exists else {
        return Err(SessionError::NotFound { session_id });
    };

    let images = get_images_by_session(conn, session_id)?;

    // No dated image left: clear the range rather than keeping stale dates.
    let range = compute_date_range(&images);

    conn.execute(
        "UPDATE session SET date_start = ?1, date_end = ?2, updated_at = ?3 WHERE id = ?4",
        params![
            range.map(|(start, _)| naive_to_db(start)),
            range.map(|(_, end)| naive_to_db(end)),
            Utc::now().to_rfc3339(),
            session_id.to_string(),
        ],
    )?;
    Ok(())
}

/// Every stored absolute copy path.
///
/// Used by the orphan sweep: a file under the library root that is not in
/// this list has no row pointing at it.
///
/// # Purity
///
/// Impure — reads the database.
pub(crate) fn all_image_paths(conn: &Connection) -> Result<Vec<String>, SessionError> {
    let mut statement = conn.prepare("SELECT file_path FROM image")?;
    let rows = statement.query_map([], |row| row.get::<_, String>(0))?;
    let mut paths = Vec::new();
    for row in rows {
        // A row that cannot be read is not "no path". Skipping it would make
        // the sweep treat that file as an orphan and delete it.
        paths.push(row?);
    }
    Ok(paths)
}

/// `(project_id, session_id)` pairs for every session currently in SQLite.
///
/// Used by the orphan sweep to restrict its search strictly to sessions this
/// database knows about. A dev database, an older backup, or another database
/// sharing the library root will never touch or trash another database's sessions.
///
/// # Purity
///
/// Impure — reads the database.
pub(crate) fn known_session_scopes(
    conn: &Connection,
) -> Result<std::collections::HashSet<(String, String)>, SessionError> {
    let mut statement = conn.prepare("SELECT project_id, id FROM session")?;
    let rows = statement.query_map([], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
    })?;
    let mut scopes = std::collections::HashSet::new();
    for row in rows {
        scopes.insert(row?);
    }
    Ok(scopes)
}

/// Deletes a session and, by cascade, the image rows that belong to it.
///
/// Bundled SQLite is compiled with `SQLITE_DEFAULT_FOREIGN_KEYS`, so foreign
/// keys are always on and `image.session_id REFERENCES session(id)` is
/// enforced. The child rows are therefore deleted **first**: dropping the
/// session before its images would fail every statement with
/// `FOREIGN KEY constraint failed` and roll back. If the session is missing,
/// the empty child delete is undone by the rollback and
/// [`SessionError::NotFound`] is returned.
///
/// The copied files are removed by
/// `crate::modules::module_01::import_io::remove_session_files` (the
/// database layer never touches the disk).
///
/// The caller must obtain confirmation before deleting the session and its images.
pub fn delete_session(conn: &Connection, session_id: Uuid) -> Result<(), SessionError> {
    with_immediate_transaction(conn, |conn| {
        let deleted = conn.execute(
            "DELETE FROM image WHERE session_id = ?1",
            params![session_id.to_string()],
        )?;
        let rows = conn.execute(
            "DELETE FROM session WHERE id = ?1",
            params![session_id.to_string()],
        )?;
        require_changed(rows, session_id)?;
        Ok(deleted)
    })
    .map(|_| ())
}

/// The row that already holds an imported image's content.
///
/// Returned by [`insert_images_and_recalculate`] when a second import of the
/// same bytes (a concurrent run, or a re-import) reaches the insert after the
/// plan was made.
pub(crate) struct ExistingContent {
    /// Index into the batch passed to [`insert_images_and_recalculate`].
    pub index: usize,
    /// Image that already stores those bytes, in the same project.
    pub existing_image_id: Uuid,
}

/// Inserts one import's records and recalculates the session range atomically.
///
/// Duplicate detection normally runs in the pure planner before any file is
/// copied. That check is a snapshot: two imports started at the same time can
/// both pass it and both copy the same bytes. The `IMMEDIATE` transaction
/// serialises writers, so re-checking every content hash **inside** it makes
/// the second writer see the first one's rows.
///
/// A row in `images` with `raw_sibling_id` set to an id outside this batch
/// (found by `image_importer::find_retroactive_sibling` against
/// [`unpaired_images_for_session`]) is linked back to that existing row via
/// [`link_sibling`], in the same transaction.
///
/// # Purity
///
/// Impure — writes the database.
///
/// # Returns
///
/// `Ok(None)` when every row was inserted. `Ok(Some(existing))` when a hash
/// is already stored in the project: nothing from this batch is inserted, and
/// the caller decides what to report (and removes the copies).
pub(crate) fn insert_images_and_recalculate(
    conn: &Connection,
    session_id: Uuid,
    images: &[Image],
) -> Result<Option<ExistingContent>, SessionError> {
    with_immediate_transaction(conn, |conn| {
        let project_id: String = conn.query_row(
            "SELECT project_id FROM session WHERE id = ?1",
            params![session_id.to_string()],
            |row| row.get(0),
        )?;
        for (index, image) in images.iter().enumerate() {
            let Some(hash) = image
                .content_hash
                .as_deref()
                .filter(|hash| !hash.is_empty())
            else {
                continue;
            };
            let existing: Option<String> = conn
                .query_row(
                    "SELECT i.id FROM image i
                     JOIN session s ON s.id = i.session_id
                     WHERE s.project_id = ?1 AND i.content_hash = ?2
                     LIMIT 1",
                    params![project_id, hash],
                    |row| row.get(0),
                )
                .optional()?;
            if let Some(raw) = existing {
                let existing_image_id = Uuid::parse_str(&raw).map_err(|err| {
                    SessionError::Storage(format!("stored image id '{raw}' is not a UUID: {err}"))
                })?;
                return Ok(Some(ExistingContent {
                    index,
                    existing_image_id,
                }));
            }
        }
        for image in images {
            insert_image(conn, image)?;
        }
        // A row inserted with a `raw_sibling_id` pointing outside this batch
        // is a retroactive link to an image from an earlier import batch —
        // `ImportScope::pair` already sets both sides directly when it
        // builds a same-batch pair's two rows together, so only this case
        // needs the existing row updated to point back (see
        // `link_sibling`). Same transaction as the insert, so the link can
        // never be one-sided.
        let batch_ids: std::collections::HashSet<Uuid> =
            images.iter().map(|image| image.id).collect();
        for image in images {
            if let Some(sibling_id) = image.raw_sibling_id {
                if !batch_ids.contains(&sibling_id) {
                    link_sibling(conn, sibling_id, image.id)?;
                }
            }
        }
        // Blur scoring is deferred: queue the rows in the same transaction
        // as the insert, so an image can never be stored without being
        // queued (it would otherwise stay unscored forever). Every DNG is
        // excluded, paired or not: a paired DNG is the same capture as its
        // JPEG sibling, so decoding its preview independently would waste a
        // decode for a score that gets copied over anyway (see
        // `blur_queue::copy_paired_dng_scores`); a standalone DNG's score is
        // never used by `reclassify_session_blur` either, so decoding it
        // would just be thrown away.
        let ids: Vec<Uuid> = images
            .iter()
            .filter(|image| {
                image.format.as_deref().and_then(ImageFormat::from_db) != Some(ImageFormat::Dng)
            })
            .map(|image| image.id)
            .collect();
        super::blur_queue::enqueue(conn, session_id, &ids)?;
        // Also mark the session when this batch contains only DNGs: a newly
        // linked DNG may need its existing JPEG score mirrored atomically.
        super::blur_queue::queue_finalization(conn, session_id)?;
        recalculate_session_date_range(conn, session_id)?;
        Ok(None)
    })
}

// ─────────────────────────────────────────────────────────────────────
// Project CRUD
// ─────────────────────────────────────────────────────────────────────

/// Creates a new mapping project.
///
/// # Purity
///
/// Impure — writes a new row.
pub fn create_project(
    conn: &Connection,
    name: String,
    description: Option<String>,
) -> Result<Project, SessionError> {
    let now = Utc::now();
    let project = Project {
        id: Uuid::new_v4(),
        name,
        description,
        created_at: now,
        updated_at: now,
    };
    conn.execute(
        "INSERT INTO project (id, name, description, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![
            project.id.to_string(),
            project.name,
            project.description,
            project.created_at.to_rfc3339(),
            project.updated_at.to_rfc3339(),
        ],
    )?;
    Ok(project)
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

/// Lists every project, ordered by most recently updated first.
///
/// # Purity
///
/// Impure.
pub fn list_projects(conn: &Connection) -> Result<Vec<Project>, SessionError> {
    let mut stmt = conn.prepare(
        "SELECT id, name, description, created_at, updated_at
         FROM project ORDER BY updated_at DESC",
    )?;
    let projects = stmt
        .query_map([], row_to_project)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(projects)
}

/// Overwrites a project's name and/or description.
///
/// # Purity
///
/// Impure.
pub fn update_project(
    conn: &Connection,
    project_id: Uuid,
    name: String,
    description: Option<String>,
) -> Result<Project, SessionError> {
    let now = Utc::now();
    let rows = conn.execute(
        "UPDATE project SET name = ?1, description = ?2, updated_at = ?3 WHERE id = ?4",
        params![name, description, now.to_rfc3339(), project_id.to_string()],
    )?;
    if rows == 0 {
        return Err(SessionError::ProjectNotFound { project_id });
    }
    get_project(conn, project_id)
}

/// Deletes a project, its sessions, and all associated images atomically.
///
/// # Errors
///
/// Returns [`SessionError::ProjectNotFound`] if the project does not exist.
///
/// # Purity
///
/// Impure.
pub fn delete_project(conn: &Connection, project_id: Uuid) -> Result<(), SessionError> {
    get_project(conn, project_id)?;

    with_immediate_transaction(conn, |conn| {
        conn.execute(
            "DELETE FROM image WHERE session_id IN (SELECT id FROM session WHERE project_id = ?1)",
            params![project_id.to_string()],
        )?;
        conn.execute(
            "DELETE FROM session WHERE project_id = ?1",
            params![project_id.to_string()],
        )?;
        let rows = conn.execute(
            "DELETE FROM project WHERE id = ?1",
            params![project_id.to_string()],
        )?;
        if rows == 0 {
            return Err(SessionError::ProjectNotFound { project_id });
        }
        Ok(())
    })?;

    Ok(())
}

/// Counts the total number of images across all sessions in a project.
///
/// # Purity
///
/// Impure — reads from the database.
pub fn count_images_by_project(conn: &Connection, project_id: Uuid) -> Result<u32, SessionError> {
    let count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM image i
         INNER JOIN session s ON i.session_id = s.id
         WHERE s.project_id = ?1",
        params![project_id.to_string()],
        |row| row.get(0),
    )?;
    Ok(count as u32)
}

fn row_to_project(row: &Row) -> rusqlite::Result<Project> {
    let id: String = row.get(0)?;
    let name: String = row.get(1)?;
    let description: Option<String> = row.get(2)?;
    let created_at: String = row.get(3)?;
    let updated_at: String = row.get(4)?;

    Ok(Project {
        id: Uuid::parse_str(&id).map_err(|e| conversion_err(0, rusqlite::types::Type::Text, e))?,
        name,
        description,
        created_at: created_at
            .parse()
            .map_err(|e| conversion_err(3, rusqlite::types::Type::Text, e))?,
        updated_at: updated_at
            .parse()
            .map_err(|e| conversion_err(4, rusqlite::types::Type::Text, e))?,
    })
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
    Image {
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
        heading_deg: metadata.heading_deg,
    }
}

/// Persists one image record built by [`image_from_metadata`].
///
/// # Purity
///
/// Impure — writes a new row.
///
/// # Errors
///
/// [`SessionError::Db`] if the insert fails (e.g. duplicate `file_path`).
pub fn insert_image(conn: &Connection, image: &Image) -> Result<(), SessionError> {
    conn.execute(
        "INSERT INTO image (id, session_id, file_path, location_lat, location_lon, \
            captured_at, gps_altitude_m, width, height, format, make, camera_model, \
            source_path, content_hash, file_size, raw_sibling_id, analysis_ready, \
            blur_score, is_blurry, heading_deg)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20)",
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
        ],
    )?;
    Ok(())
}

/// Inserts a copied image and its blur queue state atomically.
pub(crate) fn insert_copied_image(
    conn: &Connection,
    image: &Image,
    queue_blur_score: bool,
) -> Result<(), SessionError> {
    with_immediate_transaction(conn, |conn| {
        insert_image(conn, image)?;
        if queue_blur_score && image.format.as_deref() == Some("jpeg") {
            super::blur_queue::enqueue(conn, image.session_id, &[image.id])?;
        }
        super::blur_queue::queue_finalization(conn, image.session_id)?;
        recalculate_session_date_range(conn, image.session_id)
    })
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

/// Clears `raw_sibling_id` on a JPEG/DNG partner, demotes a DNG that no
/// longer has a JPEG pair, and clears an unscored DNG's copied `is_blurry` flag.
///
/// A lone DNG is not analysis-ready (Module 1 cannot hand raw pixels to a
/// plugin); a surviving JPEG stays as it was. If the DNG copied its blur flag
/// from its partner, unlinking it clears that flag so an unscored DNG does not
/// carry a stale blur warning forever. One statement so all effects share the
/// caller's transaction.
fn unlink_sibling(conn: &Connection, sibling_id: Uuid) -> Result<(), SessionError> {
    conn.execute(
        "UPDATE image SET raw_sibling_id = NULL, \
            analysis_ready = CASE WHEN format = 'dng' THEN 0 ELSE analysis_ready END, \
            is_blurry = CASE WHEN blur_score IS NULL THEN NULL ELSE is_blurry END \
         WHERE id = ?1",
        params![sibling_id.to_string()],
    )?;
    Ok(())
}

/// Points `sibling_id`'s existing row at `image_id`, the row that was just
/// inserted pointing at it — the inverse of [`unlink_sibling`], for a pair
/// discovered across separate import batches (a same-batch pair already has
/// both sides set when `ImportScope::pair` builds the two rows together, see
/// [`insert_images_and_recalculate`]) rather than built together within one
/// `pair` call.
///
/// A DNG's `analysis_ready` flips to `true`, mirroring the effect `pair`
/// applies to a same-batch pair; the JPEG side is unaffected (already
/// `true`). `blur_score`/`is_blurry` are left alone: a paired DNG's score is
/// mirrored from its sibling by `blur_queue::copy_paired_dng_scores`, called
/// right after this in the same import.
///
/// Guarded by `raw_sibling_id IS NULL` and the affected-row count, not just
/// the id: `unpaired_images_for_session` is read before this transaction's
/// `BEGIN IMMEDIATE`, so between that read and this write another writer
/// could have paired or deleted `sibling_id` first. Silently overwriting
/// that link would leave the *other* writer's row pointing at `sibling_id`
/// while `sibling_id` now points elsewhere — a one-sided link. Returning an
/// error instead rolls back the whole transaction (see
/// `with_immediate_transaction`), so the new row this call was meant to
/// link is not left half-paired either.
///
/// # Errors
///
/// [`SessionError::Storage`] when `sibling_id` no longer exists or already
/// has a sibling.
fn link_sibling(conn: &Connection, sibling_id: Uuid, image_id: Uuid) -> Result<(), SessionError> {
    let changed = conn.execute(
        "UPDATE image SET raw_sibling_id = ?2, \
            analysis_ready = CASE WHEN format = 'dng' THEN 1 ELSE analysis_ready END \
         WHERE id = ?1 AND raw_sibling_id IS NULL",
        params![sibling_id.to_string(), image_id.to_string()],
    )?;
    if changed != 1 {
        return Err(SessionError::Storage(format!(
            "could not link sibling '{sibling_id}': it no longer exists or is already paired"
        )));
    }
    Ok(())
}

/// Unpaired JPEG/DNG images of `session_id`, as `(id, format, file_name)`
/// triples — `file_name` is the basename of each row's original
/// `source_path` (falling back to its stored `file_path` for a row imported
/// before `source_path` was tracked), for matching against a new candidate's
/// name with the exact same stem rule `pair_raw_siblings` uses in-batch.
///
/// Only rows with no sibling yet are returned: an already-paired image is
/// never a candidate for another, ambiguous link.
///
/// # Purity
///
/// Impure — reads the `image` table.
pub(crate) fn unpaired_images_for_session(
    conn: &Connection,
    session_id: Uuid,
) -> Result<Vec<(Uuid, ImageFormat, String)>, SessionError> {
    let mut stmt = conn.prepare(
        "SELECT id, format, COALESCE(source_path, file_path) FROM image
         WHERE session_id = ?1 AND raw_sibling_id IS NULL
           AND format IN ('jpeg', 'dng')",
    )?;
    let rows = stmt
        .query_map(params![session_id.to_string()], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let mut images = Vec::new();
    for (id, format, file_name) in rows {
        let Ok(id) = Uuid::parse_str(&id) else {
            continue;
        };
        let format = match format.as_str() {
            "jpeg" => ImageFormat::Jpeg,
            "dng" => ImageFormat::Dng,
            _ => continue,
        };
        images.push((id, format, file_name));
    }
    Ok(images)
}

/// Deletes one image row, unlinking its raw sibling when it had one.
///
/// The caller removes the file itself; this only touches the database. Runs
/// in one transaction, so a crash cannot leave the sibling pointing at a row
/// that no longer exists.
///
/// # Purity
///
/// Impure — deletes a row.
///
/// # Errors
///
/// [`SessionError::ImageNotFound`] if the id is unknown, [`SessionError::Db`]
/// on any database error.
pub fn delete_image_row(conn: &Connection, image_id: Uuid) -> Result<(), SessionError> {
    let image = get_image(conn, image_id)?;
    with_immediate_transaction(conn, |conn| {
        conn.execute(
            "DELETE FROM image WHERE id = ?1",
            params![image_id.to_string()],
        )?;
        if let Some(sibling_id) = image.raw_sibling_id {
            unlink_sibling(conn, sibling_id)?;
        }
        recalculate_session_date_range(conn, image.session_id)?;
        super::blur_queue::queue_finalization(conn, image.session_id)?;
        Ok(())
    })
}

/// Moves one image row to another session and points it at its relocated file.
///
/// The caller has already verified the sessions share a project and has
/// already moved the file to `new_file_path`. The moved image loses its pair
/// link and a DNG partner left behind is demoted; moving one half of a pair
/// never silently keeps a link across sessions. A moved DNG is demoted too:
/// it leaves its JPEG behind, so it is exactly as analysable as any other
/// lone DNG.
///
/// # Purity
///
/// Impure — updates a row.
///
/// # Errors
///
/// [`SessionError::ImageNotFound`] if the id is unknown, [`SessionError::Db`]
/// on any database error.
pub fn move_image_row(
    conn: &Connection,
    image_id: Uuid,
    target_session_id: Uuid,
    new_file_path: &str,
) -> Result<(), SessionError> {
    let image = get_image(conn, image_id)?;
    with_immediate_transaction(conn, |conn| {
        conn.execute(
            "UPDATE image SET session_id = ?2, file_path = ?3, raw_sibling_id = NULL, \
                analysis_ready = CASE WHEN format = 'dng' THEN 0 ELSE analysis_ready END, \
                is_blurry = CASE WHEN blur_score IS NULL THEN NULL ELSE is_blurry END \
             WHERE id = ?1",
            params![
                image_id.to_string(),
                target_session_id.to_string(),
                new_file_path
            ],
        )?;
        if let Some(sibling_id) = image.raw_sibling_id {
            unlink_sibling(conn, sibling_id)?;
        }
        recalculate_session_date_range(conn, image.session_id)?;
        super::blur_queue::queue_finalization(conn, image.session_id)?;
        recalculate_session_date_range(conn, target_session_id)?;
        super::blur_queue::queue_finalization(conn, target_session_id)?;
        Ok(())
    })
}

/// Re-derives `is_blurry` for every scored image in a session from the
/// session's current score distribution, in one transaction.
///
/// `classify` receives one image's `blur_score` and the leave-one-out
/// baseline stats (mean/stddev/count) of every *other* scored image in the
/// session, and decides whether that image is blurry. Running this once
/// over the whole session, rather than classifying each image incrementally
/// as it is inserted, makes the result depend only on the session's final
/// score set — not on import order or how many separate import runs it took
/// to assemble it. Every DNG — paired with a same-stem JPEG or standalone —
/// is excluded from the baseline and from direct classification: a DNG
/// preview's score sits on a different scale than a camera JPEG's, so
/// mixing it into a JPEG-dominated baseline is a format mismatch, not a
/// sharpness signal. A paired DNG mirrors its JPEG's flag instead (same
/// capture, so classifying it independently would double-count that
/// capture); a standalone DNG has no JPEG to mirror, so it is actively
/// cleared to unflagged (`is_blurry` set to `None`) rather than left
/// untouched — this also clears a flag left over from before a DNG was
/// excluded (an existing database) or from losing its JPEG partner
/// (deleted or moved away), since a paired DNG carries a copied
/// `blur_score` that would otherwise make it look already-classified. A
/// scored row with no `format` recorded (e.g. migrated before this column
/// existed) is treated as "not a DNG" and kept in the baseline, rather than
/// silently dropped by SQL's three-valued `NULL` logic.
///
/// Each row's leave-one-out baseline comes from
/// `super::blur_detection::leave_one_out_stats` in linear time. Updating
/// the session after a score, pairing or membership change keeps the flags
/// consistent with the current baseline.
///
/// # Purity
///
/// Impure — reads and updates the `image` table.
pub fn reclassify_session_blur(
    conn: &Connection,
    session_id: Uuid,
    classify: impl Fn(f64, &SessionBlurStats) -> bool,
) -> Result<(), SessionError> {
    with_immediate_transaction(conn, |conn| {
        reclassify_session_blur_in_transaction(conn, session_id, classify)
    })
}

/// Reclassifies blur flags within a caller-owned transaction.
pub(crate) fn reclassify_session_blur_in_transaction(
    conn: &Connection,
    session_id: Uuid,
    classify: impl Fn(f64, &SessionBlurStats) -> bool,
) -> Result<(), SessionError> {
    let scored: Vec<(String, f64)> = {
        let mut stmt = conn.prepare(
            "SELECT id, blur_score FROM image
                 WHERE session_id = ?1 AND blur_score IS NOT NULL
                   AND (format IS NULL OR format != 'dng')",
        )?;
        let rows = stmt.query_map(params![session_id.to_string()], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })?;
        rows.collect::<Result<_, _>>()?
    };
    let scores: Vec<f64> = scored.iter().map(|(_, score)| *score).collect();
    let stats = super::blur_detection::leave_one_out_stats(&scores);
    let mut update = conn.prepare("UPDATE image SET is_blurry = ?1 WHERE id = ?2")?;
    for ((id, score), stats) in scored.iter().zip(stats.iter()) {
        update.execute(params![i64::from(classify(*score, stats)), id])?;
    }
    // A paired DNG is the same capture as its JPEG: mirror its flag.
    conn.execute(
        "UPDATE image SET is_blurry =
                 (SELECT j.is_blurry FROM image j WHERE j.id = image.raw_sibling_id)
             WHERE session_id = ?1 AND format = 'dng' AND raw_sibling_id IS NOT NULL",
        params![session_id.to_string()],
    )?;
    // A DNG with no JPEG partner is never classified (see the query
    // above), so clear any flag left over from before it was excluded
    // or unlinked — a stale flag from a prior score-it-independently
    // pass, or one orphaned when its JPEG was deleted or moved away.
    conn.execute(
        "UPDATE image SET is_blurry = NULL
             WHERE session_id = ?1 AND format = 'dng' AND raw_sibling_id IS NULL",
        params![session_id.to_string()],
    )?;
    Ok(())
}

/// Lists the content hashes of every image already stored in a project.
///
/// This is the duplicate scope for an import: an image is a duplicate when
/// its hash matches one of these, even if it lives in a different session.
/// Rows without a hash (migrated from before copy-on-import) are skipped —
/// they cannot prove a duplicate.
///
/// # Purity
///
/// Impure — reads from the database.
///
/// # Returns
///
/// `(image_id, content_hash)` pairs ordered by image id, so the first entry
/// for a repeated hash is stable across calls.
pub fn known_hashes_for_project(
    conn: &Connection,
    project_id: Uuid,
) -> Result<Vec<(String, crate::models::image::ContentHash)>, SessionError> {
    let mut stmt = conn.prepare(
        "SELECT i.id, i.content_hash FROM image i
         JOIN session s ON s.id = i.session_id
         WHERE s.project_id = ?1 AND i.content_hash IS NOT NULL AND i.content_hash <> ''
         ORDER BY i.id",
    )?;
    let hashes = stmt
        .query_map(params![project_id.to_string()], |row| {
            let id: String = row.get(0)?;
            let hash: String = row.get(1)?;
            Ok((id, crate::models::image::ContentHash(hash)))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(hashes)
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
fn compute_date_range(images: &[Image]) -> Option<(NaiveDateTime, NaiveDateTime)> {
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

/// Errors with [`SessionError::NotFound`] when an `UPDATE`/`DELETE` touched no row.
fn require_changed(rows: usize, session_id: Uuid) -> Result<(), SessionError> {
    if rows == 0 {
        return Err(SessionError::NotFound { session_id });
    }
    Ok(())
}

fn uuid_col(row: &Row, idx: usize) -> rusqlite::Result<Uuid> {
    let raw: String = row.get(idx)?;
    Uuid::parse_str(&raw).map_err(|e| conversion_err(idx, rusqlite::types::Type::Text, e))
}

fn row_to_session(row: &Row) -> rusqlite::Result<Session> {
    let name: String = row.get(2)?;
    let date_start: Option<String> = row.get(3)?;
    let date_end: Option<String> = row.get(4)?;
    let status: String = row.get(5)?;
    let created_at: String = row.get(6)?;
    let updated_at: String = row.get(7)?;

    Ok(Session {
        id: uuid_col(row, 0)?,
        project_id: uuid_col(row, 1)?,
        name,
        date_start: date_start
            .map(|value| {
                naive_from_db(&value).map_err(|e| conversion_err(3, rusqlite::types::Type::Text, e))
            })
            .transpose()?,
        date_end: date_end
            .map(|value| {
                naive_from_db(&value).map_err(|e| conversion_err(4, rusqlite::types::Type::Text, e))
            })
            .transpose()?,
        status: SessionStatus::from_db(&status).ok_or_else(|| {
            conversion_err(
                5,
                rusqlite::types::Type::Text,
                std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    format!("unknown session status {status:?}"),
                ),
            )
        })?,
        created_at: created_at
            .parse()
            .map_err(|e| conversion_err(6, rusqlite::types::Type::Text, e))?,
        updated_at: updated_at
            .parse()
            .map_err(|e| conversion_err(7, rusqlite::types::Type::Text, e))?,
    })
}

fn row_to_image(row: &Row) -> rusqlite::Result<Image> {
    let file_path: String = row.get(2)?;
    let location_lat: Option<f64> = row.get(3)?;
    let location_lon: Option<f64> = row.get(4)?;
    let captured_at: Option<String> = row.get(5)?;
    let gps_altitude_m: Option<f64> = row.get(6)?;
    let width: Option<i64> = row.get(7)?;
    let height: Option<i64> = row.get(8)?;
    let format: Option<String> = row.get(9)?;
    let make: Option<String> = row.get(10)?;
    let camera_model: Option<String> = row.get(11)?;
    let source_path: Option<String> = row.get(12)?;
    let content_hash: Option<String> = row.get(13)?;
    let file_size: Option<i64> = row.get(14)?;
    let raw_sibling_id: Option<String> = row.get(15)?;
    let analysis_ready: Option<i64> = row.get(16)?;
    let blur_score: Option<f64> = row.get(17)?;
    let is_blurry: Option<i64> = row.get(18)?;
    let heading_deg: Option<f64> = row.get(19)?;

    let captured_at = captured_at
        .map(|s| naive_from_db(&s).map_err(|e| conversion_err(5, rusqlite::types::Type::Text, e)))
        .transpose()?;
    // Width/height are written by `insert_image` from `u32`, so any stored
    // value outside `u32` range is corrupt data, not a missing value.
    let width = width
        .map(|v| u32::try_from(v).map_err(|e| conversion_err(7, rusqlite::types::Type::Integer, e)))
        .transpose()?;
    let height = height
        .map(|v| u32::try_from(v).map_err(|e| conversion_err(8, rusqlite::types::Type::Integer, e)))
        .transpose()?;
    // Written from `u64`; a negative or non-representable value is corruption.
    let file_size = file_size
        .map(|v| {
            u64::try_from(v).map_err(|e| conversion_err(14, rusqlite::types::Type::Integer, e))
        })
        .transpose()?;
    let raw_sibling_id = raw_sibling_id
        .map(|raw| {
            Uuid::parse_str(&raw).map_err(|e| conversion_err(15, rusqlite::types::Type::Text, e))
        })
        .transpose()?;
    // Stored as 0/1; anything else is not a boolean this code wrote.
    let analysis_ready = analysis_ready
        .map(|v| match v {
            0 => Ok(false),
            1 => Ok(true),
            other => Err(conversion_err(
                16,
                rusqlite::types::Type::Integer,
                std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    format!("analysis_ready must be 0 or 1, found {other}"),
                ),
            )),
        })
        .transpose()?;
    // Stored as 0/1; anything else is not a boolean this code wrote.
    let is_blurry = is_blurry
        .map(|v| match v {
            0 => Ok(false),
            1 => Ok(true),
            other => Err(conversion_err(
                18,
                rusqlite::types::Type::Integer,
                std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    format!("is_blurry must be 0 or 1, found {other}"),
                ),
            )),
        })
        .transpose()?;

    Ok(Image {
        id: uuid_col(row, 0)?,
        session_id: uuid_col(row, 1)?,
        file_path,
        location_lat,
        location_lon,
        captured_at,
        gps_altitude_m,
        width,
        height,
        format,
        make,
        camera_model,
        source_path,
        content_hash,
        file_size,
        raw_sibling_id,
        analysis_ready,
        blur_score,
        heading_deg,
        is_blurry,
    })
}

/// Canonical text encoding for timezone-naive timestamps in SQLite
/// (`date_start`, `date_end`, `captured_at`).
///
/// `NaiveDateTime::to_string` emits a space separator that `str::parse`
/// cannot read back, so timestamps must go through this helper instead.
fn naive_to_db(dt: NaiveDateTime) -> String {
    dt.format("%Y-%m-%dT%H:%M:%S").to_string()
}

/// Parses a timestamp column written by [`naive_to_db`]. Also accepts the
/// legacy space-separated form (with optional fractional seconds) written
/// by legacy databases.
fn naive_from_db(s: &str) -> Result<NaiveDateTime, chrono::ParseError> {
    NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S%.f")
        .or_else(|_| NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S%.f"))
}

/// Wraps a parse error (UUID or `NaiveDateTime`) as a proper
/// `rusqlite::Error::FromSqlConversionFailure` for a given column, so
/// callers get a real `rusqlite::Error` instead of a made-up variant.
fn conversion_err(
    col: usize,
    ty: rusqlite::types::Type,
    err: impl std::error::Error + Send + Sync + 'static,
) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(col, ty, Box::new(err))
}

#[cfg(test)]
mod tests;
