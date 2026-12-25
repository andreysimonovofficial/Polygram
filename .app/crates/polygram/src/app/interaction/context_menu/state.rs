#[derive(Default)]
pub(super) struct MenuActions {
    pub close: bool,
    pub create_department: bool,
    pub create_process: bool,
    pub create_process_in_department: bool,
    pub create_department_in_department: bool,
    pub rename: bool,
    pub open_cover_modal: bool,
    pub delete_objects: bool,
    pub open_search: bool,
    pub submenu_create_process: bool,
    pub submenu_create_department: bool,
    pub submenu_settings_log: bool,
    pub submenu_settings_sources: bool,
    pub submenu_settings_backups: bool,
    pub submenu_settings_updates: bool,
    pub submenu_settings_experiments: bool,
    pub submenu_settings_claude: bool,
    pub change_fullscreen: Option<bool>,
    pub exit_application: bool,
    pub restart_application: bool,
    pub add_metric_request: bool,
    pub add_metric_result: bool,
}

pub(super) struct MainMenuOutput {
    pub item_rects: Vec<egui::Rect>,
    pub need_clamp: bool,
    pub clamped_pos: egui::Pos2,
    pub max_width: f32,
    pub hover_pos: Option<egui::Pos2>,
}
