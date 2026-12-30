//! Содержимое файла карты: что сохраняется и как восстанавливается.

use super::*;

/// Сохраняемое положение камеры без зависимости формата от графической библиотеки.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct CameraSnapshot {
    pub offset: [f32; 2],
    pub zoom: f32,
    pub cell_size: f32,
}

impl Default for CameraSnapshot {
    fn default() -> Self {
        Self {
            offset: [0.0, 0.0],
            zoom: 1.0,
            cell_size: 16.0,
        }
    }
}

/// Последняя обычная (не полноэкранная) геометрия нативного окна.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct NativeWindowSnapshot {
    /// Левый верхний угол внешней рамки окна в логических точках.
    pub position: Option<[f32; 2]>,
    /// Внутренний размер окна в логических точках.
    pub size: [f32; 2],
    /// Было ли оконное представление развёрнуто на весь экран.
    pub maximized: bool,
}

impl Default for NativeWindowSnapshot {
    fn default() -> Self {
        Self {
            position: None,
            size: [1200.0, 800.0],
            maximized: false,
        }
    }
}

impl NativeWindowSnapshot {
    /// Отбрасывает повреждённые значения из файла рабочего пространства.
    pub fn sanitized(mut self) -> Self {
        let defaults = Self::default();
        for (index, value) in self.size.iter_mut().enumerate() {
            if !value.is_finite() || *value <= 0.0 {
                *value = defaults.size[index];
            }
        }
        if self
            .position
            .is_some_and(|position| position.iter().any(|value| !value.is_finite()))
        {
            self.position = None;
        }
        self
    }
}

pub(super) fn default_image_model() -> String {
    super::super::voice::DEFAULT_IMAGE_MODEL.to_owned()
}

pub(super) fn default_litellm_url() -> String {
    super::super::voice::DEFAULT_LITELLM_BASE_URL.to_owned()
}

/// Поля удалённого окна «Показатели». Всегда пишутся пустыми: без них прежние
/// версии Polygram не прочитают рабочий файл. Убрать, когда такие версии уйдут.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct LegacyMetricsScreen {
    pub(super) show_metrics_screen: bool,
    pub(super) metrics_target_object: Option<String>,
    pub(super) metrics_tab_chat: bool,
    pub(super) request_section_open: bool,
    pub(super) result_section_open: bool,
}

/// Видимое состояние рабочего пространства, восстанавливаемое после запуска.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ViewSnapshot {
    pub selected_objects: Vec<String>,
    pub highlighted_metric: Option<(String, Direction, String)>,
    #[serde(default)]
    pub selected_container: Option<(String, Direction)>,
    #[serde(default)]
    pub sidebar: SidebarSnapshot,
    #[serde(default)]
    pub voice_mode: VoiceMode,
    #[serde(default)]
    pub voice_text_model: String,
    #[serde(default)]
    pub department_text_model: String,
    #[serde(default)]
    pub process_text_model: String,
    #[serde(default)]
    pub voice_live_model: String,
    #[serde(default)]
    pub text_provider: ModelProvider,
    #[serde(default)]
    pub image_provider: ModelProvider,
    #[serde(default)]
    pub video_provider: ModelProvider,
    #[serde(default)]
    pub voice_provider: ModelProvider,
    #[serde(default = "default_image_model")]
    pub image_model: String,
    #[serde(default)]
    pub video_model: String,
    #[serde(default = "default_litellm_url")]
    pub litellm_base_url: String,
    /// Геометрия, к которой возвращается окно после полноэкранного режима.
    #[serde(default)]
    pub native_window: NativeWindowSnapshot,
    pub log_panel_open: bool,
    /// Старое построение линий связи. Прежнее поле `spread_lines` не читается: в нём записано
    /// «выключено» у всех, кто не открывал окно экспериментов.
    #[serde(default)]
    pub old_lines: bool,
    /// Выбранный цвет фона карты; `None` — цвет темы.
    #[serde(default)]
    pub map_background: Option<[u8; 3]>,
    #[serde(flatten)]
    pub(super) legacy_metrics_screen: LegacyMetricsScreen,
}

impl Default for ViewSnapshot {
    fn default() -> Self {
        Self {
            selected_objects: Vec::new(),
            highlighted_metric: None,
            selected_container: None,
            sidebar: SidebarSnapshot::default(),
            voice_mode: VoiceMode::default(),
            voice_text_model: String::new(),
            department_text_model: String::new(),
            process_text_model: String::new(),
            voice_live_model: String::new(),
            text_provider: ModelProvider::Gemini,
            image_provider: ModelProvider::LiteLlm,
            video_provider: ModelProvider::Gemini,
            voice_provider: ModelProvider::Gemini,
            image_model: default_image_model(),
            video_model: String::new(),
            litellm_base_url: default_litellm_url(),
            native_window: NativeWindowSnapshot::default(),
            log_panel_open: false,
            old_lines: false,
            map_background: None,
            legacy_metrics_screen: LegacyMetricsScreen::default(),
        }
    }
}

/// Полный снимок проекта: команды карты, подключения API, камера и открытые представления.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WorkspaceSnapshot {
    pub schema_version: u32,
    pub commands: Vec<Command>,
    pub sources: SourcesSnapshot,
    pub camera: CameraSnapshot,
    pub view: ViewSnapshot,
    #[serde(default)]
    pub production: RunsSnapshot,
    #[serde(default)]
    pub history: HistorySnapshot,
    /// Задачи агентам, которые ждут сервер.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub waiting: Vec<super::super::claude::Request>,
}

impl WorkspaceSnapshot {
    pub(crate) fn capture(app: &PolygramApp) -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            commands: app.engine.command_journal().to_vec(),
            sources: app.sources.snapshot(),
            camera: CameraSnapshot {
                offset: [app.canvas.camera.offset.x, app.canvas.camera.offset.y],
                zoom: app.canvas.camera.zoom,
                cell_size: app.canvas.cell_size,
            },
            production: app.runs.snapshot(),
            history: app.history.snapshot(),
            waiting: app.claude.unfinished(),
            view: ViewSnapshot {
                selected_objects: app.selected_objects.clone(),
                highlighted_metric: app.highlighted_metric.clone(),
                selected_container: app.selected_container.clone(),
                sidebar: app.sidebar.snapshot(),
                voice_mode: app.voice.mode(),
                voice_text_model: app.voice.text_model().to_owned(),
                department_text_model: app
                    .voice
                    .node_type_model(super::super::sidebar::model::SidebarTargetKind::Department)
                    .to_owned(),
                process_text_model: app
                    .voice
                    .node_type_model(super::super::sidebar::model::SidebarTargetKind::Process)
                    .to_owned(),
                voice_live_model: app.voice.live_model().to_owned(),
                text_provider: app.voice.provider(ModelCapability::Text),
                image_provider: app.voice.provider(ModelCapability::Image),
                video_provider: app.voice.provider(ModelCapability::Video),
                voice_provider: app.voice.provider(ModelCapability::Voice),
                image_model: app.voice.selected_model(ModelCapability::Image).to_owned(),
                video_model: app.voice.selected_model(ModelCapability::Video).to_owned(),
                litellm_base_url: app.voice.litellm_base_url().to_owned(),
                native_window: app.window,
                log_panel_open: app.log_panel_open,
                old_lines: app.canvas.old_lines(),
                map_background: app.canvas.background(),
                legacy_metrics_screen: LegacyMetricsScreen::default(),
            },
        }
    }

    pub(super) fn restore(self, app: &mut PolygramApp) -> Result<(), String> {
        if self.schema_version != SCHEMA_VERSION {
            return Err(format!(
                "неподдерживаемая версия рабочего пространства {}",
                self.schema_version
            ));
        }
        let (engine, migration_warnings) = Engine::from_command_journal_migrating(self.commands)
            .map_err(|(index, error)| format!("команда восстановления №{}: {error}", index + 1))?;
        for warning in migration_warnings {
            eprintln!("Миграция рабочего пространства: {warning}");
        }
        app.engine = engine;
        app.history
            .restore(self.history, app.engine.command_journal().len());
        let result_folders = app.runs.restore(self.production);
        app.sources = SourcesState::from_snapshot(self.sources);
        let zoom = if self.camera.zoom.is_finite() {
            self.camera.zoom.clamp(0.1, 10.0)
        } else {
            1.0
        };
        app.canvas.camera.zoom = zoom;
        if self.camera.offset.iter().all(|value| value.is_finite()) {
            app.canvas.camera.offset = egui::vec2(self.camera.offset[0], self.camera.offset[1]);
        }
        if self.camera.cell_size.is_finite() && self.camera.cell_size > 0.0 {
            app.canvas.cell_size = self.camera.cell_size;
        }
        app.sync_canvas_from_engine();
        let mut view = self.view;
        app.voice.set_text_model(view.voice_text_model);
        app.voice.set_node_type_model(
            super::super::sidebar::model::SidebarTargetKind::Department,
            view.department_text_model,
        );
        app.voice.set_node_type_model(
            super::super::sidebar::model::SidebarTargetKind::Process,
            view.process_text_model,
        );
        app.voice.set_live_model(view.voice_live_model);
        app.voice.set_mode(view.voice_mode);
        app.voice
            .set_provider(ModelCapability::Text, view.text_provider);
        app.voice
            .set_provider(ModelCapability::Image, view.image_provider);
        app.voice
            .set_provider(ModelCapability::Video, view.video_provider);
        app.voice
            .set_provider(ModelCapability::Voice, view.voice_provider);
        app.voice
            .select_model(ModelCapability::Image, view.image_model);
        app.voice
            .select_model(ModelCapability::Video, view.video_model);
        app.voice.set_litellm_base_url(view.litellm_base_url);
        app.window = view.native_window.sanitized();
        app.canvas.set_old_lines(view.old_lines);
        app.canvas.set_background(view.map_background);
        app.selected_objects = view
            .selected_objects
            .into_iter()
            .filter(|id| app.canvas.objects.iter().any(|object| object.id == *id))
            .collect();
        app.highlighted_metric = view.highlighted_metric;
        app.selected_container = view.selected_container.filter(|(object_id, _)| {
            app.canvas
                .objects
                .iter()
                .any(|object| &object.id == object_id)
        });
        let legacy_descriptions = std::mem::take(&mut view.sidebar.descriptions);
        let had_legacy_descriptions = !legacy_descriptions.is_empty();
        let migration_commands: Vec<Command> = legacy_descriptions
            .into_iter()
            .filter_map(|(object_id, description)| {
                let object = app
                    .canvas
                    .objects
                    .iter()
                    .find(|object| object.id == object_id)?;
                let description = description.trim().to_owned();
                if description.is_empty()
                    || !object.description.trim().is_empty()
                    || !matches!(
                        object.kind,
                        polygram_core::NodeKind::Department | polygram_core::NodeKind::Process
                    )
                {
                    return None;
                }
                Some(Command::SetObjectDescription {
                    object: object_id,
                    description,
                })
            })
            .collect();
        if !migration_commands.is_empty() {
            let result = app.engine.apply_batch(Scope::Root, migration_commands);
            app.sync_canvas_from_engine();
            result.map_err(|(index, error)| {
                format!("команда миграции описания №{}: {error}", index + 1)
            })?;
        }
        let (note_root, note_files) = (
            std::mem::take(&mut view.sidebar.note_root),
            std::mem::take(&mut view.sidebar.note_files),
        );
        let sessions_migrated = app.sidebar.restore(view.sidebar);
        let vault = Vault::new(app.persistence.backups.dir());
        app.sidebar
            .notes
            .load(&note_root, note_files, &app.persistence.path, vault);
        for (id, folder) in result_folders {
            let mut config = app.sidebar.node_config(&id);
            if config.claude.folder.is_empty() && std::path::Path::new(&folder).is_dir() {
                config.claude.folder = folder;
                app.sidebar.set_node_config(&id, config);
            }
        }
        let waiting: Vec<String> = self
            .waiting
            .iter()
            .map(|request| request.chat_session.clone())
            .collect();
        app.claude.restore_unfinished(self.waiting);
        let sessions_interrupted = app.sidebar.interrupt_running_sessions(&waiting);
        app.log_panel_open = view.log_panel_open;
        app.log_panel_was_open = view.log_panel_open;
        app.camera_seen.zoom = app.canvas.camera.zoom;
        app.camera_seen.offset = app.canvas.camera.offset;
        if had_legacy_descriptions || sessions_migrated || sessions_interrupted {
            save_now_result(app)?;
        }
        Ok(())
    }
}
