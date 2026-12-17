#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct VirtualInputState {
    pub target_x: f32,
    pub target_y: f32,
    pub curve_control_x: f32,
    pub curve_control_y: f32,
    pub mouse_x: f32,
    pub mouse_y: f32,
    pub mouse_left_pressed: bool,
    pub mouse_right_pressed: bool,
    pub mouse_middle_pressed: bool,
    pub keyboard_text: String,
    pub keyboard_keys: Vec<String>,
    pub wheel_delta: (f32, f32),
    pub draw_shape: Option<(u8, f32, f32)>,
    pub drag_target: Option<String>,
    pub drag_to: Option<(f32, f32)>,
    pub path_points: Vec<(f32, f32)>,
    pub path_index: usize,
}

impl VirtualInputState {
    pub fn default() -> Self {
        Self {
            target_x: 0.0,
            target_y: 0.0,
            curve_control_x: 0.0,
            curve_control_y: 0.0,
            mouse_x: 0.0,
            mouse_y: 0.0,
            mouse_left_pressed: false,
            mouse_right_pressed: false,
            mouse_middle_pressed: false,
            keyboard_text: String::new(),
            keyboard_keys: Vec::new(),
            wheel_delta: (0.0, 0.0),
            draw_shape: None,
            drag_target: None,
            drag_to: None,
            path_points: Vec::new(),
            path_index: 0,
        }
    }
}
