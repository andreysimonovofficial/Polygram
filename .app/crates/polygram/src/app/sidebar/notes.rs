//! Заметки узлов: текст со ссылками, как в Obsidian, поиск, вложения и загрузка готовой папки.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    ops::Range,
    path::{Path, PathBuf},
    sync::Arc,
};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use super::{markdown::Link, model::USER_ROOT_ID, note_dates::{self, Dated, Dates, Term}, note_files::{file_name, Names, NoteFiles, Vault, ATTACHMENTS}, note_orders};
use crate::app::{calendar::Span, id::unique_id};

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
    let made = || id.split('_').skip(1).filter_map(|part| part.parse::<i64>().ok()).sum();
    if note.place == 0 { made() } else { note.place }
}

impl Note {
    pub fn untitled(&self) -> bool {
        self.title == UNTITLED
    }

    /// Название для человека.
    pub fn name(&self) -> String {
        self.untitled().then(|| note_orders::first_line(&self.text)).flatten().unwrap_or_else(|| self.title.clone())
    }
}

/// Заметки лежат в `Arc`: сохранение и сверка карты не копируют их текст.
pub type NoteMap = BTreeMap<String, Arc<Note>>;

/// О чём экран просит приложение.
pub enum Asked {
    Attach { note: String },
    /// Нажатая отметка отдела, процесса или показателя.
    Mark(String),
    /// Версии заметки, а без неё удалённые заметки.
    History { note: Option<String> },
    Follow { link: Link, note: Option<String> },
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

#[derive(Default)]
pub struct Notes {
    items: NoteMap,
    revision: u64,
    index: Index,
    marks: HashMap<String, Marks>,
    found: Option<((u64, bool, String, String, Vec<String>), Vec<String>)>,
    pub(super) open: Option<String>,
    pub(super) query: String,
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

/// Прочитанная папка с заметками.
#[derive(Debug, Default)]
pub struct Imported {
    notes: Vec<Note>,
    files: usize,
    skipped: usize,
}

impl Imported {
    /// Заметки из копии Polygram возвращаются к своим узлам: папка первого уровня названа по узлу.
    pub fn at_home(mut self, names: &Names) -> Self {
        for note in &mut self.notes {
            let (top, rest) = note.folder.split_once('/').unwrap_or((&note.folder, ""));
            if let Some((id, _)) = names.iter().filter(|(_, name)| !top.is_empty() && file_name(name) == top).min() {
                (note.owner, note.folder) = (id.clone(), rest.to_owned());
            }
        }
        self
    }
}

pub(super) fn clean_title(title: &str) -> String {
    let title = title.replace(['[', ']', '|', '\n', '\r'], " ");
    if title.trim().is_empty() { UNTITLED.to_owned() } else { title.trim().to_owned() }
}

/// Содержимое каждой ссылки `[[…]]`.
fn link_ranges(text: &str) -> Vec<Range<usize>> {
    let mut ranges = Vec::new();
    let mut from = 0;
    while let Some(start) = text[from..].find("[[").map(|at| from + at + 2) {
        let Some(length) = text[start..].find("]]") else { break };
        if !text[start..start + length].contains('\n') {
            ranges.push(start..start + length);
        }
        from = start + length;
    }
    ranges
}

/// Папка и название из `папка/Название.md#раздел|подпись`.
fn split_link(link: &str) -> (&str, &str) {
    let path = link.split(['|', '#']).next().unwrap_or_default().trim();
    let path = path.strip_suffix(".md").unwrap_or(path);
    path.rsplit_once(['/', '\\']).unwrap_or(("", path))
}

/// Подпись ссылки в тексте.
pub(super) fn link_label(link: &str) -> &str {
    match link.split_once('|') {
        Some((_, label)) if !label.trim().is_empty() => label.trim(),
        _ => split_link(link).1,
    }
}

impl Notes {
    pub fn items(&self) -> &NoteMap {
        &self.items
    }

    pub fn get(&self, id: &str) -> Option<&Note> {
        self.items.get(id).map(Arc::as_ref)
    }

    pub fn replace(&mut self, items: NoteMap) {
        *self = Self { items, revision: self.revision + 1, ..Self::default() };
    }

    /// Дочитывает тексты из файлов после загрузки карты.
    pub fn load(&mut self, root: &str, paths: BTreeMap<String, String>, map: &Path, vault: Vault) {
        self.disk.load(&mut self.items, Path::new(root), paths, map, vault);
        self.files = self.disk.root().join(ATTACHMENTS);
        self.revision += 1;
    }

    pub fn store(&mut self, names: &Names, map: &Path, vault: Vault) {
        self.disk.store(&self.items, self.writing.as_deref(), names, map, vault);
        self.files = self.disk.root().join(ATTACHMENTS);
        if !self.disk.error.is_empty() {
            self.notice.clone_from(&self.disk.error);
        }
    }

    /// Заметки для файла карты: без текстов, которые уже лежат в своих файлах.
    pub fn in_map(&self) -> NoteMap {
        let apart = |id: &String| self.disk.paths().contains_key(id) && !self.disk.changed.contains_key(id);
        self.items.iter().map(|(id, note)| (id.clone(), if apart(id) { Arc::new(Note { text: String::new(), ..note.as_ref().clone() }) } else { note.clone() })).collect()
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
                self.title_input = if note.untitled() { String::new() } else { note.title.clone() };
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
        let note = Note { owner: owner.to_owned(), title: clean_title(title), text: text.to_owned(), changed: Utc::now(), ..Note::default() };
        // Часы второго компьютера могут спешить: новая заметка всё равно встаёт первой.
        let top = self.items.iter().map(|(id, note)| height(id, note)).max().unwrap_or_default();
        let place = if top >= height(&id, &note) { top + 1_000_000 } else { 0 };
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
        self.title_input = self.get(id).filter(|note| !note.untitled()).map(|note| note.title.clone()).unwrap_or_default();
        self.title_in_text = self.get(id).is_some_and(|note| {
            note.text.trim_start().lines().next().and_then(|line| line.strip_prefix("# ")).is_some_and(|line| line.trim() == note.title.trim())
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

    fn refresh(&mut self) {
        if self.index.revision == Some(self.revision) {
            return;
        }
        let mut titles: HashMap<String, Vec<String>> = HashMap::new();
        for (id, note) in &self.items {
            titles.entry(note.title.to_lowercase()).or_default().push(id.clone());
        }
        self.index = Index { revision: Some(self.revision), titles, ..Index::default() };
        let mut linked_from: HashMap<String, Vec<String>> = HashMap::new();
        for (id, note) in &self.items {
            let targets: HashSet<String> =
                link_ranges(&note.text).into_iter().filter_map(|range| self.resolve(&note.text[range], Some(note))).collect();
            for target in targets.into_iter().filter(|target| target != id) {
                linked_from.entry(target).or_default().push(id.clone());
            }
        }
        self.index.linked_from = linked_from;
        self.marks.retain(|id, _| self.items.contains_key(id));
        for (id, note) in &self.items {
            let read = || Marks { changed: note.changed, size: note.text.len(), marks: note_orders::marked(&note.text), dates: note_dates::dated(&note.text) };
            let known = self.marks.entry(id.clone()).or_insert_with(read);
            if known.changed != note.changed || known.size != note.text.len() {
                *known = read();
            }
            for mark in &known.marks {
                self.index.marked.entry(mark.clone()).or_default().push(id.clone());
            }
        }
    }

    /// Отметки, которые есть в заметках, и сами заметки.
    pub fn marked(&mut self) -> &BTreeMap<String, Vec<String>> {
        self.refresh();
        &self.index.marked
    }

    /// Строки с датами и заметки, где они стоят.
    pub(super) fn dated(&mut self) -> impl Iterator<Item = (&Dated, &str)> {
        self.refresh();
        self.marks.iter().flat_map(|(id, marks)| marks.dates.iter().map(move |dated| (dated, id.as_str())))
    }

    /// Узел или показатель переименовали: в заметках его отметка называется так же.
    pub fn rename_mentions(&mut self, mark: &str, name: &str) {
        for id in self.marked().get(mark).cloned().unwrap_or_default() {
            if let Some(text) = self.get(&id).and_then(|note| note_orders::rename(&note.text, mark, name)) {
                self.write(&id, text);
            }
        }
    }

    /// Из одноимённых заметок ближе та, чья папка указана в ссылке, затем заметка того же узла и папки.
    fn resolve(&self, link: &str, from: Option<&Note>) -> Option<String> {
        let (folder, name) = split_link(link);
        let folder = folder.replace('\\', "/").to_lowercase();
        let same = self.index.titles.get(&name.to_lowercase())?;
        same.iter()
            .filter_map(|id| Some((id, self.items.get(id)?)))
            .max_by_key(|(_, note)| {
                (
                    !folder.is_empty() && note.folder.to_lowercase().ends_with(&folder),
                    from.is_some_and(|from| from.owner == note.owner),
                    from.is_some_and(|from| from.folder == note.folder),
                )
            })
            .map(|(id, _)| id.clone())
    }

    /// Заметка, на которую ведёт `[[ссылка]]`.
    pub fn find(&mut self, link: &str, from: Option<&str>) -> Option<String> {
        self.refresh();
        self.resolve(link, from.and_then(|id| self.get(id)))
    }

    pub fn linked_from(&mut self, id: &str) -> Vec<String> {
        self.refresh();
        self.index.linked_from.get(id).cloned().unwrap_or_default()
    }

    /// Меняет название вместе со ссылками на заметку.
    pub fn rename(&mut self, id: &str, title: &str) {
        let title = clean_title(title);
        let Some(note) = self.get(id) else { return };
        if note.title == title {
            return;
        }
        let name = title.replace('#', " ");
        for source in self.linked_from(id) {
            let Some(note) = self.get(&source) else { continue };
            let mut text = note.text.clone();
            for range in link_ranges(&note.text).into_iter().rev() {
                let link = &note.text[range.clone()];
                if self.resolve(link, Some(note)).as_deref() != Some(id) {
                    continue;
                }
                let old = split_link(link).1;
                let start = range.start + (old.as_ptr() as usize - link.as_ptr() as usize);
                text.replace_range(start..start + old.len(), &name);
            }
            self.rewrite(&source, text);
        }
        if let Some(note) = self.items.get_mut(id) {
            Arc::make_mut(note).title = title;
            self.revision += 1;
        }
    }

    /// Порядок задаёт человек: найденное и список по дням не перетаскивают.
    pub(super) fn movable(&self) -> bool {
        !self.by_day && self.query.trim().is_empty()
    }

    /// Ставит заметку над строкой `at` списка `ids`; `at` за последней строкой — в самый низ.
    pub(super) fn put(&mut self, id: &str, ids: &[String], at: usize) {
        const STEP: i64 = 1_000_000;
        if !self.items.contains_key(id) || ids.get(at).is_some_and(|there| there == id) {
            return;
        }
        let now = |notes: &Self, id: &String| notes.items.get(id).map(|note| height(id, note));
        let (above, below) = ids.split_at(at.min(ids.len()));
        let above: Vec<&String> = above.iter().filter(|other| *other != id).collect();
        let upper = above.last().and_then(|other| now(self, other));
        let lower = below.iter().find(|other| *other != id).and_then(|other| now(self, other));
        let mut place = match (upper, lower) {
            (Some(upper), Some(lower)) if upper - lower > 1 => lower + (upper - lower) / 2,
            (_, Some(lower)) => lower + STEP,
            (Some(upper), None) => upper - STEP,
            (None, None) => return,
        };
        self.set_place(id, place);
        // Между соседями не осталось места: верхние немного поднимаются.
        for other in above.into_iter().rev() {
            if now(self, other).is_none_or(|height| height > place) {
                break;
            }
            place += STEP;
            self.set_place(other, place);
        }
    }

    fn set_place(&mut self, id: &str, place: i64) {
        if let Some(note) = self.items.get_mut(id) {
            Arc::make_mut(note).place = place;
            self.revision += 1;
        }
    }

    /// Заметки узла и те, где он отмечен; у «Я» — всей карты: в порядке человека, а в поиске и по дням — недавно изменённые.
    /// `marks` — номера, под которыми отмечают узел.
    pub(super) fn list(&mut self, owner: &str, marks: &[String]) -> &[String] {
        let key = (self.revision, self.by_day, owner.to_owned(), self.query.trim().to_lowercase(), marks.to_vec());
        if self.found.as_ref().is_none_or(|(known, _)| *known != key) {
            let index = self.marked();
            let marked: HashSet<String> = marks.iter().filter_map(|mark| index.get(mark)).flatten().cloned().collect();
            let mut ids = self.search_by(&key.3, |id, note| owner == USER_ROOT_ID || note.owner == owner || marked.contains(id));
            if self.movable() {
                ids.sort_by_cached_key(|id| std::cmp::Reverse((height(id, &self.items[id]), id.clone())));
            }
            self.found = Some((key, ids));
        }
        self.found.as_ref().map_or(&[], |(_, ids)| ids)
    }

    pub fn search(&self, query: &str, allowed: impl Fn(&Note) -> bool) -> Vec<String> {
        self.search_by(query, |_, note| allowed(note))
    }

    fn search_by(&self, query: &str, allowed: impl Fn(&str, &Note) -> bool) -> Vec<String> {
        let query = query.trim().to_lowercase();
        let mut found: Vec<_> = self
            .items
            .iter()
            .filter(|(id, note)| allowed(id, note))
            .filter_map(|(id, note)| {
                let by_title = note.title.to_lowercase().contains(&query);
                (by_title || note.text.to_lowercase().contains(&query)).then_some((by_title, note.changed, id))
            })
            .collect();
        found.sort_by(|left, right| (right.0, right.1).cmp(&(left.0, left.1)).then(left.2.cmp(right.2)));
        found.into_iter().map(|(_, _, id)| id.clone()).collect()
    }

    /// Полный путь вложения: по названию рядом с картой или как записан в тексте.
    pub fn file(&self, name: &str) -> Option<PathBuf> {
        let name = name.split('|').next().unwrap_or_default().trim();
        let name = name.replace('\\', "/");
        let name = Path::new(&name).file_name()?;
        [&self.files].into_iter().chain(&self.more_files).map(|folder| folder.join(name)).find(|path| path.is_file())
    }

    /// Вложение понадобилось на экране, а файла здесь нет.
    pub fn want(&mut self, name: &str) {
        let name = name.split('|').next().unwrap_or_default().trim().replace('\\', "/");
        if let Some(name) = Path::new(&name).file_name().and_then(|name| name.to_str()).filter(|_| self.shared) {
            self.wanted.insert(name.to_owned());
        }
    }

    pub fn take_wanted(&mut self) -> BTreeSet<String> {
        std::mem::take(&mut self.wanted)
    }

    /// Копирует выбранный файл к карте и ставит ссылку на него в конец заметки.
    pub fn attach(&mut self, id: &str, path: &Path) -> Result<(), String> {
        let fail = |error: std::io::Error| format!("Файл не добавлен: {error}");
        std::fs::create_dir_all(&self.files).map_err(fail)?;
        let part = |part: Option<&std::ffi::OsStr>| clean_title(&part.unwrap_or_default().to_string_lossy());
        let (stem, extension) = (part(path.file_stem()), path.extension().map(|text| format!(".{}", text.to_string_lossy())).unwrap_or_default());
        let stem = if self.shared { format!("{stem} {}", chrono::Local::now().format("%Y-%m-%d %H%M%S")) } else { stem };
        let mut name = format!("{stem}{extension}");
        for number in 2.. {
            if !self.files.join(&name).exists() {
                break;
            }
            name = format!("{stem} {number}{extension}");
        }
        std::fs::copy(path, self.files.join(&name)).map_err(fail)?;
        self.disk.attachments_changed();
        if let Some(note) = self.get(id) {
            let text = format!("{}\n\n![[{name}]]\n", note.text.trim_end());
            self.write(id, text.trim_start().to_owned());
        }
        Ok(())
    }

    /// Добавляет загруженные заметки. Уже загруженные раньше не трогает: их могли изменить здесь.
    pub fn adopt(&mut self, owner: &str, imported: Imported) {
        let known: HashSet<(String, String, String)> =
            self.items.values().map(|note| (note.owner.clone(), note.folder.clone(), note.title.clone())).collect();
        let (mut added, mut kept) = (0, 0);
        for mut note in imported.notes {
            if note.owner.is_empty() {
                owner.clone_into(&mut note.owner);
            }
            if known.contains(&(note.owner.clone(), note.folder.clone(), note.title.clone())) {
                kept += 1;
                continue;
            }
            let id = unique_id("note");
            self.disk.changed.insert(id.clone(), false);
            self.items.insert(id, Arc::new(note));
            added += 1;
        }
        self.revision += 1;
        self.disk.attachments_changed();
        self.notice = format!("Загружено заметок: {added}, вложений: {}.", imported.files);
        if kept > 0 {
            self.notice += &format!(" Уже были и не изменены: {kept}.");
        }
        if imported.skipped > 0 {
            self.notice += &format!(" Не прочитано файлов: {}.", imported.skipped);
        }
    }
}

/// Читает папку с файлами Markdown и копирует вложения, на которые ссылаются заметки. Саму папку не меняет.
pub fn read_folder(root: &Path, files: &Path) -> Result<Imported, String> {
    let mut result = Imported::default();
    let mut others: HashMap<String, PathBuf> = HashMap::new();
    let mut folders = vec![root.to_path_buf()];
    let mut seen = 0;
    while let Some(folder) = folders.pop() {
        let entries = match std::fs::read_dir(&folder) {
            Ok(entries) => entries,
            Err(error) if folder == root => return Err(format!("Папка не открывается: {error}")),
            Err(_) => {
                result.skipped += 1;
                continue;
            }
        };
        for entry in entries.filter_map(Result::ok) {
            let (path, name) = (entry.path(), entry.file_name().to_string_lossy().into_owned());
            let Ok(data) = entry.metadata() else { continue };
            // Ссылки на другие папки не обходятся: они могут вести по кругу.
            if name.starts_with('.') || data.file_type().is_symlink() {
                continue;
            }
            if data.is_dir() {
                if !["node_modules", "target"].contains(&name.as_str()) {
                    folders.push(path);
                }
                continue;
            }
            seen += 1;
            if seen > MAX_FILES {
                return Err("В папке слишком много файлов. Выберите папку с заметками.".to_owned());
            }
            if path.extension().is_none_or(|extension| !extension.eq_ignore_ascii_case("md")) {
                others.insert(name.to_lowercase(), path);
                continue;
            }
            let bytes = if data.len() > MAX_NOTE { None } else { std::fs::read(&path).ok() };
            let Some(bytes) = bytes else {
                result.skipped += 1;
                continue;
            };
            let text = String::from_utf8_lossy(&bytes);
            result.notes.push(Note {
                owner: String::new(),
                title: clean_title(&path.file_stem().unwrap_or_default().to_string_lossy()),
                folder: folder.strip_prefix(root).unwrap_or(Path::new("")).to_string_lossy().replace('\\', "/"),
                text: text.trim_start_matches('\u{feff}').replace("\r\n", "\n"),
                changed: data.modified().map_or_else(|_| Utc::now(), DateTime::from),
                place: 0,
            });
        }
    }
    let mut wanted: HashSet<String> = HashSet::new();
    for note in &result.notes {
        let wiki = link_ranges(&note.text).into_iter().map(|range| note.text[range].split(['|', '#']).next().unwrap_or_default().to_owned());
        let plain = note.text.split("](").skip(1).filter_map(|rest| rest.split_once(')')).map(|(target, _)| super::markdown::decoded(target));
        for link in wiki.chain(plain) {
            wanted.insert(link.rsplit(['/', '\\']).next().unwrap_or_default().trim().to_lowercase());
        }
    }
    for (name, path) in others.into_iter().filter(|(name, _)| wanted.contains(name)) {
        let target = files.join(path.file_name().unwrap_or_default());
        if target.exists() {
            continue;
        }
        let small = std::fs::metadata(&path).is_ok_and(|data| data.len() <= MAX_FILE);
        if small && std::fs::create_dir_all(files).is_ok() && std::fs::copy(&path, &target).is_ok() {
            result.files += 1;
        } else {
            eprintln!("Вложение заметки не скопировано: {name}");
            result.skipped += 1;
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_find_the_nearest_note_and_survive_renaming() {
        let mut notes = Notes::default();
        let plan = notes.add("a", "План", "Подробности: [[Сценарий]], [[Папка/Сценарий.md#Начало|начало]].");
        let near = notes.add("a", "Сценарий", "");
        let far = notes.add("b", "сценарий", "");
        Arc::make_mut(notes.items.get_mut(&far).unwrap()).folder = "Архив/Папка".to_owned();
        notes.revision += 1;
        assert_eq!(notes.find("Сценарий", Some(&plan)), Some(near.clone()));
        assert_eq!(notes.find("Папка/Сценарий.md", Some(&plan)), Some(far.clone()));
        assert_eq!(notes.find("Нет такой", None), None);
        assert_eq!(notes.linked_from(&near), [plan.clone()]);

        notes.rename(&near, "Сценарий эфира");
        assert_eq!(notes.get(&plan).unwrap().text, "Подробности: [[Сценарий эфира]], [[Папка/Сценарий.md#Начало|начало]].");
        assert_eq!(notes.linked_from(&near), [plan.clone()]);
        notes.rename(&far, "Черновик");
        assert!(notes.get(&plan).unwrap().text.ends_with("[[Папка/Черновик.md#Начало|начало]]."));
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
            ids.iter().map(|id| notes.get(id).unwrap().title.clone()).collect()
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
            ids.iter().map(|id| notes.get(id).unwrap().title.clone()).collect()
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
        let saved: Note = serde_json::from_value(serde_json::to_value(notes.get(&b).unwrap()).unwrap()).unwrap();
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
        std::fs::write(vault.join("Эфир/План.md"), "\u{feff}Смотри [[Итог]]\r\n![[схема.png]] ![](img/%D1%84.png)").unwrap();
        std::fs::write(vault.join("Итог.md"), "Готово").unwrap();
        std::fs::write(vault.join(".obsidian/app.md"), "служебное").unwrap();
        for name in ["схема.png", "ф.png", "лишнее.png"] {
            std::fs::write(vault.join(name), "x").unwrap();
        }
        let mut notes = Notes { files: files.clone(), ..Notes::default() };
        notes.adopt("a", read_folder(&vault, &files).unwrap());
        assert_eq!(notes.notice, "Загружено заметок: 2, вложений: 2.");
        let plan = notes.find("Эфир/План", None).unwrap();
        assert_eq!(notes.get(&plan).unwrap().text, "Смотри [[Итог]]\n![[схема.png]] ![](img/%D1%84.png)");
        assert!(notes.file("схема.png|300").is_some() && notes.file("лишнее.png").is_none());

        notes.write(&plan, "Моя правка".to_owned());
        notes.adopt("a", read_folder(&vault, &files).unwrap());
        assert_eq!(notes.items().len(), 2);
        assert_eq!(notes.get(&plan).unwrap().text, "Моя правка");

        notes.attach(&plan, &vault.join("схема.png")).unwrap();
        assert_eq!(notes.get(&plan).unwrap().text, "Моя правка\n\n![[схема 2.png]]\n");
        std::fs::remove_dir_all(root).unwrap();
    }
}
