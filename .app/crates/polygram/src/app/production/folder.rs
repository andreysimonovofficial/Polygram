//! Выбор и сохранение корня файловых результатов Предприятия.

use std::path::PathBuf;

use crate::app::{persistence, sidebar::state::ChatWidget, PolygramApp};

impl PolygramApp {
    pub(crate) fn choose_enterprise_folder(&mut self, enterprise_id: &str) -> Result<(), String> {
        let selected = rfd::FileDialog::new()
            .set_title("Папка результатов Предприятия")
            .pick_folder();
        let Some(path) = selected else {
            return Ok(());
        };
        self.set_enterprise_folder(enterprise_id, path)
    }

    pub(crate) fn set_enterprise_folder(
        &mut self,
        enterprise_id: &str,
        path: PathBuf,
    ) -> Result<(), String> {
        let path = if path.is_absolute() {
            path
        } else {
            std::env::current_dir()
                .map_err(|error| format!("Не удалось определить рабочую папку: {error}"))?
                .join(path)
        };
        std::fs::create_dir_all(&path)
            .map_err(|error| format!("Не удалось создать выбранную папку: {error}"))?;
        self.production
            .data
            .output_roots
            .insert(enterprise_id.to_owned(), path.clone());
        self.append_agent_chat(
            enterprise_id,
            "Папка результатов настроена.".to_owned(),
            "production-folder",
            vec![ChatWidget::File {
                title: "Рабочая папка".to_owned(),
                path: path.to_string_lossy().into_owned(),
                open_label: "Показать в папке".to_owned(),
            }],
        );
        persistence::save_now(self);
        Ok(())
    }
}
