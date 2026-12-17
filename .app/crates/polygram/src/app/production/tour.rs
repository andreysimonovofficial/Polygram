//! Запрашиваемая пользователем экскурсия по реальной карте производства.

use std::time::{Duration, Instant};

use super::{chat::production_start_actions, state::TourState};
use crate::app::PolygramApp;

const TOUR_STEP_DELAY: Duration = Duration::from_millis(1100);

impl PolygramApp {
    pub(super) fn start_production_tour(&mut self, enterprise_id: &str) {
        let mut object_ids = vec![enterprise_id.to_owned()];
        object_ids.extend(self.production.descendants(enterprise_id));
        self.production.tour = Some(TourState {
            object_ids,
            index: 0,
            next_step: Instant::now(),
            enterprise_id: enterprise_id.to_owned(),
        });
        self.append_agent_chat(
            "agent-poly",
            "Начинаю краткую экскурсию по созданному Предприятию.".to_owned(),
            "production-tour-start",
            Vec::new(),
        );
    }

    pub(super) fn tick_tour(&mut self) {
        let Some(tour) = self.production.tour.as_mut() else {
            return;
        };
        if tour.next_step > Instant::now() {
            return;
        }
        if tour.index >= tour.object_ids.len() {
            let enterprise_id = tour.enterprise_id.clone();
            self.production.tour = None;
            self.append_agent_chat(
                &enterprise_id,
                "Экскурсия завершена. Можно запускать производство.".to_owned(),
                "production-tour-finished",
                production_start_actions(&enterprise_id),
            );
            return;
        }
        let object_id = tour.object_ids[tour.index].clone();
        tour.index += 1;
        tour.next_step = Instant::now() + TOUR_STEP_DELAY;
        if let Some(object) = self
            .canvas
            .objects
            .iter()
            .find(|object| object.id == object_id)
            .cloned()
        {
            self.focus_and_select(&object_id);
            self.append_agent_chat(
                "agent-poly",
                format!("{} — {}", object.name, object.description),
                "production-tour-step",
                Vec::new(),
            );
        }
    }
}
