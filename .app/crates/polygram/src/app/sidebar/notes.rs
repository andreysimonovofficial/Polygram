//! Заметки узлов: текст со ссылками, как в Obsidian, поиск, вложения и загрузка готовой папки.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    ops::Range,
    path::{Path, PathBuf},
    sync::Arc,
};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use super::{
    markdown::Link,
    model::USER_ROOT_ID,
    note_dates::{self, Dated, Dates, Term},
    note_files::{file_name, Names, NoteFiles, Vault, ATTACHMENTS},
    note_orders,
};
use crate::app::{calendar::Span, id::unique_id};

mod links;
pub(super) use links::*;
mod disk;
mod order;
pub use disk::*;

/// Заметка, которой не дали названия, показывается по первой строке.
pub const UNTITLED: &str = "Без названия";
/// Больше бывают только случайно попавшие в папку данные.
pub(super) const MAX_NOTE: u64 = 2 * 1024 * 1024;
pub const MAX_FILE: u64 = 200 * 1024 * 1024;
const MAX_FILES: usize = 50_000;

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default)]
pub struct Note {
    /// Узел, которому принадлежит заметка.
    pub owner: String,
    pub title: String,
    /// Папка внутри загруженного хранилища Obsidian.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub folder: String,
    pub text: String,
    pub changed: DateTime<Utc>,
    /// Место в списке после перетаскивания; без него заметка стоит по времени создания.
    #[serde(skip_serializing_if = "no_place")]
    pub place: i64,
}

fn no_place(place: &i64) -> bool {
    *place == 0
}

/// Чем больше, тем выше в списке. Время создания записано в номере заметки.
fn height(id: &str, note: &Note) -> i64 {
    let made = || {
        id.split('_')
            .skip(1)
            .filter_map(|part| part.parse::<i64>().ok())
            .sum()
    };
    if note.place == 0 {
        made()
    } else {
        note.place
    }
}

impl Note {
    pub fn untitled(&self) -> bool {
        self.title == UNTITLED
    }

    /// Название для человека.
    pub fn name(&self) -> String {
        self.untitled()
            .then(|| note_orders::first_line(&self.text))
            .flatten()
            .unwrap_or_else(|| self.title.clone())
    }
}

/// Заметки лежат в `Arc`: сохранение и сверка карты не копируют их текст.
pub type NoteMap = BTreeMap<String, Arc<Note>>;

/// О чём экран просит приложение.
pub enum Asked {
    Attach {
        note: String,
    },
    /// Нажатая отметка отдела, процесса или показателя.
    Mark(String),
    /// Версии заметки, а без неё удалённые заметки.
    History {
        note: Option<String>,
    },
    Follow {
        link: Link,
        note: Option<String>,
    },
}

#[derive(Default)]
struct Index {
    revision: Option<u64>,
    titles: HashMap<String, Vec<String>>,
    linked_from: HashMap<String, Vec<String>>,
    /// Заметки, где отмечен этот узел или показатель.
    marked: BTreeMap<String, Vec<String>>,
}

/// Отметки и даты одной заметки. Разбор текста дорог, поэтому при наборе читается только изменившаяся заметка.
struct Marks {
    changed: DateTime<Utc>,
    size: usize,
    marks: Vec<String>,
    dates: Vec<Dated>,
}

/// Вкладка внутри раздела «Заметки» узла.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum NotesSection {
    #[default]
    Own,
    Mentions,
}

#[derive(Default)]
pub struct Notes {
    items: NoteMap,
    revision: u64,
    index: Index,
    marks: HashMap<String, Marks>,
    found: Option<((u64, bool, String, String, Vec<String>, Option<NotesSection>), Vec<String>)>,
    pub(super) open: Option<String>,
    pub(super) query: String,
    /// Активная вкладка внутри заметок узла: свои заметки или упоминания.
    pub section: NotesSection,
    /// Показать только заметки с этой отметкой.
    pub(super) filter: Option<String>,
    /// Список стоит по дням изменения, а не в порядке человека.
    pub by_day: bool,
    /// Список собран по датам из текста.
    pub(super) by_dates: bool,
    pub(super) term: Term,
    /// Свой срок и его открытый календарь.
    pub(super) own_term: Option<Dates>,
    pub(super) picking: Option<Span>,
    /// Поставить курсор в текст открытой заметки.
    pub(super) focus: bool,
    pub(super) title_input: String,
    /// Открытая заметка начинается с заголовка, равного её названию.
    pub(super) title_in_text: bool,
    /// Заметка, которую сейчас набирают; `writing_now` ставит редактор в каждом кадре.
    writing: Option<String>,
    pub(super) writing_now: Option<String>,
    pub(super) confirm_delete: bool,
    /// Итог загрузки или ошибка вложения.
    pub notice: String,
    /// Папка вложений; `more_files` — прежняя папка рядом с картой и копия.
    pub files: PathBuf,
    more_files: Vec<PathBuf>,
    pub disk: NoteFiles,
    /// Вложения, которых на этом компьютере ещё нет: их привезёт `claude/link/note_images.rs`.
    wanted: BTreeSet<String>,
    /// Заметки общие с другими компьютерами: названия вложений не должны совпасть.
    pub shared: bool,
    pub asked: Option<Asked>,
}

impl Notes {
    pub fn items(&self) -> &NoteMap {
        &self.items
    }

    pub fn get(&self, id: &str) -> Option<&Note> {
        self.items.get(id).map(Arc::as_ref)
    }

    pub fn replace(&mut self, items: NoteMap) {
        *self = Self {
            items,
            revision: self.revision + 1,
            ..Self::default()
        };
    }

    /// Дочитывает тексты из файлов после загрузки карты.
    pub fn load(&mut self, root: &str, paths: BTreeMap<String, String>, map: &Path, vault: Vault) {
        self.disk
            .load(&mut self.items, Path::new(root), paths, map, vault);
        self.files = self.disk.root().join(ATTACHMENTS);
        self.revision += 1;
    }

    pub fn store(&mut self, names: &Names, map: &Path, vault: Vault) {
        self.disk
            .store(&self.items, self.writing.as_deref(), names, map, vault);
        self.files = self.disk.root().join(ATTACHMENTS);
        if !self.disk.error.is_empty() {
            self.notice.clone_from(&self.disk.error);
        }
    }

    /// Заметки для файла карты: без текстов, которые уже лежат в своих файлах.
    pub fn in_map(&self) -> NoteMap {
        let apart =
            |id: &String| self.disk.paths().contains_key(id) && !self.disk.changed.contains_key(id);
        self.items
            .iter()
            .map(|(id, note)| {
                (
                    id.clone(),
                    if apart(id) {
                        Arc::new(Note {
                            text: String::new(),
                            ..note.as_ref().clone()
                        })
                    } else {
                        note.clone()
                    },
                )
            })
            .collect()
    }

    pub fn tick(&mut self, ctx: &egui::Context, names: &Names, beside_map: &Path) {
        // Файл заметки без названия называется по первой строке, но только когда её дописали.
        let now = self.writing_now.take();
        if self.writing != now {
            let before = std::mem::replace(&mut self.writing, now);
            if let Some(id) = before.filter(|id| self.get(id).is_some_and(Note::untitled)) {
                self.disk.changed.entry(id).or_insert(false);
            }
        }
        for (id, note) in self.disk.outside(ctx, &self.items, names) {
            if self.open.as_ref() == Some(&id) {
                self.title_input = if note.untitled() {
                    String::new()
                } else {
                    note.title.clone()
                };
            }
            self.set(id, Some(Arc::new(note)));
        }
        if !self.disk.root().as_os_str().is_empty() {
            self.more_files = self.disk.attachment_folders(beside_map)[1..].to_vec();
            self.disk.copy_attachments(beside_map);
        }
    }

    /// Заметка с другого компьютера; `None` — её удалили.
    pub fn set(&mut self, id: String, note: Option<Arc<Note>>) {
        if let Some(note) = note {
            self.disk.changed.insert(id.clone(), true);
            self.items.insert(id, note);
        } else if let Some(note) = self.items.remove(&id) {
            self.disk.gone.push((id, note));
        }
        self.revision += 1;
    }

    pub fn add(&mut self, owner: &str, title: &str, text: &str) -> String {
        let id = unique_id("note");
        let note = Note {
            owner: owner.to_owned(),
            title: clean_title(title),
            text: text.to_owned(),
            changed: Utc::now(),
            ..Note::default()
        };
        // Часы второго компьютера могут спешить: новая заметка всё равно встаёт первой.
        let top = self
            .items
            .iter()
            .map(|(id, note)| height(id, note))
            .max()
            .unwrap_or_default();
        let place = if top >= height(&id, &note) {
            top + 1_000_000
        } else {
            0
        };
        self.set(id.clone(), Some(Arc::new(Note { place, ..note })));
        id
    }

    pub fn put_in_folder(&mut self, id: &str, folder: &str) {
        if let Some(note) = self.items.get_mut(id) {
            Arc::make_mut(note).folder = folder.to_owned();
            self.disk.changed.insert(id.to_owned(), true);
            self.revision += 1;
        }
    }

    pub fn set_owner(&mut self, id: &str, owner: &str) {
        if let Some(note) = self.items.get_mut(id) {
            if note.owner == owner {
                return;
            }
            Arc::make_mut(note).owner = owner.to_owned();
            self.disk.changed.insert(id.to_owned(), true);
            self.revision += 1;
        }
    }

    pub fn write(&mut self, id: &str, text: String) {
        if let Some(note) = self.items.get_mut(id) {
            let note = Arc::make_mut(note);
            note.text = text;
            note.changed = Utc::now();
            self.disk.changed.entry(id.to_owned()).or_insert(false);
            self.revision += 1;
        }
    }

    /// Текст меняет не набор человека, а агент или возврат версии: прежний сразу сохраняется.
    pub fn rewrite(&mut self, id: &str, text: String) {
        self.write(id, text);
        self.disk.changed.insert(id.to_owned(), true);
    }

    /// Возвращает удалённую заметку. Вернувшаяся с другого компьютера не заменяется.
    pub fn undelete(&mut self, id: &str, note: Note) {
        if !self.items.contains_key(id) {
            self.set(id.to_owned(), Some(Arc::new(note)));
        }
        self.show(id);
    }

    pub fn show(&mut self, id: &str) {
        self.title_input = self
            .get(id)
            .filter(|note| !note.untitled())
            .map(|note| note.title.clone())
            .unwrap_or_default();
        self.title_in_text = self.get(id).is_some_and(|note| {
            note.text
                .trim_start()
                .lines()
                .next()
                .and_then(|line| line.strip_prefix("# "))
                .is_some_and(|line| line.trim() == note.title.trim())
        });
        self.open = Some(id.to_owned());
        self.focus = false;
        self.confirm_delete = false;
    }

    pub fn new_note(&mut self, owner: &str, title: &str) {
        let id = self.add(owner, title, "");
        self.show(&id);
        self.focus = true;
        self.query.clear();
    }

    /// Удаляет агент: открытую человеком другую заметку это не закрывает.
    pub fn remove(&mut self, id: &str) {
        if self.open.as_deref() == Some(id) {
            self.delete(id);
        } else {
            self.set(id.to_owned(), None);
        }
    }

    pub(super) fn delete(&mut self, id: &str) {
        self.set(id.to_owned(), None);
        self.open = None;
        self.confirm_delete = false;
    }

    /// Отметки, которые есть в заметках, и сами заметки.
    pub fn marked(&mut self) -> &BTreeMap<String, Vec<String>> {
        self.refresh();
        &self.index.marked
    }

    /// Строки с датами и заметки, где они стоят.
    pub(super) fn dated(&mut self) -> impl Iterator<Item = (&Dated, &str)> {
        self.refresh();
        self.marks
            .iter()
            .flat_map(|(id, marks)| marks.dates.iter().map(move |dated| (dated, id.as_str())))
    }

    /// Полный путь вложения: по названию рядом с картой или как записан в тексте.
    pub fn file(&self, name: &str) -> Option<PathBuf> {
        let name = name.split('|').next().unwrap_or_default().trim();
        let name = name.replace('\\', "/");
        let name = Path::new(&name).file_name()?;
        [&self.files]
            .into_iter()
            .chain(&self.more_files)
            .map(|folder| folder.join(name))
            .find(|path| path.is_file())
    }

    /// Вложение понадобилось на экране, а файла здесь нет.
    pub fn want(&mut self, name: &str) {
        let name = name
            .split('|')
            .next()
            .unwrap_or_default()
            .trim()
            .replace('\\', "/");
        if let Some(name) = Path::new(&name)
            .file_name()
            .and_then(|name| name.to_str())
            .filter(|_| self.shared)
        {
            self.wanted.insert(name.to_owned());
        }
    }

    pub fn take_wanted(&mut self) -> BTreeSet<String> {
        std::mem::take(&mut self.wanted)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_find_the_nearest_note_and_survive_renaming() {
        let mut notes = Notes::default();
        let plan = notes.add(
            "a",
            "План",
            "Подробности: [[Сценарий]], [[Папка/Сценарий.md#Начало|начало]].",
        );
        let near = notes.add("a", "Сценарий", "");
        let far = notes.add("b", "сценарий", "");
        Arc::make_mut(notes.items.get_mut(&far).unwrap()).folder = "Архив/Папка".to_owned();
        notes.revision += 1;
        assert_eq!(notes.find("Сценарий", Some(&plan)), Some(near.clone()));
        assert_eq!(
            notes.find("Папка/Сценарий.md", Some(&plan)),
            Some(far.clone())
        );
        assert_eq!(notes.find("Нет такой", None), None);
        assert_eq!(notes.linked_from(&near), [plan.clone()]);

        notes.rename(&near, "Сценарий эфира");
        assert_eq!(
            notes.get(&plan).unwrap().text,
            "Подробности: [[Сценарий эфира]], [[Папка/Сценарий.md#Начало|начало]]."
        );
        assert_eq!(notes.linked_from(&near), [plan.clone()]);
        notes.rename(&far, "Черновик");
        assert!(notes
            .get(&plan)
            .unwrap()
            .text
            .ends_with("[[Папка/Черновик.md#Начало|начало]]."));
    }

    #[test]
    fn search_prefers_titles_and_keeps_to_the_node() {
        let mut notes = Notes::default();
        notes.add("a", "Цены", "Лес");
        notes.add("a", "Склад", "Старые ЦЕНЫ");
        notes.add("b", "Цены соседа", "");
        notes.query = "цены".to_owned();
        let titles = |notes: &mut Notes, owner: &str| -> Vec<String> {
            let ids = notes.list(owner, &[]).to_vec();
            ids.iter()
                .map(|id| notes.get(id).unwrap().title.clone())
                .collect()
        };
        assert_eq!(titles(&mut notes, "a"), ["Цены", "Склад"]);
        assert_eq!(titles(&mut notes, USER_ROOT_ID).len(), 3);
    }

    #[test]
    fn a_dragged_note_keeps_its_place() {
        let mut notes = Notes::default();
        let [c, b, a] = ["В", "Б", "А"].map(|title| notes.add("a", title, ""));
        let order = |notes: &mut Notes| -> String {
            let ids = notes.list("a", &[]).to_vec();
            ids.iter()
                .map(|id| notes.get(id).unwrap().title.clone())
                .collect()
        };
        assert_eq!(order(&mut notes), "АБВ", "новая стоит сверху");
        notes.write(&c, "Правка".to_owned());
        assert_eq!(order(&mut notes), "АБВ", "правка порядок не меняет");
        let mut drag = |id: &str, at: usize| {
            let ids = notes.list("a", &[]).to_vec();
            notes.put(id, &ids, at);
            order(&mut notes)
        };
        assert_eq!(drag(&c, 0), "ВАБ");
        assert_eq!(drag(&c, 3), "АБВ");
        assert_eq!(drag(&a, 0), "АБВ");
        assert_eq!(drag(&a, 1), "АБВ");
        // Место между соседями кончается, а порядок остаётся верным.
        for _ in 0..100 {
            assert_eq!(drag(&c, 1), "АВБ");
            assert_eq!(drag(&b, 1), "АБВ");
        }
        let saved: Note =
            serde_json::from_value(serde_json::to_value(notes.get(&b).unwrap()).unwrap()).unwrap();
        assert!(saved.place != 0 && &saved == notes.get(&b).unwrap());
        notes.add("a", "Новая", "");
        assert!(order(&mut notes).starts_with("Новая"));
        notes.by_day = true;
        assert!(!notes.movable());
    }

    #[test]
    fn folder_is_loaded_once_with_used_attachments() {
        let root = std::env::temp_dir().join(unique_id("polygram_vault"));
        let (vault, files) = (root.join("vault"), root.join("files"));
        std::fs::create_dir_all(vault.join("Эфир")).unwrap();
        std::fs::create_dir_all(vault.join(".obsidian")).unwrap();
        std::fs::write(
            vault.join("Эфир/План.md"),
            "\u{feff}Смотри [[Итог]]\r\n![[схема.png]] ![](img/%D1%84.png)",
        )
        .unwrap();
        std::fs::write(vault.join("Итог.md"), "Готово").unwrap();
        std::fs::write(vault.join(".obsidian/app.md"), "служебное").unwrap();
        for name in ["схема.png", "ф.png", "лишнее.png"] {
            std::fs::write(vault.join(name), "x").unwrap();
        }
        let mut notes = Notes {
            files: files.clone(),
            ..Notes::default()
        };
        notes.adopt("a", read_folder(&vault, &files).unwrap());
        assert_eq!(notes.notice, "Загружено заметок: 2, вложений: 2.");
        let plan = notes.find("Эфир/План", None).unwrap();
        assert_eq!(
            notes.get(&plan).unwrap().text,
            "Смотри [[Итог]]\n![[схема.png]] ![](img/%D1%84.png)"
        );
        assert!(notes.file("схема.png|300").is_some() && notes.file("лишнее.png").is_none());

        notes.write(&plan, "Моя правка".to_owned());
        notes.adopt("a", read_folder(&vault, &files).unwrap());
        assert_eq!(notes.items().len(), 2);
        assert_eq!(notes.get(&plan).unwrap().text, "Моя правка");

        notes.attach(&plan, &vault.join("схема.png")).unwrap();
        assert_eq!(
            notes.get(&plan).unwrap().text,
            "Моя правка\n\n![[схема 2.png]]\n"
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn sections_separate_own_notes_and_mentions() {
        let mut notes = Notes::default();
        let mine = notes.add(USER_ROOT_ID, "Моё", "Упомянул [@Маркетинг](polygram:370)");
        let poly_note = notes.add(
            super::super::model::AGENT_ROOT_ID,
            "Заметка Поли",
            "Для [@Я](polygram:user-me)",
        );
        let dept_note = notes.add("370", "План отдела", "Спросить [@Поли](polygram:agent-poly)");

        assert_eq!(
            notes.list_section(USER_ROOT_ID, &[USER_ROOT_ID.to_owned()], NotesSection::Own),
            [mine.clone()]
        );
        assert_eq!(
            notes.list_section(
                USER_ROOT_ID,
                &[USER_ROOT_ID.to_owned()],
                NotesSection::Mentions
            ),
            [poly_note.clone()]
        );
        assert_eq!(
            notes.list_section(
                super::super::model::AGENT_ROOT_ID,
                &[super::super::model::AGENT_ROOT_ID.to_owned()],
                NotesSection::Own
            ),
            [poly_note]
        );
        assert_eq!(
            notes.list_section(
                super::super::model::AGENT_ROOT_ID,
                &[super::super::model::AGENT_ROOT_ID.to_owned()],
                NotesSection::Mentions
            ),
            [dept_note.clone()]
        );
        assert_eq!(
            notes.list_section("370", &["370".to_owned()], NotesSection::Own),
            [dept_note]
        );
        assert_eq!(
            notes.list_section("370", &["370".to_owned()], NotesSection::Mentions),
            [mine]
        );
    }
}
