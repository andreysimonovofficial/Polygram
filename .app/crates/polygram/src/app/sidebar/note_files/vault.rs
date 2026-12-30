//! Прежние версии и удалённые заметки.

use super::*;

pub(super) const VERSIONS: &str = "Версии заметок";

pub(super) const CURRENT: &str = "нынешняя.md";

pub(super) const DELETED: &str = "удалена.json";

pub(super) const STAMP: &str = "%Y-%m-%d_%H-%M-%S_%3f";

/// Чаще этого версии при наборе не появляются.
pub(super) const VERSION_EVERY: chrono::Duration = chrono::Duration::minutes(10);

/// Из версий старше этого срока остаётся одна за день, и она хранится всегда.
pub(super) const ALL_VERSIONS_DAYS: i64 = 30;

pub(super) fn stamp(path: &Path) -> Option<Stamp> {
    let data = std::fs::metadata(path).ok()?;
    Some((data.modified().ok()?, data.len()))
}

/// Прежние версии заметок и удалённые заметки.
#[derive(Clone, Debug, Default)]
pub struct Vault(pub(super) PathBuf);

#[derive(Clone, Debug)]
pub struct Version {
    pub time: NaiveDateTime,
    pub(super) path: PathBuf,
}

impl Version {
    pub fn text(&self) -> String {
        read_text(&self.path).unwrap_or_default()
    }
}

impl Vault {
    /// `backups` — папка резервных копий этой карты.
    pub fn new(backups: &Path) -> Self {
        Self(backups.join(VERSIONS))
    }

    pub(super) fn folder(&self, id: &str) -> PathBuf {
        // Номер заметки приходит и с другого компьютера: путём он быть не может.
        let plain = !id.is_empty()
            && id.len() <= 100
            && id
                .bytes()
                .all(|sign| sign.is_ascii_alphanumeric() || b"_-".contains(&sign));
        if plain {
            self.0.join(id)
        } else {
            self.0
                .join(crate::app::shared_map::hash(&serde_json::json!(id)))
        }
    }

    pub fn versions(&self, id: &str) -> Vec<Version> {
        let files = std::fs::read_dir(self.folder(id))
            .into_iter()
            .flatten()
            .filter_map(Result::ok);
        let mut versions: Vec<Version> = files
            .filter_map(|file| {
                let path = file.path();
                let time =
                    NaiveDateTime::parse_from_str(path.file_stem()?.to_str()?, STAMP).ok()?;
                Some(Version { time, path })
            })
            .collect();
        versions.sort_by(|one, other| other.time.cmp(&one.time));
        versions
    }

    pub(super) fn current(&self, id: &str) -> Option<String> {
        read_text(&self.folder(id).join(CURRENT))
    }

    /// Запоминает новый текст. Прежний становится версией: при `whole` сразу, при наборе не чаще раза в десять минут.
    pub(super) fn keep(&self, id: &str, text: &str, whole: bool) -> std::io::Result<()> {
        let (folder, now) = (self.folder(id), Local::now().naive_local());
        let current = folder.join(CURRENT);
        if let Some(before) = self.current(id) {
            if before == text {
                return Ok(());
            }
            let lost = before.chars().count().saturating_sub(text.chars().count()) >= LOST;
            let versions = self.versions(id);
            let due = versions
                .first()
                .is_none_or(|last| now - last.time >= VERSION_EVERY);
            if !before.trim().is_empty() && (whole || lost || due) {
                let saved = stamp(&current)
                    .map_or(now, |(time, _)| DateTime::<Local>::from(time).naive_local());
                let mut time = saved;
                while folder.join(format!("{}.md", time.format(STAMP))).exists() {
                    time += chrono::Duration::milliseconds(1);
                }
                write_whole(&folder.join(format!("{}.md", time.format(STAMP))), &before)?;
                prune(versions, now);
            }
        }
        write_whole(&current, text)
    }

    /// Текст, который иначе потерялся бы: например, его меняли в Блокноте одновременно с Polygram.
    pub(super) fn rescue(&self, id: &str, text: &str) -> std::io::Result<()> {
        if text.trim().is_empty()
            || self
                .versions(id)
                .first()
                .is_some_and(|last| last.text() == text)
        {
            return Ok(());
        }
        let mut time = Local::now().naive_local();
        while self
            .folder(id)
            .join(format!("{}.md", time.format(STAMP)))
            .exists()
        {
            time += chrono::Duration::milliseconds(1);
        }
        write_whole(
            &self.folder(id).join(format!("{}.md", time.format(STAMP))),
            text,
        )
    }

    pub(super) fn bury(&self, id: &str, note: &Note) -> std::io::Result<()> {
        let record =
            serde_json::json!({ "id": id, "deleted": Local::now().naive_local(), "note": note });
        write_whole(&self.folder(id).join(DELETED), &record.to_string())
    }

    /// Удалённые заметки, последние сначала.
    pub fn deleted(&self) -> Vec<Deleted> {
        let folders = std::fs::read_dir(&self.0)
            .into_iter()
            .flatten()
            .filter_map(Result::ok);
        let mut deleted: Vec<Deleted> = folders
            .filter_map(|folder| {
                serde_json::from_slice(&std::fs::read(folder.path().join(DELETED)).ok()?).ok()
            })
            .collect();
        deleted.sort_by(|one, other| other.deleted.cmp(&one.deleted));
        deleted
    }

    pub(super) fn unbury(&self, id: &str) {
        let _ = std::fs::remove_file(self.folder(id).join(DELETED));
    }
}

/// Удалённая заметка целиком.
#[derive(Clone, Debug, serde::Deserialize)]
pub struct Deleted {
    pub id: String,
    pub deleted: NaiveDateTime,
    pub note: Note,
}

pub(super) fn prune(versions: Vec<Version>, now: NaiveDateTime) {
    let mut days = HashSet::new();
    for version in versions {
        let first_of_day = days.insert(version.time.date());
        if !first_of_day && now - version.time > chrono::Duration::days(ALL_VERSIONS_DAYS) {
            let _ = std::fs::remove_file(version.path);
        }
    }
}
