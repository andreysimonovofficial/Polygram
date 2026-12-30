//! Заметки и карта: хранение, ссылки и обход.

use super::*;

impl PolygramApp {
    /// Имена узлов: так называются папки с их заметками.
    pub(crate) fn note_names(&self) -> note_files::Names {
        let nodes = self
            .canvas
            .objects
            .iter()
            .map(|object| (object.id.clone(), object.name.clone()));
        nodes
            .chain([(model::AGENT_ROOT_ID.to_owned(), "Поли".to_owned())])
            .collect()
    }

    /// Записывает изменённые заметки в их файлы.
    pub(crate) fn store_notes(&mut self) {
        let (names, map) = (self.note_names(), super::super::persistence::map_file(self));
        let vault = note_files::Vault::new(self.persistence.backups.dir());
        self.sidebar.notes.store(&names, &map, vault);
    }

    /// Правки заметок из других программ и копии вложений.
    pub(crate) fn tick_notes(&mut self, ctx: &egui::Context) {
        if super::super::persistence::is_frozen(self) {
            return;
        }
        let names = self.note_names();
        self.sidebar
            .notes
            .tick(ctx, &names, &self.persistence.attachments());
    }

    /// Выполняет то, о чём попросили заметки и ссылки: диалоги, загрузку, переходы.
    pub(super) fn serve_notes(&mut self, ctx: &egui::Context, node: &str) {
        let notes = &mut self.sidebar.notes;
        match notes.asked.take() {
            Some(notes::Asked::Attach { note }) => {
                for path in rfd::FileDialog::new().pick_files().into_iter().flatten() {
                    if let Err(error) = notes.attach(&note, &path) {
                        notes.notice = error;
                    }
                }
            }
            Some(notes::Asked::Mark(mark)) => {
                if let Some(id) = self
                    .sidebar
                    .catalog
                    .owner(&mark)
                    .map(|target| target.id.clone())
                {
                    self.select_node(&id);
                    self.sidebar.pinned = true;
                }
            }
            Some(notes::Asked::History { note }) => self.open_note_history(note),
            Some(notes::Asked::Follow { link, note }) => {
                self.follow_link(ctx, link, node, note.as_deref())
            }
            None => {}
        }
        if let Some(link) = self.sidebar.follow.take() {
            self.follow_link(ctx, link, node, None);
        }
    }

    /// Открывает нажатую ссылку. `note` — заметка, в которой она стоит.
    pub(crate) fn follow_link(
        &mut self,
        ctx: &egui::Context,
        link: markdown::Link,
        node: &str,
        note: Option<&str>,
    ) {
        let notes = &mut self.sidebar.notes;
        let error = match link {
            markdown::Link::Url(url) => {
                ctx.open_url(egui::OpenUrl::new_tab(url));
                return;
            }
            markdown::Link::Note(name) => {
                if let Some(id) = notes.find(&name, note) {
                    self.open_note(&id);
                    return;
                }
                if let Some(path) = notes.file(&name) {
                    super::super::open_path::open_path(&path.to_string_lossy())
                } else if note.is_some() {
                    // Как в Obsidian: ссылка на несуществующую заметку создаёт её.
                    let owner = note
                        .and_then(|id| notes.get(id))
                        .map_or(node, |note| note.owner.as_str())
                        .to_owned();
                    let title = name.split(['|', '#']).next().unwrap_or_default().to_owned();
                    let title = title
                        .rsplit(['/', '\\'])
                        .next()
                        .unwrap_or_default()
                        .trim_end_matches(".md")
                        .to_owned();
                    notes.new_note(&owner, &title);
                    return;
                } else {
                    Err(format!("Заметки «{name}» нет."))
                }
            }
            markdown::Link::File(name) => {
                if let Some(id) = name
                    .ends_with(".md")
                    .then(|| notes.find(&name, note))
                    .flatten()
                {
                    self.open_note(&id);
                    return;
                }
                let path = notes.file(&name).unwrap_or_else(|| {
                    let folder = self.sidebar.node_config(node).claude.folder;
                    // «файл.rs:12» указывает на строку, для Windows она лишняя.
                    let file = name.rsplit_once(':').filter(|(_, line)| {
                        !line.is_empty() && line.bytes().all(|sign| sign.is_ascii_digit())
                    });
                    std::path::Path::new(&folder).join(file.map_or(name.as_str(), |(file, _)| file))
                });
                super::super::open_path::open_path(&path.to_string_lossy())
            }
        };
        if let Err(error) = error {
            if note.is_some() {
                self.sidebar.notes.notice = error;
            } else {
                self.append_agent_chat(node, error, "link-error", Vec::new());
            }
        }
    }

    /// Открывает заметку там, где человек уже читает заметки, а из других мест — на своём экране.
    pub(crate) fn open_note(&mut self, id: &str) {
        let Some(owner) = self.sidebar.notes.get(id).map(|note| note.owner.clone()) else {
            return;
        };
        let selected = self.sidebar.selected_tree.as_deref();
        let here = self.sidebar.tab == state::Tab::Notes
            && (selected == Some(model::USER_ROOT_ID) || selected == Some(owner.as_str()));
        if !here {
            self.select_node(model::NOTES_ID);
        }
        self.sidebar.notes.show(id);
    }
}
