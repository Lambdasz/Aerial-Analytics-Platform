//! Module 1 persistence backed by Diesel ORM (`SessionStore`).
//!
//! Every SQLite read, write, transaction, and schema migration for Module 1
//! runs through [`SessionStore`].

use std::borrow::Cow;
use std::collections::{BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use chrono::Utc;
use diesel::connection::SimpleConnection;
use diesel::dsl::{avg, count_star};
use diesel::prelude::*;
use uuid::Uuid;

use crate::models::duplicate_match::DuplicateMatch;
use crate::models::session::ProjectImageStats;
use crate::models::{Image, Project, Session, SessionStatus};

use super::db_rows::{Checked, StoredImage, StoredProject, StoredSession};
use super::error::SessionError;
use super::flight_session::{new_project, new_session};

pub(super) mod backfills;
pub(super) mod blur_queue;
pub(super) mod drone_profiles;
pub(super) mod flight_session;
pub(super) mod migrations;
pub(super) mod models;
pub(super) mod schema;

use models::{
    NewProject, NewSession, ProjectChangeset, SessionNameChangeset, SessionStatusChangeset,
};
use schema::{image, project, session};

/// Atomic library-sweep inputs read under a single store lock.
pub(crate) struct LibrarySweepSnapshot {
    pub paths: Vec<String>,
    pub scopes: HashSet<(String, String)>,
}

/// An independently configured connection for routine queries. Compound
/// writes stay on the connection that owns their transaction.
/// Clones share that one connection, so a background task can own a handle.
#[derive(Clone)]
pub struct SessionStore {
    path: PathBuf,
    connection: Arc<Mutex<Option<SqliteConnection>>>,
}

impl SessionStore {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            connection: Arc::new(Mutex::new(None)),
        }
    }

    fn with_db<T>(
        &self,
        operation: impl FnOnce(&mut SqliteConnection) -> Result<T, SessionError>,
    ) -> Result<T, SessionError> {
        let mut guard = self
            .connection
            .lock()
            .map_err(|error| SessionError::LockPoisoned(error.to_string()))?;
        let connection = match &mut *guard {
            Some(connection) => connection,
            slot => slot.insert(open(&self.path)?),
        };
        operation(connection)
    }

    pub(crate) fn create_project(
        &self,
        name: String,
        description: Option<String>,
    ) -> Result<Project, SessionError> {
        let value = new_project(name, description);
        let id_str = value.id.to_string();
        let created_at = value.created_at.to_rfc3339();
        let updated_at = value.updated_at.to_rfc3339();
        self.with_db(|db| {
            diesel::insert_into(project::table)
                .values(NewProject {
                    id: &id_str,
                    name: &value.name,
                    description: value.description.as_deref(),
                    created_at: &created_at,
                    updated_at: &updated_at,
                })
                .execute(db)?;
            Ok(value)
        })
    }

    pub(crate) fn get_project(&self, id: Uuid) -> Result<Project, SessionError> {
        self.with_db(|db| get_project(db, id))
    }

    pub(crate) fn list_projects(&self) -> Result<Vec<Project>, SessionError> {
        self.with_db(|db| {
            project::table
                .order(project::updated_at.desc())
                .select(StoredProject::as_select())
                .load(db)?
                .into_iter()
                .map(StoredProject::into_model)
                .collect()
        })
    }

    pub(crate) fn update_project(
        &self,
        id: Uuid,
        name: String,
        description: Option<String>,
    ) -> Result<Project, SessionError> {
        self.with_db(|db| {
            db.immediate_transaction(|db| {
                let updated_at = Utc::now().to_rfc3339();
                let rows = diesel::update(project::table.find(id.to_string()))
                    .set(ProjectChangeset {
                        name: &name,
                        description: description.as_deref(),
                        updated_at: &updated_at,
                    })
                    .execute(db)?;
                if rows == 0 {
                    return Err(SessionError::ProjectNotFound { project_id: id });
                }
                get_project(db, id)
            })
        })
    }

    pub(crate) fn create_session(
        &self,
        project_id: Uuid,
        name: Option<String>,
    ) -> Result<Session, SessionError> {
        let value = new_session(project_id, name);
        let id_str = value.id.to_string();
        let project_str = project_id.to_string();
        let created_at = value.created_at.to_rfc3339();
        let updated_at = value.updated_at.to_rfc3339();
        self.with_db(|db| {
            db.immediate_transaction(|db| {
                get_project(db, project_id)?;
                diesel::insert_into(session::table)
                    .values(NewSession {
                        id: &id_str,
                        project_id: &project_str,
                        name: &value.name,
                        date_start: None,
                        date_end: None,
                        status: value.status.as_str(),
                        created_at: &created_at,
                        updated_at: &updated_at,
                    })
                    .execute(db)?;
                Ok(value)
            })
        })
    }

    pub(crate) fn get_session(&self, id: Uuid) -> Result<Session, SessionError> {
        self.with_db(|db| get_session(db, id))
    }

    pub(crate) fn get_sessions_by_project(
        &self,
        project_id: Uuid,
    ) -> Result<Vec<Session>, SessionError> {
        self.with_db(|db| {
            session::table
                .filter(session::project_id.eq(project_id.to_string()))
                .order((
                    session::date_start.is_null(),
                    session::date_start,
                    session::created_at,
                ))
                .select(StoredSession::as_select())
                .load(db)?
                .into_iter()
                .map(StoredSession::into_model)
                .collect()
        })
    }

    pub(crate) fn update_session_name(
        &self,
        id: Uuid,
        name: String,
    ) -> Result<Session, SessionError> {
        self.with_db(|db| {
            db.immediate_transaction(|db| {
                let updated_at = Utc::now().to_rfc3339();
                diesel::update(session::table.find(id.to_string()))
                    .set(SessionNameChangeset {
                        name: &name,
                        updated_at: &updated_at,
                    })
                    .execute(db)?;
                get_session(db, id)
            })
        })
    }

    pub(crate) fn update_session_status(
        &self,
        id: Uuid,
        status: SessionStatus,
    ) -> Result<Session, SessionError> {
        self.with_db(|db| {
            db.immediate_transaction(|db| {
                let updated_at = Utc::now().to_rfc3339();
                diesel::update(session::table.find(id.to_string()))
                    .set(SessionStatusChangeset {
                        status: status.as_str(),
                        updated_at: &updated_at,
                    })
                    .execute(db)?;
                get_session(db, id)
            })
        })
    }

    pub(crate) fn get_images_by_session(&self, id: Uuid) -> Result<Vec<Image>, SessionError> {
        self.with_db(|db| {
            image::table
                .filter(image::session_id.eq(id.to_string()))
                .order(image::file_path)
                .select(StoredImage::as_select())
                .load(db)?
                .into_iter()
                .map(StoredImage::into_model)
                .collect()
        })
    }

    pub(crate) fn get_image(&self, id: Uuid) -> Result<Image, SessionError> {
        self.with_db(|db| {
            image::table
                .find(id.to_string())
                .select(StoredImage::as_select())
                .first(db)
                .optional()?
                .ok_or(SessionError::ImageNotFound { image_id: id })?
                .into_model()
        })
    }

    /// `None` when no row holds this library path, e.g. an image outside the
    /// app library.
    pub(crate) fn find_image_by_path(
        &self,
        file_path: &str,
    ) -> Result<Option<Image>, SessionError> {
        self.with_db(|db| {
            image::table
                .filter(image::file_path.eq(file_path))
                .select(StoredImage::as_select())
                .first(db)
                .optional()?
                .map(StoredImage::into_model)
                .transpose()
        })
    }

    /// Every stored copy path. A file under the library root that is not in
    /// this list has no row pointing at it.
    #[cfg(test)]
    pub(crate) fn all_image_paths(&self) -> Result<Vec<String>, SessionError> {
        self.with_db(all_image_paths_in_db)
    }

    /// `(project_id, session_id)` of every session. The orphan sweep only
    /// touches sessions this database knows about.
    #[cfg(test)]
    pub(crate) fn known_session_scopes(&self) -> Result<HashSet<(String, String)>, SessionError> {
        self.with_db(known_session_scopes_in_db)
    }

    /// Reads both the image paths and known session scopes under one exclusive
    /// store lock so a concurrent move/import cannot split the snapshot.
    pub(crate) fn library_sweep_snapshot(&self) -> Result<LibrarySweepSnapshot, SessionError> {
        self.with_db(|db| {
            Ok(LibrarySweepSnapshot {
                paths: all_image_paths_in_db(db)?,
                scopes: known_session_scopes_in_db(db)?,
            })
        })
    }

    pub(crate) fn get_duplicate_matches(
        &self,
        project_id: Uuid,
        image_ids: Vec<Uuid>,
    ) -> Result<Vec<DuplicateMatch>, SessionError> {
        if image_ids.is_empty() {
            return Ok(Vec::new());
        }
        let image_ids: Vec<_> = image_ids
            .into_iter()
            .map(|id| id.to_string())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let project_id = project_id.to_string();
        self.with_db(|db| {
            // Keep the chunks in one read snapshot. Allow room for the project
            // bind under SQLite's historical 999-variable limit.
            db.transaction(|db| {
                image_ids.chunks(900).try_fold(
                    Vec::new(),
                    |acc, chunk| -> Result<_, SessionError> {
                        let rows = image::table
                            .inner_join(session::table)
                            .filter(session::project_id.eq(&project_id))
                            .filter(image::id.eq_any(chunk))
                            .select((image::id, image::file_path, session::id, session::name))
                            .load::<(String, String, String, String)>(db)?;
                        let chunk_matches =
                            rows.into_iter()
                                .map(
                                    |(image_id, path, session_id, session_name)| DuplicateMatch {
                                        image_id,
                                        file_name: Path::new(&path)
                                            .file_name()
                                            .and_then(|name| name.to_str())
                                            .unwrap_or(&path)
                                            .to_owned(),
                                        session_id,
                                        session_name,
                                    },
                                );
                        Ok(acc.into_iter().chain(chunk_matches).collect())
                    },
                )
            })
        })
    }

    pub(crate) fn count_images_by_project(&self, id: Uuid) -> Result<u32, SessionError> {
        self.with_db(|db| {
            let count = image::table
                .inner_join(session::table)
                .filter(session::project_id.eq(id.to_string()))
                .count()
                .get_result::<i64>(db)?;
            Ok(count as u32)
        })
    }

    pub(crate) fn get_project_image_stats(
        &self,
        id: Uuid,
    ) -> Result<ProjectImageStats, SessionError> {
        self.with_db(|db| {
            let (image_count, average_sharpness) = image::table
                .inner_join(session::table)
                .filter(session::project_id.eq(id.to_string()))
                .select((count_star(), avg(image::blur_score)))
                .get_result::<(i64, Option<f64>)>(db)?;
            Ok(ProjectImageStats {
                image_count,
                average_sharpness,
            })
        })
    }
}

fn open(path: &Path) -> Result<SqliteConnection, SessionError> {
    let url = sqlite_url(path)?;
    let mut connection = SqliteConnection::establish(&url)
        .map_err(|error| SessionError::OrmConnection(error.to_string()))?;
    connection.batch_execute("PRAGMA busy_timeout = 5000; PRAGMA foreign_keys = ON;")?;
    Ok(connection)
}

/// Keeps SQLite URI options intact for UTF-8 inputs. Unix filenames that need
/// raw bytes use a URI so Diesel's string API can still address the same file.
fn sqlite_url(path: &Path) -> Result<Cow<'_, str>, SessionError> {
    if let Some(path) = path.to_str() {
        return Ok(Cow::Borrowed(path));
    }

    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;

        // Percent-encoding as in RFC 3986: unsafe bytes become %XX with uppercase hex
        // digits (section 2.1); letters, digits and -._~ stay as they are (section 2.3).
        // https://www.rfc-editor.org/rfc/rfc3986#section-2.1
        // SQLite URI filenames and `mode=rwc`: https://www.sqlite.org/uri.html
        const HEX: &[u8; 16] = b"0123456789ABCDEF";
        let absolute = std::path::absolute(path)
            .map_err(|error| SessionError::OrmConnection(error.to_string()))?;
        let encoded: String = absolute
            .as_os_str()
            .as_bytes()
            .iter()
            .flat_map(|&byte| {
                if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
                    vec![char::from(byte)]
                } else {
                    vec![
                        '%',
                        char::from(HEX[usize::from(byte >> 4)]),
                        char::from(HEX[usize::from(byte & 0x0f)]),
                    ]
                }
            })
            .collect();
        Ok(Cow::Owned(format!("file:{encoded}?mode=rwc")))
    }

    #[cfg(not(unix))]
    Err(SessionError::OrmConnection(
        "database path is not UTF-8".into(),
    ))
}

fn all_image_paths_in_db(db: &mut SqliteConnection) -> Result<Vec<String>, SessionError> {
    // A row that cannot be read is not "no path": skipping it would make
    // the orphan sweep delete that file, so one bad row fails the read.
    Ok(image::table
        .select(image::file_path)
        .load::<Checked<String>>(db)?
        .into_iter()
        .map(String::from)
        .collect())
}

fn known_session_scopes_in_db(
    db: &mut SqliteConnection,
) -> Result<HashSet<(String, String)>, SessionError> {
    Ok(session::table
        .select((session::project_id, session::id))
        .load::<(Checked<String>, Checked<String>)>(db)?
        .into_iter()
        .map(|(project, id)| (project.into(), id.into()))
        .collect())
}

fn get_project(db: &mut SqliteConnection, id: Uuid) -> Result<Project, SessionError> {
    project::table
        .find(id.to_string())
        .select(StoredProject::as_select())
        .first(db)
        .optional()?
        .ok_or(SessionError::ProjectNotFound { project_id: id })?
        .into_model()
}

fn get_session(db: &mut SqliteConnection, id: Uuid) -> Result<Session, SessionError> {
    session::table
        .find(id.to_string())
        .select(StoredSession::as_select())
        .first(db)
        .optional()?
        .ok_or(SessionError::NotFound { session_id: id })?
        .into_model()
}

#[cfg(test)]
mod tests;
