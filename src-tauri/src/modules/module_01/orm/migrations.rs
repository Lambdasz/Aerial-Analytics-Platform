//! Diesel migrations and legacy SQLite upgrade logic for Module 1.
//!
//! Uses `diesel_migrations::embed_migrations!` for versioned SQL schema
//! management while preserving crash-safe recovery and legacy `image` table
//! upgrades for existing pre-Diesel `aerial.db` databases.

use diesel::connection::SimpleConnection;
use diesel::prelude::*;
use diesel::sql_types::{BigInt, Nullable, Text};
use diesel::QueryableByName;
use diesel_migrations::{embed_migrations, EmbeddedMigrations, MigrationHarness};

use super::blur_queue::queue_legacy_exposure_backfill_in_db;
use super::models::NewSchemaMigration;
use super::schema::{image, schema_migration, session};
use super::SessionStore;
use crate::modules::module_01::error::SessionError;

/// Embedded Diesel migrations for Module 1 (`src-tauri/migrations`).
pub const MIGRATIONS: EmbeddedMigrations = embed_migrations!("migrations");

const DATE_RANGE_MIGRATION: &str = "session_capture_date_range_v1";

/// Canonical `image` table columns, shared with legacy table upgrades.
pub(in crate::modules::module_01) const IMAGE_SCHEMA: &[(&str, &str)] = &[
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

#[derive(QueryableByName)]
struct ExistsRow {
    #[diesel(sql_type = BigInt)]
    found: i64,
}

#[derive(QueryableByName)]
struct SqlRow {
    #[diesel(sql_type = Text)]
    sql: String,
}

#[derive(QueryableByName)]
struct ColumnInfoRow {
    #[diesel(sql_type = Text)]
    name: String,
    #[diesel(sql_type = Text, column_name = "type")]
    type_: String,
    #[diesel(sql_type = BigInt)]
    notnull: i64,
    #[diesel(sql_type = Nullable<Text>)]
    dflt_value: Option<String>,
    #[diesel(sql_type = BigInt)]
    pk: i64,
}

#[derive(QueryableByName)]
struct IndexListRow {
    #[diesel(sql_type = Text)]
    name: String,
    #[diesel(sql_type = Text)]
    origin: String,
}

#[derive(QueryableByName)]
struct IndexInfoRow {
    #[diesel(sql_type = Nullable<Text>)]
    name: Option<String>,
}

impl SessionStore {
    /// Upgrades any pre-Diesel `image` table safely, runs pending Diesel
    /// migrations, and completes one-time legacy data backfills.
    pub fn run_migrations(&self) -> Result<(), SessionError> {
        self.with_db(run_migrations_on_conn)
    }
}

/// Runs Module 1 schema recovery, Diesel migrations, and one-time data
/// backfills on an open Diesel `SqliteConnection`.
pub(crate) fn run_migrations_on_conn(db: &mut SqliteConnection) -> Result<(), SessionError> {
    recover_image_table_in_db(db)?;
    upgrade_legacy_image_table_in_db(db)?;
    db.run_pending_migrations(MIGRATIONS)
        .map_err(|err| SessionError::Storage(format!("module 1 diesel migration failed: {err}")))?;
    backfill_legacy_session_dates_in_db(db)?;
    queue_legacy_exposure_backfill_in_db(db)?;
    Ok(())
}

fn is_image_column(name: &str) -> bool {
    IMAGE_SCHEMA.iter().any(|(column, _)| *column == name)
}

fn quote_ident(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

pub(in crate::modules::module_01) fn image_table_columns_ddl() -> String {
    IMAGE_SCHEMA
        .iter()
        .map(|(name, ddl)| format!("{name} {ddl}"))
        .collect::<Vec<_>>()
        .join(", ")
}

fn column_ddl(column: &ColumnInfoRow) -> String {
    let base = format!("{} {}", quote_ident(&column.name), column.type_);
    let with_null = if column.notnull != 0 {
        format!("{base} NOT NULL")
    } else {
        base
    };
    match &column.dflt_value {
        Some(default) => format!("{with_null} DEFAULT ({default})"),
        None => with_null,
    }
}

pub(in crate::modules::module_01) fn table_exists(
    db: &mut SqliteConnection,
    table: &str,
) -> Result<bool, SessionError> {
    let rows = diesel::sql_query(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?) AS found",
    )
    .bind::<Text, _>(table)
    .load::<ExistsRow>(db)?;
    Ok(rows.first().is_some_and(|row| row.found != 0))
}

fn table_is_empty(db: &mut SqliteConnection, table: &str) -> Result<bool, SessionError> {
    let quoted = quote_ident(table);
    let rows = diesel::sql_query(format!(
        "SELECT EXISTS(SELECT 1 FROM {quoted} LIMIT 1) AS found"
    ))
    .load::<ExistsRow>(db)?;
    Ok(rows.first().is_none_or(|row| row.found == 0))
}

fn table_info(db: &mut SqliteConnection, table: &str) -> Result<Vec<ColumnInfoRow>, SessionError> {
    Ok(diesel::sql_query(format!("PRAGMA table_info({table})")).load::<ColumnInfoRow>(db)?)
}

fn skip_quoted(rest: &[u8], quote: u8) -> &[u8] {
    match rest {
        [] => &[],
        [first, next, tail @ ..] if *first == quote && *next == quote => skip_quoted(tail, quote),
        [first, tail @ ..] if *first == quote => tail,
        [_, tail @ ..] => skip_quoted(tail, quote),
    }
}

fn skip_until(rest: &[u8], delim: u8) -> &[u8] {
    rest.iter()
        .position(|b| *b == delim)
        .map_or(&[][..], |idx| &rest[idx + 1..])
}

fn skip_block_comment(rest: &[u8]) -> &[u8] {
    rest.windows(2)
        .position(|pair| pair == b"*/")
        .map_or(&[][..], |idx| &rest[idx + 2..])
}

fn scan_unquoted_words(sql: &str, rest: &[u8], acc: Vec<String>) -> Vec<String> {
    match rest {
        [] => acc,
        [q @ (b'\'' | b'"' | b'`'), tail @ ..] => {
            scan_unquoted_words(sql, skip_quoted(tail, *q), acc)
        }
        [b'[', tail @ ..] => scan_unquoted_words(sql, skip_until(tail, b']'), acc),
        [b'-', b'-', tail @ ..] => scan_unquoted_words(sql, skip_until(tail, b'\n'), acc),
        [b'/', b'*', tail @ ..] => scan_unquoted_words(sql, skip_block_comment(tail), acc),
        [byte, ..] if byte.is_ascii_alphabetic() || *byte == b'_' => {
            let len = rest
                .iter()
                .position(|b| !(b.is_ascii_alphanumeric() || *b == b'_'))
                .unwrap_or(rest.len());
            let offset = sql.len() - rest.len();
            let word = sql[offset..offset + len].to_ascii_uppercase();
            let next_acc: Vec<String> = acc.into_iter().chain(std::iter::once(word)).collect();
            scan_unquoted_words(sql, &rest[len..], next_acc)
        }
        [_, tail @ ..] => scan_unquoted_words(sql, tail, acc),
    }
}

/// Returns SQL words outside quoted strings, identifiers, and comments.
fn unquoted_sql_words(sql: &str) -> Vec<String> {
    scan_unquoted_words(sql, sql.as_bytes(), Vec::new())
}

fn available_rowid_alias(names: &[&str]) -> Option<&'static str> {
    ["rowid", "_rowid_", "oid"]
        .into_iter()
        .find(|alias| !names.iter().any(|name| name.eq_ignore_ascii_case(alias)))
}

fn user_indexes_on_image(db: &mut SqliteConnection) -> Result<Vec<String>, SessionError> {
    let rows = diesel::sql_query(
        "SELECT sql FROM sqlite_master
         WHERE type = 'index' AND tbl_name = 'image' AND sql IS NOT NULL
         ORDER BY name",
    )
    .load::<SqlRow>(db)?;
    Ok(rows.into_iter().map(|r| r.sql).collect())
}

fn reject_unrebuildable_columns(
    db: &mut SqliteConnection,
    columns: &[ColumnInfoRow],
) -> Result<(), SessionError> {
    let refuse = |name: &str, what: &str| {
        SessionError::MigrationRefused(format!(
            "image column '{name}' participates in an unsupported {what}"
        ))
    };
    let ddl =
        diesel::sql_query("SELECT sql FROM sqlite_schema WHERE type = 'table' AND name = 'image'")
            .load::<SqlRow>(db)?
            .into_iter()
            .next()
            .map(|row| row.sql)
            .unwrap_or_default();

    const UNSUPPORTED_KEYWORDS: [&str; 8] = [
        "CHECK",
        "COLLATE",
        "GENERATED",
        "STRICT",
        "WITHOUT",
        "CONFLICT",
        "AUTOINCREMENT",
        "DEFERRABLE",
    ];
    if let Some(word) = unquoted_sql_words(&ddl).into_iter().find(|word| {
        UNSUPPORTED_KEYWORDS
            .iter()
            .any(|kw| word.eq_ignore_ascii_case(kw))
    }) {
        return Err(SessionError::MigrationRefused(format!(
            "image table contains {word}"
        )));
    }

    let unsupported = diesel::sql_query(
        "SELECT (
            EXISTS (SELECT 1 FROM pragma_foreign_key_list('image')
               WHERE \"from\" != 'session_id' OR \"table\" != 'session' OR \"to\" IS NOT 'id'
                  OR on_delete != 'NO ACTION' OR on_update != 'NO ACTION')
            OR EXISTS (SELECT 1 FROM pragma_table_xinfo('image') WHERE hidden != 0)
            OR EXISTS (SELECT 1 FROM sqlite_schema WHERE type = 'trigger' AND tbl_name = 'image')
            OR EXISTS (SELECT 1 FROM sqlite_schema s JOIN pragma_foreign_key_list(s.name) fk
                       WHERE s.type = 'table' AND fk.\"table\" = 'image' COLLATE NOCASE)
         ) AS found",
    )
    .load::<ExistsRow>(db)?
    .first()
    .is_some_and(|row| row.found != 0);

    if unsupported {
        return Err(SessionError::MigrationRefused(
            "image table has a foreign key, generated column, or trigger that the rebuild cannot preserve"
                .into(),
        ));
    }

    if let Some(column) = columns.iter().find(|c| c.name != "id" && c.pk != 0) {
        return Err(refuse(&column.name, "PRIMARY KEY"));
    }

    let unique_indexes: Vec<String> = diesel::sql_query("PRAGMA index_list(image)")
        .load::<IndexListRow>(db)?
        .into_iter()
        .filter(|idx| idx.origin == "u")
        .map(|idx| idx.name)
        .collect();

    unique_indexes.into_iter().try_for_each(|index| {
        let indexed: Vec<Option<String>> =
            diesel::sql_query(format!("PRAGMA index_info({})", quote_ident(&index)))
                .load::<IndexInfoRow>(db)?
                .into_iter()
                .map(|row| row.name)
                .collect();
        if indexed.len() != 1 || indexed.first().and_then(|n| n.as_deref()) != Some("file_path") {
            return Err(refuse(
                &indexed.into_iter().flatten().collect::<Vec<_>>().join(", "),
                "UNIQUE constraint",
            ));
        }
        Ok(())
    })
}

fn recover_image_table_in_db(db: &mut SqliteConnection) -> Result<(), SessionError> {
    if !table_exists(db, "image_new")? {
        return Ok(());
    }
    let has_image = table_exists(db, "image")?;
    let keep_old = has_image && (table_is_empty(db, "image_new")? || !table_is_empty(db, "image")?);
    db.immediate_transaction(|db| {
        if keep_old {
            db.batch_execute("DROP TABLE image_new")?;
        } else {
            if has_image {
                db.batch_execute("DROP TABLE image")?;
            }
            db.batch_execute("ALTER TABLE image_new RENAME TO image")?;
        }
        Ok(())
    })
}

/// Upgrades an already-existing legacy `image` table in-place or via a
/// crash-safe rebuild. When `image` does not exist yet, Diesel's baseline
/// migration creates it.
fn upgrade_legacy_image_table_in_db(db: &mut SqliteConnection) -> Result<(), SessionError> {
    if !table_exists(db, "image")? {
        return Ok(());
    }

    let columns = table_info(db, "image")?;
    let names: Vec<&str> = columns.iter().map(|c| c.name.as_str()).collect();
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

    if missing.is_empty() && nullable_locations {
        return Ok(());
    }

    if nullable_locations
        && missing
            .iter()
            .all(|(_, ddl)| matches!(*ddl, "TEXT" | "REAL" | "INTEGER"))
    {
        return db.immediate_transaction(|db| {
            missing
                .iter()
                .try_for_each(|(name, ddl)| -> Result<(), SessionError> {
                    db.batch_execute(&format!("ALTER TABLE image ADD COLUMN {name} {ddl}"))?;
                    Ok(())
                })
        });
    }

    reject_unrebuildable_columns(db, &columns)?;

    if !names.contains(&"id") {
        return Err(SessionError::MigrationRefused(
            "image table lacks an id column".to_string(),
        ));
    }

    let extra_columns: Vec<&ColumnInfoRow> = columns
        .iter()
        .filter(|col| !is_image_column(&col.name))
        .collect();

    let shared_list = IMAGE_SCHEMA
        .iter()
        .map(|(name, _)| *name)
        .filter(|name| names.contains(name))
        .map(quote_ident)
        .chain(extra_columns.iter().map(|col| quote_ident(&col.name)))
        .collect::<Vec<_>>()
        .join(", ");

    let rowid_column = available_rowid_alias(&names).map(quote_ident);
    let column_list = rowid_column
        .as_ref()
        .map(|rowid| format!("{rowid}, {shared_list}"))
        .unwrap_or(shared_list);

    let extra_ddl: Vec<String> = extra_columns.into_iter().map(column_ddl).collect();
    let base_ddl = image_table_columns_ddl();
    let ddl = if extra_ddl.is_empty() {
        base_ddl
    } else {
        format!(
            "{base_ddl},\n            {}",
            extra_ddl.join(",\n            ")
        )
    };

    let user_indexes = user_indexes_on_image(db)?;

    db.immediate_transaction(|db| {
        db.batch_execute(&format!(
            "DROP TABLE IF EXISTS image_new;
             CREATE TABLE image_new ({ddl});
             INSERT INTO image_new ({column_list}) SELECT {column_list} FROM image;
             DROP TABLE image;
             ALTER TABLE image_new RENAME TO image;"
        ))?;
        user_indexes
            .iter()
            .try_for_each(|index_sql| -> Result<(), SessionError> {
                db.batch_execute(index_sql)?;
                Ok(())
            })
    })
}

fn backfill_legacy_session_dates_in_db(db: &mut SqliteConnection) -> Result<(), SessionError> {
    use itertools::Itertools;

    db.immediate_transaction(|db| {
        let first_run = diesel::insert_or_ignore_into(schema_migration::table)
            .values(NewSchemaMigration {
                name: DATE_RANGE_MIGRATION,
            })
            .execute(db)?;
        if first_run != 0 {
            let captured: Vec<(String, Option<String>)> = image::table
                .filter(image::captured_at.is_not_null())
                .select((image::session_id, image::captured_at))
                .load(db)?;
            let ranges: std::collections::HashMap<String, (String, String)> = captured
                .into_iter()
                .filter_map(|(session_id, captured_at)| {
                    captured_at.map(|raw| (session_id, raw.replace(' ', "T")))
                })
                .into_group_map()
                .into_iter()
                .filter_map(|(session_id, timestamps)| {
                    let min_ts = timestamps.iter().min()?.clone();
                    let max_ts = timestamps.into_iter().max()?;
                    Some((session_id, (min_ts, max_ts)))
                })
                .collect();
            diesel::update(session::table)
                .set((
                    session::date_start.eq(None::<String>),
                    session::date_end.eq(None::<String>),
                ))
                .execute(db)?;
            ranges.into_iter().try_for_each(
                |(session_id, (start, end))| -> Result<(), SessionError> {
                    diesel::update(session::table.find(&session_id))
                        .set((
                            session::date_start.eq(Some(start)),
                            session::date_end.eq(Some(end)),
                        ))
                        .execute(db)?;
                    Ok(())
                },
            )?;
        }
        Ok(())
    })
}
