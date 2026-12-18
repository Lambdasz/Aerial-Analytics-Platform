//! Routine Module 1 operations on the application's existing SQLite database.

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

mod images;
pub(super) mod schema;

use schema::{image, project, session};

/// Module 1's own Diesel connection to the app database, for its queries and
/// writes. The writes that span several rows live in `orm/images.rs`.
///
/// Clones share that one connection, so a background task can own a handle.
#[derive(Clone)]
pub struct SessionStore {
    path: PathBuf,
    connection: Arc<Mutex<Option<SqliteConnection>>>,
}

impl SessionStore {
    /// Creates a store backed by the SQLite file at `path`.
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
        self.with_db(|db| {
            diesel::insert_into(project::table)
                .values((
                    project::id.eq(value.id.to_string()),
                    project::name.eq(&value.name),
                    project::description.eq(&value.description),
                    project::created_at.eq(value.created_at.to_rfc3339()),
                    project::updated_at.eq(value.updated_at.to_rfc3339()),
                ))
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
                .map(|row| row.into_model().map_err(SessionError::from))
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
                let rows = diesel::update(project::table.find(id.to_string()))
                    .set((
                        project::name.eq(name),
                        project::description.eq(description),
                        project::updated_at.eq(Utc::now().to_rfc3339()),
                    ))
                    .execute(db)?;
                if rows == 0 {
                    return Err(SessionError::ProjectNotFound { project_id: id });
                }
                get_project(db, id)
            })
        })
    }

    /// Deletes a project, its sessions, and their images in one transaction.
    /// Children go first because the foreign keys are enforced. A missing
    /// project is [`SessionError::ProjectNotFound`] and changes nothing.
    pub(crate) fn delete_project(&self, id: Uuid) -> Result<(), SessionError> {
        let project_id = id.to_string();
        self.with_db(|db| {
            db.immediate_transaction(|db| {
                let sessions = session::table
                    .filter(session::project_id.eq(&project_id))
                    .select(session::id);
                diesel::delete(image::table.filter(image::session_id.eq_any(sessions)))
                    .execute(db)?;
                diesel::delete(session::table.filter(session::project_id.eq(&project_id)))
                    .execute(db)?;
                if diesel::delete(project::table.find(&project_id)).execute(db)? == 0 {
                    return Err(SessionError::ProjectNotFound { project_id: id });
                }
                Ok(())
            })
        })
    }

    pub(crate) fn create_session(
        &self,
        project_id: Uuid,
        name: Option<String>,
    ) -> Result<Session, SessionError> {
        let value = new_session(project_id, name);
        self.with_db(|db| {
            db.immediate_transaction(|db| {
                get_project(db, project_id)?;
                diesel::insert_into(session::table)
                    .values((
                        session::id.eq(value.id.to_string()),
                        session::project_id.eq(project_id.to_string()),
                        session::name.eq(&value.name),
                        session::date_start.eq(None::<&str>),
                        session::date_end.eq(None::<&str>),
                        session::status.eq(value.status.as_str()),
                        session::created_at.eq(value.created_at.to_rfc3339()),
                        session::updated_at.eq(value.updated_at.to_rfc3339()),
                    ))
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
                .map(|row| row.into_model().map_err(SessionError::from))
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
                diesel::update(session::table.find(id.to_string()))
                    .set((
                        session::name.eq(name),
                        session::updated_at.eq(Utc::now().to_rfc3339()),
                    ))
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
                diesel::update(session::table.find(id.to_string()))
                    .set((
                        session::status.eq(status.as_str()),
                        session::updated_at.eq(Utc::now().to_rfc3339()),
                    ))
                    .execute(db)?;
                get_session(db, id)
            })
        })
    }

    /// Deletes a session and its image rows in one transaction. Images go
    /// first: `image.session_id` is an enforced foreign key. A missing session
    /// is [`SessionError::NotFound`] and the rollback undoes the image delete.
    ///
    /// Copied files stay on disk; the caller confirms with the user first and
    /// removes them afterwards.
    pub(crate) fn delete_session(&self, id: Uuid) -> Result<(), SessionError> {
        let session_id = id.to_string();
        self.with_db(|db| {
            db.immediate_transaction(|db| {
                diesel::delete(image::table.filter(image::session_id.eq(&session_id)))
                    .execute(db)?;
                if diesel::delete(session::table.find(&session_id)).execute(db)? == 0 {
                    return Err(SessionError::NotFound { session_id: id });
                }
                Ok(())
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
                .map(|row| row.into_model().map_err(SessionError::from))
                .collect()
        })
    }

    /// `(id, file_path)` of images with no GSD estimate yet.
    pub(crate) fn pending_gsd_rows(&self) -> Result<Vec<(String, String)>, SessionError> {
        self.with_db(|db| {
            Ok(image::table
                .filter(image::gsd_source.is_null())
                .select((image::id, image::file_path))
                .load::<(String, String)>(db)?)
        })
    }

    /// Writes one row's GSD estimate, only while it is still pending.
    pub(crate) fn apply_gsd_update(
        &self,
        image_id: &str,
        update: &super::gsd_backfill::GsdUpdate,
    ) -> Result<(), SessionError> {
        self.with_db(|db| {
            diesel::update(
                image::table
                    .filter(image::id.eq(image_id))
                    .filter(image::gsd_source.is_null()),
            )
            .set((
                image::focal_length_mm.eq(update.focal_length_mm),
                image::focal_length_35mm.eq(update.focal_length_35mm.map(i64::from)),
                image::relative_altitude_m.eq(update.relative_altitude_m),
                image::gsd_m.eq(update.gsd_m),
                image::gsd_source.eq(update.gsd_source),
            ))
            .execute(db)?;
            Ok(())
        })
    }

    // Offered to other modules before any of them calls it; drop the `allow`
    // with the first caller.
    #[allow(dead_code)]
    pub(crate) fn get_image(&self, id: Uuid) -> Result<Image, SessionError> {
        self.with_db(|db| find_image(db, id))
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
                .map(|row| row.into_model().map_err(SessionError::from))
                .transpose()
        })
    }

    /// Every stored copy path. A file under the library root that is not in
    /// this list has no row pointing at it.
    pub(crate) fn all_image_paths(&self) -> Result<Vec<String>, SessionError> {
        self.with_db(|db| {
            // A row that cannot be read is not "no path": skipping it would make
            // the orphan sweep delete that file, so one bad row fails the read.
            Ok(image::table
                .select(image::file_path)
                .load::<Checked<String>>(db)?
                .into_iter()
                .map(String::from)
                .collect())
        })
    }

    /// `(project_id, session_id)` of every session. The orphan sweep only
    /// touches sessions this database knows about.
    pub(crate) fn known_session_scopes(&self) -> Result<HashSet<(String, String)>, SessionError> {
        self.with_db(|db| {
            Ok(session::table
                .select((session::project_id, session::id))
                .load::<(Checked<String>, Checked<String>)>(db)?
                .into_iter()
                .map(|(project, id)| (project.into(), id.into()))
                .collect())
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
                let rows_per_chunk = image_ids
                    .chunks(900)
                    .map(|chunk| {
                        image::table
                            .inner_join(session::table)
                            .filter(session::project_id.eq(&project_id))
                            .filter(image::id.eq_any(chunk))
                            .select((image::id, image::file_path, session::id, session::name))
                            .load::<(String, String, String, String)>(db)
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                Ok(rows_per_chunk
                    .into_iter()
                    .flatten()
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
                    )
                    .collect())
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
        // SQLite URI filenames and `mode=rw`: https://www.sqlite.org/uri.html
        const HEX: &[u8; 16] = b"0123456789ABCDEF";
        let absolute = std::path::absolute(path)
            .map_err(|error| SessionError::OrmConnection(error.to_string()))?;
        let mut uri = String::from("file:");
        for &byte in absolute.as_os_str().as_bytes() {
            if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
                uri.push(char::from(byte));
            } else {
                uri.push('%');
                uri.push(char::from(HEX[usize::from(byte >> 4)]));
                uri.push(char::from(HEX[usize::from(byte & 0x0f)]));
            }
        }
        uri.push_str("?mode=rw");
        Ok(Cow::Owned(uri))
    }

    #[cfg(not(unix))]
    Err(SessionError::OrmConnection(
        "database path is not UTF-8".into(),
    ))
}

fn get_project(db: &mut SqliteConnection, id: Uuid) -> Result<Project, SessionError> {
    project::table
        .find(id.to_string())
        .select(StoredProject::as_select())
        .first(db)
        .optional()?
        .ok_or(SessionError::ProjectNotFound { project_id: id })?
        .into_model()
        .map_err(SessionError::from)
}

fn get_session(db: &mut SqliteConnection, id: Uuid) -> Result<Session, SessionError> {
    session::table
        .find(id.to_string())
        .select(StoredSession::as_select())
        .first(db)
        .optional()?
        .ok_or(SessionError::NotFound { session_id: id })?
        .into_model()
        .map_err(SessionError::from)
}

fn find_image(db: &mut SqliteConnection, id: Uuid) -> Result<Image, SessionError> {
    image::table
        .find(id.to_string())
        .select(StoredImage::as_select())
        .first(db)
        .optional()?
        .ok_or(SessionError::ImageNotFound { image_id: id })?
        .into_model()
        .map_err(SessionError::from)
}

#[cfg(test)]
mod tests;
