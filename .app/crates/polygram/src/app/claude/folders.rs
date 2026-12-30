//! Рабочие папки узлов и файлы из ответов.

use super::*;

/// Собственная папка узла внутри обычной. После переименования узла находится прежняя: по номеру в конце имени.
pub(super) fn own_folder(name: &str) -> Result<String, String> {
    let common = default_folder()?;
    let Some((_, id)) = name.rsplit_once('#').filter(|(_, id)| {
        !id.is_empty()
            && id
                .chars()
                .all(|sign| sign.is_alphanumeric() || "-_".contains(sign))
    }) else {
        return Ok(common);
    };
    let ending = format!(" #{id}");
    let known = std::fs::read_dir(&common)
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .find(|entry| {
            entry
                .file_name()
                .to_str()
                .is_some_and(|name| name.ends_with(&ending) || name == &ending[1..])
                && entry.path().is_dir()
        });
    let folder = known.map_or_else(|| Path::new(&common).join(name), |entry| entry.path());
    // Имя пришло с другого компьютера: из обычной папки оно вывести не может.
    if folder.parent() != Some(Path::new(&common)) {
        return Ok(common);
    }
    std::fs::create_dir_all(&folder).map_err(|error| format!("Папка узла не создана: {error}"))?;
    Ok(folder.to_string_lossy().into_owned())
}

/// Обычная папка агентов: она есть всегда, выбирать её не нужно.
pub(super) fn default_folder() -> Result<String, String> {
    let home = if cfg!(test) {
        Some(std::env::temp_dir().into_os_string())
    } else {
        std::env::var_os("USERPROFILE")
    };
    let folder = Path::new(&home.ok_or("Windows не назвала папку пользователя.")?)
        .join("Polygram")
        .join("Проекты");
    std::fs::create_dir_all(&folder)
        .map_err(|error| format!("Папка для агентов не создана: {error}"))?;
    Ok(folder.to_string_lossy().into_owned())
}

/// Как агент узнаёт, где он работает. Решается перед запуском: место могли сменить, пока задача ждала.
pub(super) fn place_instruction(server: bool) -> &'static str {
    if server {
        "\n\nТы работаешь как Claude Code на сервере пользователя, твой ответ появится в чате Polygram на другом его \
         компьютере. Отвечай кратко. Готовые файлы и изображения называй полным путём в обратных \
         кавычках: Polygram заберёт их на тот компьютер и покажет в чате."
    } else {
        "\n\nТы работаешь как Claude Code на компьютере пользователя, твой ответ появится в чате Polygram. \
         Отвечай кратко. Готовые файлы и изображения называй полным путём в обратных кавычках: \
         Polygram покажет их в чате."
    }
}

impl PolygramApp {
    /// Своя папка узла, а без неё — папка ближайшего Отдела выше. Доступ так не передаётся.
    pub(super) fn node_folder(&self, target_id: &str, server: bool) -> String {
        let objects = &self.canvas.objects;
        let parent = |id: &String| {
            objects
                .iter()
                .find(|object| object.id == *id)?
                .parent
                .clone()
        };
        std::iter::successors(Some(target_id.to_owned()), parent)
            .take(objects.len() + 1)
            .map(|id| {
                let link = self.sidebar.node_config(&id).claude;
                if server {
                    link.server_folder
                } else {
                    link.folder
                }
            })
            .find(|folder| !folder.is_empty())
            .unwrap_or_default()
    }

    /// Название рядом с номером понятно человеку, а номер не меняется при переименовании узла.
    pub(super) fn own_folder(&self, target_id: &str) -> String {
        let name: String = self
            .person_name(target_id)
            .unwrap_or_default()
            .chars()
            .take(60)
            .collect();
        let name = name.replace(
            |sign: char| sign.is_control() || "<>:\"/\\|?*#".contains(sign),
            " ",
        );
        format!("{} #{target_id}", name.trim()).trim().to_owned()
    }

    /// Сессия открывается только из своей папки: начатая в общей папке там и продолжается.
    pub(super) fn session_folder(
        &self,
        target_id: &str,
        session_id: &str,
    ) -> Result<String, String> {
        let folder = self.folder_here(target_id)?;
        let common = default_folder()?;
        let began = self
            .sidebar
            .session(target_id, session_id)
            .and_then(|session| session.claude.as_ref())
            .map(|step| step.folder.as_str());
        let own = Path::new(&folder).parent() == Some(Path::new(&common));
        Ok(if own && began == Some(&common) {
            common
        } else {
            folder
        })
    }

    pub(crate) fn folder_here(&self, target_id: &str) -> Result<String, String> {
        let own = self.node_folder(target_id, false);
        // Работу, начатую на самом сервере, ждёт та же папка, что и присланную с ноутбука.
        let folder = if own.is_empty() && self.claude.is_server() {
            self.node_folder(target_id, true)
        } else {
            own
        };
        match folder {
            folder if folder.is_empty() => own_folder(&self.own_folder(target_id)),
            folder if Path::new(&folder).is_dir() => Ok(folder),
            folder => Err(format!(
                "Папки «{folder}» нет. Измените её в настройках этого чата."
            )),
        }
    }

    /// Что приложил человек, агент читает и вне своей папки. Названное агентом — только из общей папки
    /// агентов: иначе один агент открывал бы другому любой файл компьютера.
    pub(super) fn attached_files(&self, target_id: &str, session_id: &str) -> Vec<String> {
        let common = default_folder().unwrap_or_default();
        let shared = |path: &str| {
            !common.is_empty() && Path::new(path).starts_with(&common) && !path.contains("..")
        };
        let messages = self
            .sidebar
            .chats
            .get(target_id)
            .map_or(&[][..], Vec::as_slice);
        let mut files: Vec<String> = Vec::new();
        for message in messages
            .iter()
            .filter(|message| message.session_id.as_deref() == Some(session_id))
        {
            let person = message.role == MessageRole::User && message.source_id.is_none();
            for widget in &message.widgets {
                let paths = match widget {
                    ChatWidget::Image { path, .. } | ChatWidget::File { path, .. } => vec![path],
                    ChatWidget::Comparison {
                        before_path,
                        after_path,
                        ..
                    } => vec![before_path, after_path],
                    _ => Vec::new(),
                };
                files.extend(
                    paths
                        .into_iter()
                        .filter(|path| person || shared(path))
                        .cloned(),
                );
            }
        }
        // Файлы из описаний. Работе внешнего помощника они не открываются.
        if let Some(session) = self
            .sidebar
            .session(target_id, session_id)
            .filter(|session| !session.outside)
        {
            files.extend(self.described_files(target_id));
            files.extend(
                session
                    .own_work()
                    .into_iter()
                    .flat_map(|work| self.described_files(&work.target_id)),
            );
        }
        files.sort();
        files.dedup();
        files
    }
}

/// Файлы, названные в ответе в обратных кавычках или записанные за эту работу, показываются прямо в чате.
/// Существующие файлы, которые агент записал или назвал в ответе.
pub(super) fn named_files(
    text: &str,
    written: &[String],
    folder: &Path,
) -> Vec<std::path::PathBuf> {
    let mut found: Vec<std::path::PathBuf> = Vec::new();
    for name in text
        .split('`')
        .skip(1)
        .step_by(2)
        .map(str::trim)
        .chain(written.iter().map(String::as_str))
    {
        // Пустые и многострочные вставки — не пути; сетевые пути не открываем.
        if name.is_empty()
            || name.contains('\n')
            || name.starts_with("\\\\")
            || name.starts_with("//")
        {
            continue;
        }
        // Один и тот же файл называют и с прямыми, и с обратными косыми чертами.
        let path: std::path::PathBuf = folder.join(name).components().collect();
        if found.len() < MAX_FILES && path.is_file() && !found.contains(&path) {
            found.push(path);
        }
    }
    found
}

pub(super) fn file_widgets(text: &str, written: &[String], folder: &Path) -> Vec<ChatWidget> {
    named_files(text, written, folder)
        .into_iter()
        .map(|path| {
            let title = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            let extension = path
                .extension()
                .map(|extension| extension.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            let path = path.to_string_lossy().into_owned();
            if matches!(
                extension.as_str(),
                "png" | "jpg" | "jpeg" | "gif" | "bmp" | "webp"
            ) {
                ChatWidget::Image {
                    alt: title.clone(),
                    title,
                    path,
                }
            } else {
                ChatWidget::File {
                    title,
                    path,
                    open_label: "Открыть".to_owned(),
                }
            }
        })
        .collect()
}
