//! Исполнители узлов: кто работает за Отдел или Процесс и как настроен его агент.

use super::*;

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum NodeEntityKind {
    /// Сам пользователь с вершины древа. Новые узлы получают эту роль.
    Me,
    /// Значение для узлов без записи: так прежние карты сохраняют исполнителей.
    #[default]
    Agent,
    Human,
    /// Родительский Отдел сам выполняет этот Процесс.
    Department,
}

impl NodeEntityKind {
    pub fn title(self) -> &'static str {
        match self {
            Self::Me => "Я",
            Self::Agent => "Агент",
            Self::Human => "Другой человек",
            Self::Department => "Отдел",
        }
    }

    pub fn from_code(code: &str) -> Result<Self, String> {
        match code {
            "me" => Ok(Self::Me),
            "agent" => Ok(Self::Agent),
            "human" => Ok(Self::Human),
            "department" => Ok(Self::Department),
            other => Err(format!("Неизвестный исполнитель: {other}")),
        }
    }

    /// Люди отвечают сами: сообщение им не запускает модель.
    pub fn is_person(self) -> bool {
        matches!(self, Self::Me | Self::Human)
    }

    /// Кнопка ручного ответа; у агента её нет.
    pub fn reply_label(self) -> Option<&'static str> {
        match self {
            Self::Me => Some("Ответить"),
            Self::Agent | Self::Department => None,
            Self::Human => Some("Ответ человека"),
        }
    }
}

/// Настройки конкретного узла; пустая модель означает наследование.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default)]
pub struct NodeAgentConfig {
    pub entity: NodeEntityKind,
    pub model: String,
    /// Голосовые звонки выключены; по умолчанию узел их принимает.
    pub calls_off: bool,
    /// Голос узла в звонках; пусто — ещё не звучал.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub voice: String,
    /// Связь чата с Claude Code на этом компьютере.
    #[serde(skip_serializing_if = "ClaudeLink::is_empty")]
    pub claude: ClaudeLink,
    /// Навыки из общей библиотеки, подключённые к этому узлу.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub skills: Vec<String>,
}

impl SidebarState {
    pub fn mark_secret_configured(&mut self, target_id: &str, provider: &str) {
        if let Some(messages) = self.chats.get_mut(target_id) {
            for widget in messages.iter_mut().flat_map(|message| &mut message.widgets) {
                if let ChatWidget::Secret {
                    provider: widget_provider,
                    configured,
                    ..
                } = widget
                {
                    if widget_provider == provider {
                        *configured = true;
                    }
                }
            }
        }
    }

    pub fn node_config(&self, target_id: &str) -> NodeAgentConfig {
        self.node_configs
            .get(target_id)
            .cloned()
            .unwrap_or_default()
    }

    pub fn node_entity(&self, target_id: &str) -> NodeEntityKind {
        self.node_config(target_id).entity
    }

    /// Исполнитель открытого чата; Поли — всегда агент, «Я» — всегда сам человек.
    pub fn chat_entity(&self, target: &SidebarTarget) -> NodeEntityKind {
        match target.kind {
            SidebarTargetKind::Poly => NodeEntityKind::Agent,
            SidebarTargetKind::User => NodeEntityKind::Me,
            _ => self.node_entity(&target.id),
        }
    }

    pub fn set_node_config(&mut self, target_id: &str, config: NodeAgentConfig) {
        self.node_configs.insert(target_id.to_owned(), config);
    }

    /// Новый узел исполняет пользователь, если команда не назначила другого.
    pub fn assign_new_node(&mut self, target_id: &str) {
        self.node_configs
            .entry(target_id.to_owned())
            .or_insert_with(|| NodeAgentConfig {
                entity: NodeEntityKind::Me,
                ..NodeAgentConfig::default()
            });
    }

    pub fn awaiting_human_reply(&self, target_id: &str) -> bool {
        self.awaiting_session(target_id).is_some()
    }

    pub fn begin_description_edit(&mut self, current_text: &str) {
        self.description_input = current_text.to_owned();
        self.editing_description = true;
    }

    /// Завершает черновик и возвращает текст для durable-команды Engine.
    pub fn save_description(&mut self) -> String {
        let description = self.description_input.trim().to_owned();
        self.editing_description = false;
        self.description_input.clear();
        description
    }

    pub fn agent_is_active(&self, target_id: &str) -> bool {
        self.pending_replies
            .iter()
            .any(|pending| pending.target_id == target_id)
    }
}
