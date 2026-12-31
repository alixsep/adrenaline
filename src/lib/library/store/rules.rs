use rusqlite::{OptionalExtension, params};
use serde::Serialize;
use serde::de::DeserializeOwned;

use super::{Result, Store};
use crate::checkup::checks::Standards;
use crate::domain::words::{Role, Words};

const STANDARDS: &str = "standards";
const WORDS: &str = "words";

impl Store {
    pub fn standards(&self) -> Result<Option<Standards>> {
        self.rule(STANDARDS)
    }

    pub fn save_standards(&self, standards: &Standards) -> Result<()> {
        self.save_rule(STANDARDS, standards)
    }

    pub fn words(&self) -> Result<Words> {
        Ok(self.rule(WORDS)?.unwrap_or_default())
    }

    /// Tells whether every song has to be read again, because adverts are looked for while reading.
    pub fn save_words(&self, words: &Words) -> Result<bool> {
        let known = self.words()?;
        let is_changed = |role| known.in_use(role) != words.in_use(role);
        let finds_other_adverts = is_changed(Role::Advert) || is_changed(Role::Source);
        self.save_rule(WORDS, words)?;
        if finds_other_adverts {
            self.connection
                .execute("UPDATE tracks SET modified = 0", [])?;
        }
        Ok(finds_other_adverts)
    }

    fn rule<T: DeserializeOwned>(&self, name: &str) -> Result<Option<T>> {
        let stored: Option<String> = self
            .connection
            .prepare_cached("SELECT value FROM rules WHERE name = ?1")?
            .query_row([name], |row| row.get(0))
            .optional()?;
        Ok(stored.and_then(|value| serde_json::from_str(&value).ok()))
    }

    fn save_rule(&self, name: &str, rule: &impl Serialize) -> Result<()> {
        let value = serde_json::to_string(rule)
            .map_err(|error| rusqlite::Error::ToSqlConversionFailure(error.into()))?;
        self.connection
            .prepare_cached("INSERT OR REPLACE INTO rules (name, value) VALUES (?1, ?2)")?
            .execute(params![name, value])?;
        Ok(())
    }
}
