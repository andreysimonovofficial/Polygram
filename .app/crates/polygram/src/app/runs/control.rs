//! Запуск рукой, пауза и продолжение. Паузу Отдела наследуют все его Процессы.

use polygram_core::NodeKind;

use crate::app::{persistence, PolygramApp};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum RunControl {
    Start,
    Pause,
    Resume,
    PauseToggle,
}

impl PolygramApp {
    pub(crate) fn control_run(
        &mut self,
        object_id: &str,
        control: RunControl,
    ) -> Result<String, String> {
        let kind = self
            .canvas
            .objects
            .iter()
            .find(|object| object.id == object_id)
            .map(|object| object.kind);
        if !matches!(kind, Some(NodeKind::Department | NodeKind::Process)) {
            return Err("Выберите Отдел или Процесс на карте.".to_owned());
        }
        let paused = self.runs.data.paused.contains(object_id);
        let message = match control {
            RunControl::Start => self.start_by_hand(object_id, kind == Some(NodeKind::Process))?,
            RunControl::Pause | RunControl::PauseToggle if !paused => {
                if self.is_object_paused(object_id) {
                    return Err("На паузе Отдел выше: продолжить нужно его.".to_owned());
                }
                self.runs.data.paused.insert(object_id.to_owned());
                "Пауза. Сам процесс новую работу не начнёт, начатая закончится.".to_owned()
            }
            RunControl::Pause => "Уже на паузе.".to_owned(),
            RunControl::Resume | RunControl::PauseToggle => {
                self.runs.data.paused.remove(object_id);
                if self.is_object_paused(object_id) {
                    "Пауза снята, но Отдел выше ещё на паузе.".to_owned()
                } else {
                    "Работа продолжена: процесс начнёт сам, когда Запрос готов.".to_owned()
                }
            }
        };
        persistence::save_now(self);
        Ok(message)
    }

    fn start_by_hand(&mut self, object_id: &str, process: bool) -> Result<String, String> {
        if process {
            self.start_process(object_id)?;
            return Ok("Процесс начал работу.".to_owned());
        }
        let ready: Vec<String> = self
            .processes_within(object_id)
            .into_iter()
            .filter(|id| self.request_ready(id))
            .collect();
        let mut started = 0;
        let mut error = "В отделе нет процессов с готовым Запросом.".to_owned();
        for id in ready {
            match self.start_process(&id) {
                Ok(()) => started += 1,
                Err(reason) => error = reason,
            }
        }
        if started == 0 {
            Err(error)
        } else {
            Ok(format!("Начали работу процессы: {started}."))
        }
    }

    fn above(&self, object_id: &str) -> Vec<String> {
        let parent = |id: &String| {
            self.canvas
                .objects
                .iter()
                .find(|object| object.id == *id)?
                .parent
                .clone()
        };
        let own = Some(object_id.to_owned());
        std::iter::successors(own, parent)
            .take(self.canvas.objects.len() + 1)
            .collect()
    }

    pub(crate) fn processes_within(&self, object_id: &str) -> Vec<String> {
        let processes = self
            .canvas
            .objects
            .iter()
            .filter(|object| object.kind == NodeKind::Process);
        processes
            .map(|object| object.id.clone())
            .filter(|id| self.above(id).iter().any(|above| above == object_id))
            .collect()
    }

    pub(crate) fn is_object_paused(&self, object_id: &str) -> bool {
        !self.runs.data.paused.is_empty()
            && self
                .above(object_id)
                .iter()
                .any(|id| self.runs.data.paused.contains(id))
    }
}
