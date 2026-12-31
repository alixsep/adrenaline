use std::collections::HashMap;
use std::path::{Path, PathBuf};

use rusqlite::{Row, params};

use super::{FileStamp, Result, Store};
use crate::checkup::approvals::{Approval, ApprovalKind};
use crate::checkup::covers::{Cover, Look, Picture};
use crate::library::names::Names;
use crate::library::tags::{CoverEdit, TagEdit};

pub type InboxEdits = HashMap<PathBuf, (FileStamp, TagEdit)>;

impl Store {
    pub fn approvals(&self) -> Result<Vec<Approval>> {
        let names = self.names()?;
        let stored: Vec<(String, String)> = self
            .connection
            .prepare_cached("SELECT kind, value FROM approvals")?
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<Result<_>>()?;
        Ok(stored
            .into_iter()
            .filter_map(|(kind, value)| {
                let kind = ApprovalKind::from_name(&kind)?;
                Some(match kind.is_of_file() {
                    true => Approval::of_file(kind, &names.path(value.into_bytes())),
                    false => Approval { kind, value },
                })
            })
            .collect())
    }

    pub fn approve(&self, approvals: &[Approval]) -> Result<()> {
        let names = self.names()?;
        let transaction = self.connection.unchecked_transaction()?;
        for approval in approvals {
            transaction
                .prepare_cached("INSERT OR IGNORE INTO approvals (kind, value) VALUES (?1, ?2)")?
                .execute([approval.kind.name(), &stored_value(&names, approval)])?;
        }
        transaction.commit()
    }

    pub fn withdraw(&self, approvals: &[Approval]) -> Result<()> {
        let names = self.names()?;
        let transaction = self.connection.unchecked_transaction()?;
        for approval in approvals {
            transaction
                .prepare_cached("DELETE FROM approvals WHERE kind = ?1 AND value = ?2")?
                .execute([approval.kind.name(), &stored_value(&names, approval)])?;
        }
        transaction.commit()
    }

    pub fn covers(&self) -> Result<HashMap<PathBuf, (FileStamp, Cover)>> {
        let names = self.names()?;
        self.connection
            .prepare("SELECT path, size, modified, look, width, height FROM covers")?
            .query_map([], |row| {
                let cover = match row.get::<_, Option<Vec<u8>>>("look")? {
                    None => Cover::Missing,
                    Some(look) if look.is_empty() => Cover::Malformed,
                    Some(look) => Cover::Picture(Picture {
                        look: Look(look),
                        width: row.get("width")?,
                        height: row.get("height")?,
                    }),
                };
                Ok((names.path(row.get("path")?), (read_stamp(row)?, cover)))
            })?
            .collect()
    }

    pub fn save_covers(&self, covers: &[(PathBuf, FileStamp, Cover)]) -> Result<()> {
        let names = self.names()?;
        let transaction = self.connection.unchecked_transaction()?;
        for (path, stamp, cover) in covers {
            let (look, width, height) = match cover {
                Cover::Missing => (None, 0, 0),
                Cover::Malformed => (Some([].as_slice()), 0, 0),
                Cover::Picture(picture) => {
                    let look = picture.look.0.as_slice();
                    (Some(look), picture.width, picture.height)
                }
            };
            transaction
                .prepare_cached("INSERT OR REPLACE INTO covers VALUES (?1, ?2, ?3, ?4, ?5, ?6)")?
                .execute(params![
                    names.stored(path),
                    stamp.size,
                    stamp.modified,
                    look,
                    width,
                    height
                ])?;
        }
        transaction.commit()
    }

    pub fn inbox_edits(&self) -> Result<InboxEdits> {
        let names = self.names()?;
        self.connection
            .prepare("SELECT path, size, modified, fields, cover FROM inbox_edits")?
            .query_map([], |row| {
                let cover = match row.get::<_, Option<Vec<u8>>>("cover")? {
                    None => None,
                    Some(picture) if picture.is_empty() => Some(CoverEdit::Remove),
                    Some(picture) => Some(CoverEdit::Replace(picture.into())),
                };
                let fields = serde_json::from_str(row.get_ref("fields")?.as_str()?);
                let fields = fields.unwrap_or_default();
                let edit = TagEdit { fields, cover };
                Ok((names.path(row.get("path")?), (read_stamp(row)?, edit)))
            })?
            .collect()
    }

    pub fn save_inbox_edit(&self, path: &Path, stamp: FileStamp, edit: &TagEdit) -> Result<()> {
        let names = self.names()?;
        let fields = serde_json::to_string(&edit.fields)
            .map_err(|error| rusqlite::Error::ToSqlConversionFailure(error.into()))?;
        let cover = edit.cover.as_ref().map(|cover| match cover {
            CoverEdit::Replace(picture) => &**picture,
            CoverEdit::Remove => &[],
        });
        self.connection.execute(
            "INSERT OR REPLACE INTO inbox_edits VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                names.stored(path),
                stamp.size,
                stamp.modified,
                fields,
                cover
            ],
        )?;
        Ok(())
    }

    pub fn forget_inbox_edit(&self, path: &Path) -> Result<()> {
        let names = self.names()?;
        self.connection.execute(
            "DELETE FROM inbox_edits WHERE path = ?1",
            [names.stored(path)],
        )?;
        Ok(())
    }
}

fn stored_value(names: &Names, Approval { kind, value }: &Approval) -> String {
    match kind.is_of_file() {
        true => names.stored_text(Path::new(value)),
        false => value.clone(),
    }
}

fn read_stamp(row: &Row) -> Result<FileStamp> {
    Ok(FileStamp {
        size: row.get("size")?,
        modified: row.get("modified")?,
    })
}
