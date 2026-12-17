//! Команды запуска, паузы, одиночного цикла и ручного повтора.

use crate::app::{sidebar::state::ChatWidget, PolygramApp};

#[derive(Clone, Copy, Debug)]
pub(crate) enum ProductionControl {
    Start,
    PauseToggle,
    SingleCycle,
    Retry,
}

impl PolygramApp {
    pub(crate) fn control_production(
        &mut self,
        object_id: &str,
        control: ProductionControl,
    ) -> Result<String, String> {
        if object_id == "agent-poly" {
            return Err("Выберите Предприятие, Отдел или Процесс на карте.".to_owned());
        }
        let processes = self.production_processes(object_id);
        if processes.is_empty() {
            return Err("Для этого объекта нет исполняемого шаблона.".to_owned());
        }
        match control {
            ProductionControl::Start => {
                let missing = self.enterprise_requirements(object_id);
                if !missing.is_empty() {
                    self.append_production_notice(
                        object_id,
                        "Для запуска нужно завершить настройку.",
                        missing.clone(),
                        true,
                    );
                    return Ok(format!("Требуется: {}", missing.join(", ")));
                }
                self.production.data.paused.remove(object_id);
                self.append_agent_chat(
                    object_id,
                    "Запуск разрешён. Процессы начнут работу при удовлетворённом Запросе. Успех будет подтверждён только после сохранения файла.",
                    "production-start",
                    vec![ChatWidget::Status {
                        text: "Непрерывный режим · ASAP".to_owned(),
                    }],
                );
                Ok("Запуск разрешён; результат ожидается".to_owned())
            }
            ProductionControl::PauseToggle => {
                if self.production.data.paused.contains(object_id) {
                    self.production.data.paused.remove(object_id);
                    self.append_agent_chat(
                        object_id,
                        "Работа продолжена с сохранённого состояния.",
                        "production-resume",
                        Vec::new(),
                    );
                    Ok("Работа продолжена".to_owned())
                } else {
                    if self.is_object_paused_by_ancestor(object_id) {
                        return Err(
                            "Объект приостановлен родительским Предприятием или Отделом."
                                .to_owned(),
                        );
                    }
                    self.production.data.paused.insert(object_id.to_owned());
                    for process_id in &processes {
                        self.production.data.single_cycle.remove(process_id);
                    }
                    self.append_agent_chat(
                        object_id,
                        "Пауза. Новые шаги не запускаются; текущий запрос может завершиться. ПКМ по «Пауза» — один цикл.",
                        "production-pause",
                        Vec::new(),
                    );
                    Ok("Пауза включена".to_owned())
                }
            }
            ProductionControl::SingleCycle => {
                if !self.is_object_paused(object_id) {
                    return Err("Одиночный цикл через ПКМ доступен на паузе.".to_owned());
                }
                for process_id in &processes {
                    self.production.data.blocked.remove(process_id);
                    self.production.data.single_cycle.insert(process_id.clone());
                }
                self.append_agent_chat(
                    object_id,
                    "Разрешён один сквозной цикл. После него объект останется на паузе.",
                    "production-single-cycle",
                    Vec::new(),
                );
                Ok("Одиночный цикл разрешён".to_owned())
            }
            ProductionControl::Retry => {
                for process_id in &processes {
                    self.production.data.blocked.remove(process_id);
                    if self.is_object_paused(process_id) {
                        self.production.data.single_cycle.insert(process_id.clone());
                    }
                }
                self.append_agent_chat(
                    object_id,
                    "Повтор разрешён. Уже израсходованный ресурс не восстанавливается; будет использован новый доступный вход.",
                    "production-retry",
                    Vec::new(),
                );
                Ok("Повтор разрешён с новым расходником".to_owned())
            }
        }
    }
}
