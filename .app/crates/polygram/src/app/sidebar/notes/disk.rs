//! Папка заметок: чтение и приём чужих правок.

use super::*;

/// Прочитанная папка с заметками.
#[derive(Debug, Default)]
pub struct Imported {
    pub(super) notes: Vec<Note>,
    pub(super) files: usize,
    pub(super) skipped: usize,
}

impl Imported {
    /// Заметки из копии Polygram возвращаются к своим узлам: папка первого уровня названа по узлу.
    pub fn at_home(mut self, names: &Names) -> Self {
        for note in &mut self.notes {
            let (top, rest) = note.folder.split_once('/').unwrap_or((&note.folder, ""));
            if let Some((id, _)) = names
                .iter()
                .filter(|(_, name)| !top.is_empty() && file_name(name) == top)
                .min()
            {
                (note.owner, note.folder) = (id.clone(), rest.to_owned());
            }
        }
        self
    }
}

impl Notes {
    pub(super) fn refresh(&mut self) {
        if self.index.revision == Some(self.revision) {
            return;
        }
        let mut titles: HashMap<String, Vec<String>> = HashMap::new();
        for (id, note) in &self.items {
            titles
                .entry(note.title.to_lowercase())
                .or_default()
                .push(id.clone());
        }
        self.index = Index {
            revision: Some(self.revision),
            titles,
            ..Index::default()
        };
        let mut linked_from: HashMap<String, Vec<String>> = HashMap::new();
        for (id, note) in &self.items {
            let targets: HashSet<String> = link_ranges(&note.text)
                .into_iter()
                .filter_map(|range| self.resolve(&note.text[range], Some(note)))
                .collect();
            for target in targets.into_iter().filter(|target| target != id) {
                linked_from.entry(target).or_default().push(id.clone());
            }
        }
        self.index.linked_from = linked_from;
        self.marks.retain(|id, _| self.items.contains_key(id));
        for (id, note) in &self.items {
            let read = || Marks {
                changed: note.changed,
                size: note.text.len(),
                marks: note_orders::marked(&note.text),
                dates: note_dates::dated(&note.text),
            };
            let known = self.marks.entry(id.clone()).or_insert_with(read);
            if known.changed != note.changed || known.size != note.text.len() {
                *known = read();
            }
            for mark in &known.marks {
                self.index
                    .marked
                    .entry(mark.clone())
                    .or_default()
                    .push(id.clone());
            }
        }
    }

    /// Копирует выбранный файл к карте и ставит ссылку на него в конец заметки.
    pub fn attach(&mut self, id: &str, path: &Path) -> Result<(), String> {
        let part = |part: Option<&std::ffi::OsStr>| {
            clean_title(&part.unwrap_or_default().to_string_lossy())
        };
        let (stem, extension) = (
            part(path.file_stem()),
            path.extension()
                .map(|text| format!(".{}", text.to_string_lossy()))
                .unwrap_or_default(),
        );
        let stem = if self.shared {
            format!("{stem} {}", chrono::Local::now().format("%Y-%m-%d %H%M%S"))
        } else {
            stem
        };
        let name = self.store_file(&stem, &extension, |target| {
            std::fs::copy(path, target).map(|_| ())
        })?;
        if let Some(note) = self.get(id) {
            let text = format!("{}\n\n![[{name}]]\n", note.text.trim_end());
            self.write(id, text.trim_start().to_owned());
        }
        Ok(())
    }

    /// Снимок из буфера обмена становится вложением. Возвращает строку, которая показывает его в заметке.
    pub(in crate::app::sidebar) fn paste_image(
        &mut self,
        picture: &egui::ColorImage,
    ) -> Result<String, String> {
        let [width, height] = picture.size.map(|side| u32::try_from(side).unwrap_or(0));
        let pixels: Vec<u8> = picture
            .pixels
            .iter()
            .flat_map(egui::Color32::to_srgba_unmultiplied)
            .collect();
        let picture = image::RgbaImage::from_raw(width, height, pixels)
            .ok_or("Снимок в буфере обмена повреждён.")?;
        let stem = format!("Снимок {}", chrono::Local::now().format("%Y-%m-%d %H%M%S"));
        let name = self.store_file(&stem, ".png", |target| {
            picture
                .save_with_format(target, image::ImageFormat::Png)
                .map_err(std::io::Error::other)
        })?;
        Ok(format!("![[{name}]]"))
    }

    /// Кладёт файл в папку вложений под свободным именем.
    fn store_file(
        &mut self,
        stem: &str,
        extension: &str,
        put: impl FnOnce(&Path) -> std::io::Result<()>,
    ) -> Result<String, String> {
        let fail = |error: std::io::Error| format!("Файл не добавлен: {error}");
        std::fs::create_dir_all(&self.files).map_err(fail)?;
        let mut name = format!("{stem}{extension}");
        for number in 2.. {
            if !self.files.join(&name).exists() {
                break;
            }
            name = format!("{stem} {number}{extension}");
        }
        put(&self.files.join(&name)).map_err(fail)?;
        self.disk.attachments_changed();
        Ok(name)
    }

    /// Добавляет загруженные заметки. Уже загруженные раньше не трогает: их могли изменить здесь.
    pub fn adopt(&mut self, owner: &str, imported: Imported) {
        let known: HashSet<(String, String, String)> = self
            .items
            .values()
            .map(|note| (note.owner.clone(), note.folder.clone(), note.title.clone()))
            .collect();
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
            let (path, name) = (
                entry.path(),
                entry.file_name().to_string_lossy().into_owned(),
            );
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
            if path
                .extension()
                .is_none_or(|extension| !extension.eq_ignore_ascii_case("md"))
            {
                others.insert(name.to_lowercase(), path);
                continue;
            }
            let bytes = if data.len() > MAX_NOTE {
                None
            } else {
                std::fs::read(&path).ok()
            };
            let Some(bytes) = bytes else {
                result.skipped += 1;
                continue;
            };
            let text = String::from_utf8_lossy(&bytes);
            result.notes.push(Note {
                owner: String::new(),
                title: clean_title(&path.file_stem().unwrap_or_default().to_string_lossy()),
                folder: folder
                    .strip_prefix(root)
                    .unwrap_or(Path::new(""))
                    .to_string_lossy()
                    .replace('\\', "/"),
                text: text.trim_start_matches('\u{feff}').replace("\r\n", "\n"),
                changed: data.modified().map_or_else(|_| Utc::now(), DateTime::from),
                place: 0,
            });
        }
    }
    let mut wanted: HashSet<String> = HashSet::new();
    for note in &result.notes {
        let wiki = link_ranges(&note.text).into_iter().map(|range| {
            note.text[range]
                .split(['|', '#'])
                .next()
                .unwrap_or_default()
                .to_owned()
        });
        let plain = note
            .text
            .split("](")
            .skip(1)
            .filter_map(|rest| rest.split_once(')'))
            .map(|(target, _)| super::super::markdown::decoded(target));
        for link in wiki.chain(plain) {
            wanted.insert(
                link.rsplit(['/', '\\'])
                    .next()
                    .unwrap_or_default()
                    .trim()
                    .to_lowercase(),
            );
        }
    }
    for (name, path) in others.into_iter().filter(|(name, _)| wanted.contains(name)) {
        let target = files.join(path.file_name().unwrap_or_default());
        if target.exists() {
            continue;
        }
        let small = std::fs::metadata(&path).is_ok_and(|data| data.len() <= MAX_FILE);
        if small && std::fs::create_dir_all(files).is_ok() && std::fs::copy(&path, &target).is_ok()
        {
            result.files += 1;
        } else {
            eprintln!("Вложение заметки не скопировано: {name}");
            result.skipped += 1;
        }
    }
    Ok(result)
}
