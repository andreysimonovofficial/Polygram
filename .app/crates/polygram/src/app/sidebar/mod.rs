//! Единый Sidebar: древо карты, чат выбранной цели и голосовая Поли.

pub(crate) mod attach;
pub(crate) mod catalog;
mod chat;
mod chat_image;
mod composer;
mod evidence;
pub(crate) mod markdown;
pub(crate) mod meeting;
mod mention;
pub(crate) mod note_files;
pub(crate) mod note_history;
pub(crate) mod note_send;
pub(crate) mod notes;
mod note_editor;
pub(crate) mod note_mention;
pub(crate) mod note_orders;
mod note_text;
pub(crate) mod notes_screen;
mod notes_view;
mod tasks_screen;
pub(crate) mod model;
mod process;
pub(crate) mod branch;
pub(crate) mod result_card;
pub(crate) mod result_report;
mod session_panel;
pub(crate) mod sessions;
mod settings;
pub(crate) mod state;
pub(crate) mod style;
pub(crate) mod text;
pub(crate) mod todo;
pub(crate) mod today;
mod tree;
pub(crate) mod usage_panel;

use std::collections::BTreeSet;
use std::time::Duration;

use polygram_core::{runtime::Published, Command, NodeKind, Scope};

pub use settings::render as render_settings;
pub(crate) use settings::render_poly_settings;
pub use state::{SidebarSnapshot, SidebarState};

use crate::app::{persistence, runs::RunControl, PolygramApp};

/// Нарисовать панели до CentralPanel, сохранив холст рабочим центром справа.
pub fn render(app: &mut PolygramApp, ui: &mut egui::Ui, published: &Published) {
    let ctx = ui.ctx().clone();
    sync_with_live_map(app, published);
    app.refresh_catalog(published);
    if app.sidebar.tick_pending_replies() {
        ctx.request_repaint();
    }
    if app.sidebar.has_pending_replies() {
        ctx.request_repaint_after(Duration::from_millis(30));
    }
    app.sidebar
        .update_hover_previews(ctx.input(|input| input.pointer.hover_pos()));

    notes_screen::quick_key(app, &ctx);
    app.settle_todos();
    app.sidebar.today_waiting = today::waiting(app).len();
    app.sidebar.tasks_waiting = app.sidebar.stage_count(todo::Stage::Waiting);
    if let Some(action) = tree::show(ui, &mut app.sidebar, &published.geometry.objects) {
        app.highlighted_metric = None;
        app.selected_container = None;
        app.select_node(&action.object_id);
    }

    notes_screen::render_quick(app, &ctx);
    note_history::render(app, &ctx);
    attach::render(app, &ctx);
    if notes_screen::show(app, ui) {
        app.serve_notes(&ctx, model::USER_ROOT_ID);
        return;
    }
    if meeting::show(app, ui) || today::show(app, ui) || tasks_screen::show(app, ui) {
        return;
    }
    if app.sidebar.selected_tree.as_deref() == Some(model::USER_ROOT_ID) {
        if let Some(link) = process::show_user(ui, &mut app.sidebar) {
            app.open_session(&link);
        }
        app.serve_notes(&ctx, model::USER_ROOT_ID);
        return;
    }
    let mut target = model::SidebarTarget::resolve(
        &published.geometry.objects,
        app.sidebar.selected_tree.as_deref(),
    );
    if target.kind == model::SidebarTargetKind::Poly {
        target.description.clone_from(&app.sidebar.poly_description);
        app.refresh_guide();
    }
    if let Some(text) = app.voice.take_dictated(&target.id) {
        composer::insert_dictated(&ctx, &mut app.sidebar, &target.id, &text);
    }
    composer::show_dictated(&ctx, &mut app.sidebar, &target.id, app.voice.dictated_so_far(&target.id));
    if app.voice.dictating() {
        ctx.request_repaint_after(Duration::from_millis(100));
    }
    if std::mem::take(&mut app.sidebar.focus_composer) {
        ctx.memory_mut(|memory| memory.request_focus(composer::input_id(&target.id)));
    }
    let voice_data = app
        .voice
        .panel_data(&target.id, app.calls_off(&target.id));
    let supervisor_children = if target.kind == model::SidebarTargetKind::Department {
        app.supervisor_children(&target.id)
    } else {
        Vec::new()
    };
    let recipients = app.allowed_message_targets(&target.id);
    let shown = app.sidebar.shown_session(&target.id).map(|session| session.id.clone()).unwrap_or_default();
    let claude_activity = app.claude.activity(&target.id, &shown);
    let waits_for_server = app.claude.waits_for_server(&target.id, &shown);
    let target_text_active =
        claude_activity.is_some() || app.voice.text_target_active(&target.id);
    let partial_answer = app.claude.partial_answer(&target.id, &shown).or_else(|| app.voice.partial_answer(&target.id));
    if target_text_active {
        ctx.request_repaint_after(Duration::from_millis(100));
    }
    let paused = app.is_object_paused(&target.id);
    let run_line = app.run_line(&target.id);
    let meter = usage_panel::Meter {
        live: app.claude.live_usage(&target.id, &shown),
        left: app.budget(&target.id),
        day: app.spent_today(),
        plan_limit: app.claude.plan_limit(),
    };
    let action = process::show(
        ui,
        &mut app.sidebar,
        &target,
        &voice_data,
        &supervisor_children,
        &recipients,
        target_text_active,
        claude_activity.as_deref(),
        partial_answer,
        waits_for_server,
        paused,
        run_line.as_ref(),
        &meter,
    );
    let writes_to_model = !app.sidebar.composer.trim().is_empty()
        && !app.sidebar.chat_entity(&target).is_person()
        && !app.sidebar.node_config(&target.id).claude.enabled;
    if writes_to_model {
        app.voice.prepare_text_helper();
    }
    if let Some(link) = action.open_session {
        app.open_session(&link);
    }
    for widget_action in action.widget_actions {
        app.execute_chat_action(widget_action);
    }
    if action.pause {
        let (Ok(text) | Err(text)) = app.control_run(&target.id, RunControl::PauseToggle);
        app.append_agent_chat(&target.id, text, "pause", Vec::new());
    }
    match action.usage {
        Some(usage_panel::Press::Today) => {
            app.select_node(model::TODAY_ID);
            app.sidebar.pinned = true;
        }
        Some(usage_panel::Press::Limit) => app.open_settings(super::settings_window::Section::Agents),
        Some(usage_panel::Press::NewSession) => app.sidebar.start_session(&target.id),
        None => {}
    }
    if action.attach_files {
        app.pick_sidebar_attachments();
    }
    if action.send {
        app.submit_sidebar_text(&target);
    }
    if action.human_reply {
        app.submit_human_reply(&target);
    }
    if let Some((object_id, description)) = action.description_save {
        save_description(app, object_id, description);
    }
    if action.dictate {
        app.voice.toggle_dictation(&target.id);
    }
    if action.close_dictation_notice {
        app.voice.close_dictation_notice();
    }
    if action.talk {
        app.toggle_call(&target);
    }
    render_forward_picker(app, &ctx);
    result_report::render(app, &ctx);
    branch::render(app, &ctx);
    app.serve_notes(&ctx, &target.id);
}

/// Описание Отдела и Процесса принадлежит Engine, описание Поли — Sidebar: на карте её нет.
fn save_description(app: &mut PolygramApp, object_id: String, description: String) {
    if object_id == model::AGENT_ROOT_ID {
        app.sidebar.poly_description = description;
        persistence::save_now(app);
        return;
    }
    match app.engine.apply(
        Scope::Root,
        Command::SetObjectDescription {
            object: object_id,
            description,
        },
    ) {
        Ok(_) => {
            app.sync_canvas_from_engine();
            persistence::save_now(app);
        }
        Err(error) => eprintln!("Не удалось сохранить описание объекта: {error}"),
    }
}

/// Переход к исходной сессии: выбирает её узел тем же путём, что и клик в дереве.
impl PolygramApp {
    pub(crate) fn open_session(&mut self, link: &sessions::SessionLink) {
        self.select_node(&link.target_id);
        self.sidebar.tab = state::Tab::Chat;
        self.sidebar.view_session(&link.target_id, &link.session_id);
    }

    /// Имена узлов: так называются папки с их заметками.
    pub(crate) fn note_names(&self) -> note_files::Names {
        let nodes = self.canvas.objects.iter().map(|object| (object.id.clone(), object.name.clone()));
        nodes.chain([(model::AGENT_ROOT_ID.to_owned(), "Поли".to_owned())]).collect()
    }

    /// Записывает изменённые заметки в их файлы.
    pub(crate) fn store_notes(&mut self) {
        let (names, map) = (self.note_names(), super::persistence::map_file(self));
        let vault = note_files::Vault::new(self.persistence.backups.dir());
        self.sidebar.notes.store(&names, &map, vault);
    }

    /// Номера показателей и список того, что можно отметить в заметке, следуют за картой.
    fn refresh_catalog(&mut self, published: &Published) {
        let user = model::user_display_name(&self.sidebar.user_name).to_owned();
        if !std::mem::take(&mut self.sidebar.catalog_stale) && self.sidebar.catalog.is_fresh(published.rev, &user) {
            return;
        }
        let numbered = catalog::number_metrics(published, &mut self.sidebar.metric_ids);
        polygram_core::id_allocator::reserve(self.sidebar.metric_ids.values().cloned().collect());
        let fresh = catalog::Catalog::new(published, self.engine.hierarchy(), &self.sidebar.metric_ids, &user);
        let renamed = fresh.renamed(&self.sidebar.catalog);
        self.sidebar.catalog = std::sync::Arc::new(fresh);
        for (id, name) in renamed {
            self.sidebar.notes.rename_mentions(&id, &name);
        }
        if numbered {
            persistence::save_now(self);
        }
    }

    /// Видимый номер показателя, который стоит у Процесса.
    pub(crate) fn metric_code(&self, object: &str, entry: &str) -> Option<String> {
        let object = self.canvas.objects.iter().find(|known| known.id == object)?;
        let entry = object.requests.iter().chain(&object.results).find(|known| known.name == entry)?;
        let hierarchy = self.engine.hierarchy();
        let definition = hierarchy.metric_def(hierarchy.object_metric(polygram_core::EntryIx(entry.ix)).metric_def);
        self.sidebar.metric_ids.get(&definition.ext_id).cloned()
    }

    /// Правки заметок из других программ и копии вложений.
    pub(crate) fn tick_notes(&mut self, ctx: &egui::Context) {
        if super::persistence::is_frozen(self) {
            return;
        }
        let names = self.note_names();
        self.sidebar.notes.tick(ctx, &names, &self.persistence.attachments());
    }

    /// Выполняет то, о чём попросили заметки и ссылки: диалоги, загрузку, переходы.
    fn serve_notes(&mut self, ctx: &egui::Context, node: &str) {
        let notes = &mut self.sidebar.notes;
        match notes.importing.as_ref().map(|import| import.try_recv()) {
            Some(Ok((owner, Ok(imported)))) => {
                notes.importing = None;
                notes.adopt(&owner, imported);
            }
            Some(Ok((_, Err(error)))) => {
                notes.importing = None;
                notes.notice = error;
            }
            Some(Err(std::sync::mpsc::TryRecvError::Empty)) => ctx.request_repaint_after(std::time::Duration::from_millis(200)),
            Some(Err(std::sync::mpsc::TryRecvError::Disconnected)) => {
                notes.importing = None;
                notes.notice = "Загрузка прервалась. Попробуйте ещё раз.".to_owned();
            }
            None => {}
        }
        match notes.asked.take() {
            Some(notes::Asked::Import { owner }) => {
                if let Some(folder) = rfd::FileDialog::new().set_title("Папка с заметками Obsidian").pick_folder() {
                    let (sender, receiver) = std::sync::mpsc::channel();
                    let files = notes.files.clone();
                    std::thread::spawn(move || sender.send((owner, notes::read_folder(&folder, &files))));
                    notes.importing = Some(receiver);
                }
            }
            Some(notes::Asked::Attach { note }) => {
                for path in rfd::FileDialog::new().pick_files().into_iter().flatten() {
                    if let Err(error) = notes.attach(&note, &path) {
                        notes.notice = error;
                    }
                }
            }
            Some(notes::Asked::Mark(mark)) => {
                if let Some(id) = self.sidebar.catalog.owner(&mark).map(|target| target.id.clone()) {
                    self.select_node(&id);
                    self.sidebar.pinned = true;
                }
            }
            Some(notes::Asked::History { note }) => self.open_note_history(note),
            Some(notes::Asked::Send { note, only }) => self.send_note_to_poly(&note, only),
            Some(notes::Asked::Accept(todo)) => self.accept_todo(&todo),
            Some(notes::Asked::Work { link, answer }) => {
                self.open_session(&link);
                self.sidebar.pinned = true;
                self.sidebar.focus_composer = answer;
            }
            Some(notes::Asked::Follow { link, note }) => self.follow_link(ctx, link, node, note.as_deref()),
            None => {}
        }
        if let Some(link) = self.sidebar.follow.take() {
            self.follow_link(ctx, link, node, None);
        }
    }

    /// Открывает нажатую ссылку. `note` — заметка, в которой она стоит.
    pub(crate) fn follow_link(&mut self, ctx: &egui::Context, link: markdown::Link, node: &str, note: Option<&str>) {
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
                    super::open_path::open_path(&path.to_string_lossy())
                } else if note.is_some() {
                    // Как в Obsidian: ссылка на несуществующую заметку создаёт её.
                    let owner = note.and_then(|id| notes.get(id)).map_or(node, |note| note.owner.as_str()).to_owned();
                    let title = name.split(['|', '#']).next().unwrap_or_default().to_owned();
                    let title = title.rsplit(['/', '\\']).next().unwrap_or_default().trim_end_matches(".md").to_owned();
                    notes.new_note(&owner, &title);
                    return;
                } else {
                    Err(format!("Заметки «{name}» нет."))
                }
            }
            markdown::Link::File(name) => {
                if let Some(id) = name.ends_with(".md").then(|| notes.find(&name, note)).flatten() {
                    self.open_note(&id);
                    return;
                }
                let path = notes.file(&name).unwrap_or_else(|| {
                    let folder = self.sidebar.node_config(node).claude.folder;
                    // «файл.rs:12» указывает на строку, для Windows она лишняя.
                    let file = name.rsplit_once(':').filter(|(_, line)| !line.is_empty() && line.bytes().all(|sign| sign.is_ascii_digit()));
                    std::path::Path::new(&folder).join(file.map_or(name.as_str(), |(file, _)| file))
                });
                super::open_path::open_path(&path.to_string_lossy())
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
        let Some(owner) = self.sidebar.notes.get(id).map(|note| note.owner.clone()) else { return };
        let selected = self.sidebar.selected_tree.as_deref();
        let here = self.sidebar.tab == state::Tab::Notes && (selected == Some(model::USER_ROOT_ID) || selected == Some(owner.as_str()));
        if !here {
            self.select_node(model::NOTES_ID);
        }
        self.sidebar.notes.show(id);
    }

    /// Выбирает узел так же, как нажатие в древе.
    pub(crate) fn select_node(&mut self, id: &str) {
        if id == model::USER_ROOT_ID {
            self.selected_objects.clear();
            self.sidebar.select_user();
        } else if id == model::AGENT_ROOT_ID {
            self.selected_objects.clear();
            self.sidebar.select_poly();
        } else if model::is_screen_id(id) || self.sidebar.meetings.contains_key(id) {
            self.selected_objects.clear();
            self.sidebar.select_target(id.to_owned());
        } else {
            self.selected_objects = vec![id.to_owned()];
            self.sidebar.select_target(id.to_owned());
            self.focus_object(id.to_owned());
            self.sidebar.expanded.extend(model::ancestor_ids(&self.canvas.objects, id));
        }
    }
}

fn render_forward_picker(app: &mut PolygramApp, ctx: &egui::Context) {
    let Some((source_id, message_index)) = app.sidebar.forward_message.clone() else {
        return;
    };
    let targets = app.allowed_message_targets(&source_id);
    let mut close = ctx.input(|input| input.key_pressed(egui::Key::Escape));
    let mut selected = None;
    egui::Modal::new(egui::Id::unique("forward_message_window"))
        .backdrop_color(egui::Color32::from_black_alpha(
            polygram_canvas::modal::MODAL_OVERLAY_ALPHA,
        ))
        .frame(polygram_canvas::modal::modal_frame())
        .show(ctx, |ui| {
            ui.set_min_size(egui::vec2(440.0, 220.0));
            ui.set_max_size(egui::vec2(520.0, 440.0));
            if polygram_canvas::modal::header(
                ui,
                "Передать сообщение",
                "Только разрешённые иерархией и связями получатели",
                None,
            ) {
                close = true;
            }
            if targets.is_empty() {
                ui.label("Нет разрешённых получателей для этого узла.");
            } else {
                egui::ScrollArea::vertical()
                    .max_height(300.0)
                    .show(ui, |ui| {
                        for target in &targets {
                            if ui
                                .button(format!("{} #{}", target.name, target.id))
                                .clicked()
                            {
                                selected = Some(target.id.clone());
                            }
                        }
                    });
            }
            if polygram_canvas::modal::footer(ui) {
                close = true;
            }
        });
    if let Some(target_id) = selected {
        if let Err(error) = app.forward_message_to(&source_id, message_index, &target_id) {
            app.append_agent_chat(
                &source_id,
                format!("Не удалось передать сообщение: {error}"),
                "forward-error",
                Vec::new(),
            );
            persistence::save_now(app);
        }
    }
    if close {
        app.sidebar.forward_message = None;
    }
}

/// Синхронизировать выбор и удалить ссылки на исчезнувшие объекты после restore/удаления.
fn sync_with_live_map(app: &mut PolygramApp, published: &Published) {
    let live_objects: BTreeSet<&str> = published
        .geometry
        .objects
        .iter()
        .filter(|object| matches!(object.kind, NodeKind::Department | NodeKind::Process))
        .map(|object| object.id.as_str())
        .collect();

    if app.runs.retain_live(&live_objects) {
        persistence::save_now(app);
    }
    app.sidebar
        .expanded
        .retain(|id| model::is_root_id(id) || live_objects.contains(id.as_str()));
    app.sidebar
        .chats
        .retain(|id, _| id == model::AGENT_ROOT_ID || live_objects.contains(id.as_str()));
    app.sidebar
        .sessions
        .retain(|id, _| id == model::AGENT_ROOT_ID || live_objects.contains(id.as_str()));
    app.sidebar
        .viewed_sessions
        .retain(|id, _| id == model::AGENT_ROOT_ID || live_objects.contains(id.as_str()));
    app.sidebar
        .node_configs
        .retain(|id, _| live_objects.contains(id.as_str()));
    app.sidebar
        .todos
        .retain(|id, _| model::is_root_id(id) || live_objects.contains(id.as_str()));
    let meetings = &app.sidebar.meetings;
    app.sidebar.unread.retain(|id| id == model::AGENT_ROOT_ID || live_objects.contains(id.as_str()) || meetings.contains_key(id));
    if app.sidebar.tab != state::Tab::Chat {
        let names = published.geometry.objects.iter().map(|object| (object.id.clone(), object.name.clone()));
        app.sidebar.node_names = names.chain([(model::AGENT_ROOT_ID.to_owned(), "Поли".to_owned())]).collect();
    }
    if app
        .sidebar
        .outgoing_target
        .as_deref()
        .is_some_and(|id| id != model::AGENT_ROOT_ID && !live_objects.contains(id))
    {
        app.sidebar.outgoing_target = None;
    }
    if app
        .sidebar
        .result_report
        .as_ref()
        .is_some_and(|report| !live_objects.contains(report.process_id.as_str()))
    {
        app.sidebar.result_report = None;
    }
    if app.sidebar.branch_draft.as_ref().is_some_and(|draft| {
        !model::is_root_id(&draft.target_id) && !live_objects.contains(draft.target_id.as_str())
    }) {
        app.sidebar.branch_draft = None;
    }
    if app
        .sidebar
        .settings_target
        .as_deref()
        .is_some_and(|id| !model::is_root_id(id) && !live_objects.contains(id))
    {
        app.sidebar.close_settings();
    }
    if app
        .sidebar
        .selected_tree
        .as_deref()
        .is_some_and(|id| !model::is_root_id(id) && !model::is_screen_id(id) && !live_objects.contains(id) && !app.sidebar.meetings.contains_key(id))
    {
        app.sidebar.select_poly();
    }
    if app.sidebar.selected_tree.is_none() {
        app.sidebar.select_poly();
    }

    if let Some(object_id) = app
        .selected_objects
        .iter()
        .find(|id| live_objects.contains(id.as_str()))
        .cloned()
    {
        app.sidebar.select_target(object_id.clone());
        app.sidebar
            .expanded
            .extend(model::ancestor_ids(&published.geometry.objects, &object_id));
    }
}

#[cfg(test)]
mod tests;
