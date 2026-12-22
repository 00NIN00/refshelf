use crate::{Error, ErrorCode, Library};
use rusqlite::params;
use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct Notification {
    pub id: String,
    pub card_id: Option<String>,
    pub source_id: Option<String>,
    pub kind: String,
    pub path: String,
    pub unread: bool,
    pub created_at: String,
}

impl Library {
    pub fn notifications(&self) -> Result<Vec<Notification>, Error> {
        self.catalog_read(|tx| Ok(tx.prepare("SELECT id,card_id,source_id,kind,path,unread,created_at FROM notifications ORDER BY created_at,id")?
            .query_map([], |r| Ok(Notification { id:r.get(0)?, card_id:r.get(1)?, source_id:r.get(2)?, kind:r.get(3)?, path:r.get(4)?, unread:r.get(5)?, created_at:r.get(6)? }))?
            .collect::<Result<Vec<_>,_>>()?))
    }
    /// Mark only the unread IDs captured by the caller when they confirmed.
    pub fn mark_notifications_read(&self, ids: &[String]) -> Result<usize, Error> {
        if ids.is_empty() {
            return Ok(0);
        }
        if ids
            .iter()
            .any(|id| id.is_empty() || id.len() > 128 || id.contains('\0'))
        {
            return Err(Error::new(
                ErrorCode::InvalidAssignment,
                "Invalid notification ID",
            ));
        }
        let ids = serde_json::to_string(ids)
            .map_err(|error| Error::new(ErrorCode::InvalidAssignment, error.to_string()))?;
        self.catalog_write(|tx| Ok(tx.execute(
            "UPDATE notifications SET unread=0 WHERE unread=1 AND id IN (SELECT value FROM json_each(?1))",
            [&ids],
        )?))
    }

    pub fn mark_notification_read(&self, id: &str) -> Result<(), Error> {
        self.catalog_write(|tx| {
            let exists: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM notifications WHERE id=?1)",
                [id],
                |r| r.get(0),
            )?;
            if !exists {
                return Err(Error::new(
                    ErrorCode::InvalidAssignment,
                    "Unknown notification",
                ));
            }
            tx.execute(
                "UPDATE notifications SET unread=0 WHERE id=?1 AND unread=1",
                params![id],
            )?;
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::Connection;
    #[test]
    fn unread_status_survives_reopen_and_mark_read_is_idempotent() {
        let area = tempfile::tempdir().unwrap();
        let library = Library::init(area.path()).unwrap();
        let db = Connection::open(area.path().join("catalog.sqlite")).unwrap();
        db.execute(
            "INSERT INTO notifications(id,kind,path) VALUES('n1','rediscovered','fixture.gif')",
            [],
        )
        .unwrap();
        drop(db);
        assert!(
            Library::open_read_only(area.path())
                .unwrap()
                .notifications()
                .unwrap()[0]
                .unread
        );
        library.mark_notification_read("n1").unwrap();
        let revision = library.info().unwrap().catalog_revision;
        library.mark_notification_read("n1").unwrap();
        assert_eq!(library.info().unwrap().catalog_revision, revision);
        assert!(
            !Library::open_read_only(area.path())
                .unwrap()
                .notifications()
                .unwrap()[0]
                .unread
        );
        assert_eq!(
            library
                .mark_notification_read("missing")
                .unwrap_err()
                .code(),
            ErrorCode::InvalidAssignment
        );
    }
}
