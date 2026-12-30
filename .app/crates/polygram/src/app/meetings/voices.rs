//! Голоса участников: у каждого узла свой, и в звонках он не меняется.

use crate::app::{sidebar::model::AGENT_ROOT_ID, PolygramApp};

/// Готовые голоса Gemini через один: мужской, женский. Соседей по Совещанию легче различить.
const VOICES: [(&str, &str); 29] = [
    ("Charon", "мужской, спокойный"),
    ("Kore", "женский, уверенный"),
    ("Puck", "мужской, бодрый"),
    ("Laomedeia", "женский, бодрый"),
    ("Algenib", "мужской, низкий"),
    ("Achernar", "женский, мягкий"),
    ("Orus", "мужской, твёрдый"),
    ("Leda", "женский, молодой"),
    ("Achird", "мужской, дружелюбный"),
    ("Gacrux", "женский, зрелый"),
    ("Fenrir", "мужской, энергичный"),
    ("Aoede", "женский, лёгкий"),
    ("Iapetus", "мужской, чёткий"),
    ("Erinome", "женский, чёткий"),
    ("Umbriel", "мужской, неспешный"),
    ("Zephyr", "женский, звонкий"),
    ("Sadaltager", "мужской, рассудительный"),
    ("Despina", "женский, плавный"),
    ("Schedar", "мужской, ровный"),
    ("Callirrhoe", "женский, неспешный"),
    ("Algieba", "мужской, мягкий"),
    ("Vindemiatrix", "женский, нежный"),
    ("Sadachbia", "мужской, живой"),
    ("Autonoe", "женский, светлый"),
    ("Alnilam", "мужской, строгий"),
    ("Pulcherrima", "женский, прямой"),
    ("Rasalgethi", "мужской, деловой"),
    ("Zubenelgenubi", "мужской, простой"),
    ("Enceladus", "мужской, тихий"),
];
/// Поли говорит своим голосом, у отделов и процессов его не бывает.
const POLY: (&str, &str) = ("Sulafat", "женский, тёплый");

/// Голос по имени Gemini или по описанию.
pub(crate) fn find(voice: &str) -> Option<&'static str> {
    let voice = voice.trim().to_lowercase();
    VOICES
        .iter()
        .find(|(id, title)| id.to_lowercase() == voice || *title == voice)
        .map(|(id, _)| *id)
}

pub(crate) fn list() -> String {
    VOICES
        .map(|(id, title)| format!("{id} ({title})"))
        .join(", ")
}

pub(crate) fn title(voice: &str) -> &'static str {
    VOICES
        .iter()
        .chain([&POLY])
        .find(|(id, _)| *id == voice)
        .map_or("", |(_, title)| title)
}

impl PolygramApp {
    /// Голос узла. Первый звонок закрепляет его навсегда.
    pub(crate) fn voice_of(&mut self, node: &str) -> &'static str {
        if node == AGENT_ROOT_ID {
            return POLY.0;
        }
        let mut config = self.sidebar.node_config(node);
        if let Some((id, _)) = VOICES.iter().find(|(id, _)| *id == config.voice) {
            return id;
        }
        let used = |voice: &str| {
            self.sidebar
                .node_configs
                .values()
                .filter(|config| config.voice == voice)
                .count()
        };
        let (id, _) = VOICES
            .iter()
            .min_by_key(|(id, _)| used(id))
            .unwrap_or(&VOICES[0]);
        config.voice = (*id).to_owned();
        self.sidebar.set_node_config(node, config);
        id
    }

    pub(crate) fn voice_title(&self, node: &str) -> &'static str {
        if node == AGENT_ROOT_ID {
            POLY.1
        } else {
            title(&self.sidebar.node_config(node).voice)
        }
    }
}

/// Выбор голоса в настройках Отдела и Процесса.
pub(crate) fn render_choice(ui: &mut egui::Ui, target_id: &str, voice: &mut String) -> bool {
    let before = voice.clone();
    let shown = if voice.is_empty() {
        "Подберётся при первом звонке"
    } else {
        title(voice)
    };
    let list = crate::app::controls::choice(("node_voice", target_id))
        .selected_text(shown)
        .show_ui(ui, |ui| {
            for (id, title) in VOICES {
                crate::app::controls::option(ui, voice, id.to_owned(), title);
            }
        });
    crate::app::guide::mark_response(ui, "setting:voice", &list.response);
    *voice != before
}
