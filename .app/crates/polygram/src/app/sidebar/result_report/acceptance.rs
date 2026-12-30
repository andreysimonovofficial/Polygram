//! Приём результата: проверить, принять или вернуть.

use super::*;

impl PolygramApp {
    /// Превращает сообщение в карточку. Если есть чем подтвердить и кому принять, она принята сразу.
    pub(in super::super) fn apply_result_report(
        &mut self,
        report: &ResultReport,
        by: Option<&str>,
        marker: Marker,
    ) -> Result<Outcome, String> {
        let (process_id, index) = (report.process_id.as_str(), report.message_index);
        let metrics = self.result_metrics(process_id);
        let lines = card_lines(&changes(&metrics, report)?);
        let message = self
            .result_message(process_id, index)
            .cloned()
            .ok_or("Сообщение не найдено")?;
        let known = message.result.as_ref().map(|card| card.state());
        if known == Some(CardState::Accepted) && marker != Marker::Person {
            return Err(
                "Этот ответ уже принят результатом. Второй раз он не засчитывается".to_owned(),
            );
        }
        let basis = self.evidence(process_id, &message);
        if basis.is_none() && marker == Marker::Supervisor {
            return Err(NO_EVIDENCE.to_owned());
        }
        // Новая отметка той же работы заменяет прежнюю, иначе числа прибавились бы дважды.
        if message.session_id.is_some() {
            for other in self
                .sidebar
                .chats
                .get_mut(process_id)
                .into_iter()
                .flatten()
                .filter(|other| other.session_id == message.session_id)
            {
                if other.result.as_ref().is_some_and(|card| {
                    matches!(card.state(), CardState::NoProof | CardState::Waiting)
                }) {
                    other.result = None;
                }
            }
        }
        let card = ResultCard {
            by: by.unwrap_or_default().to_owned(),
            at: now_label(),
            rank: marker as u8,
            values: report.values.clone(),
            lines,
            basis: basis.clone().unwrap_or_default(),
            ..ResultCard::default()
        };
        if let Some(message) = self.result_message(process_id, index) {
            message.result = Some(Box::new(card));
        }
        self.decide_result(process_id, index)
    }

    /// Человек свою отметку уже принял, работу агента принимает автопилот, а без него она ждёт человека.
    pub(super) fn decide_result(
        &mut self,
        process_id: &str,
        index: usize,
    ) -> Result<Outcome, String> {
        let card = self
            .result_message(process_id, index)
            .and_then(|message| message.result.clone())
            .ok_or("Результат не найден")?;
        if card.basis.is_empty() {
            persistence::save_now_result(self)?;
            return Ok(Outcome::NoProof);
        }
        let acceptor = if card.rank == Marker::Person as u8 {
            Some(self.user_shown())
        } else {
            self.accepts_alone(process_id)
        };
        if let Some(acceptor) = acceptor {
            return self
                .accept_result(process_id, index, &acceptor)
                .map(|()| Outcome::Accepted);
        }
        self.note(
            &card.by,
            "Результат сдан и ждёт приёма".to_owned(),
            process_id,
            &card.basis,
        );
        persistence::save_now_result(self)?;
        Ok(Outcome::Waiting)
    }

    /// Файл, а без него ссылка: доказательство видно в сообщении и доходит до следующего Процесса.
    pub(crate) fn attach_proof(
        &mut self,
        process_id: &str,
        index: usize,
        proof: Proof,
    ) -> Result<(), String> {
        let message = self
            .result_message(process_id, index)
            .filter(|message| message.result.is_some())
            .ok_or("Результат не найден")?;
        match proof {
            Proof::File(path) => message
                .widgets
                .push(crate::app::chat_actions::attachment(&path)),
            Proof::Link(link) => message.text.push_str(&format!("\n\nПриложено: {link}")),
        }
        let message = message.clone();
        let basis = self.evidence(process_id, &message).ok_or(NO_EVIDENCE)?;
        if let Some(card) = self
            .result_message(process_id, index)
            .and_then(|message| message.result.as_mut())
        {
            card.basis = basis;
        }
        self.decide_result(process_id, index).map(|_| ())
    }

    /// Работа уходит обратно: замечание человек пишет в том же чате.
    pub(crate) fn return_result(&mut self, process_id: &str, index: usize) -> Result<(), String> {
        let message = self
            .result_message(process_id, index)
            .ok_or("Результат не найден")?;
        let session_id = message.session_id.clone();
        let card = message
            .result
            .as_mut()
            .filter(|card| card.state() == CardState::Waiting)
            .ok_or("Этот результат уже не ждёт приёма")?;
        card.returned = true;
        self.note_user("Результат возвращён с замечанием".to_owned(), process_id);
        if let Some(session_id) = session_id {
            self.open_session(&super::super::sessions::SessionLink {
                target_id: process_id.to_owned(),
                session_id,
            });
        }
        self.sidebar.focus_composer = true;
        Ok(())
    }

    /// Включённый автопилот принимает и то, что уже ждало.
    pub(crate) fn accept_waiting(&mut self) {
        let waiting: Vec<(String, usize)> = self
            .sidebar
            .chats
            .keys()
            .flat_map(|id| {
                let cards = self
                    .sidebar
                    .open_cards(id)
                    .filter(|(_, _, card)| card.state() == CardState::Waiting);
                cards
                    .map(|(index, _, _)| (id.clone(), index))
                    .collect::<Vec<_>>()
            })
            .collect();
        for (process_id, index) in waiting {
            if let Some(acceptor) = self.accepts_alone(&process_id) {
                if let Err(error) = self.accept_result(&process_id, index, &acceptor) {
                    eprintln!("Автопилот не принял результат {process_id}: {error}");
                }
            }
        }
    }

    /// Меняет факты и показывает результат процессам-потребителям.
    pub(crate) fn accept_result(
        &mut self,
        process_id: &str,
        index: usize,
        acceptor: &str,
    ) -> Result<(), String> {
        let message = self
            .result_message(process_id, index)
            .cloned()
            .ok_or("Сообщение не найдено")?;
        let Some(card) = message
            .result
            .clone()
            .filter(|card| card.state() == CardState::Waiting)
        else {
            return Err("Этот результат уже не ждёт приёма".to_owned());
        };
        let report = &ResultReport {
            process_id: process_id.to_owned(),
            message_index: index,
            values: card.values.clone(),
            error: None,
        };
        let metrics = self.result_metrics(process_id);
        // Пока карточка ждала, число могло измениться: оно прибавляется к нынешнему.
        let changes = changes(&metrics, report)?;
        let lines = card_lines(&changes);
        let marked_by_person = card.by.is_empty();
        let evidence = &card.basis;
        let hierarchy = self.engine.hierarchy();
        let mut statuses = Vec::new();
        if !marked_by_person || changes.is_empty() {
            let who = if marked_by_person {
                "Отмечено результатом".to_owned()
            } else {
                format!("Отмечено результатом: сдал {}, принял {acceptor}", card.by)
            };
            statuses.push(ChatWidget::Status {
                text: format!("{who} · доказательство: {evidence}"),
            });
        }
        // Потребитель видит только связанные с ним показатели.
        let mut consumers: BTreeMap<String, Vec<ChatWidget>> = BTreeMap::new();
        let mut commands = Vec::new();
        for (metric, fact) in changes {
            let status = ChatWidget::Status {
                text: format!(
                    "Результат · {}: {} → {}",
                    metric.title,
                    metric.shown(&metric.fact),
                    metric.shown(&fact)
                ),
            };
            let linked: BTreeSet<String> = hierarchy
                .live_edges()
                .map(|edge| hierarchy.edge(edge))
                .filter(|edge| edge.from == metric.ix)
                .map(|edge| entry_owner(hierarchy, edge.to))
                .filter(|id| *id != report.process_id)
                .collect();
            for consumer in linked {
                consumers.entry(consumer).or_default().push(status.clone());
            }
            statuses.push(status);
            commands.push(Command::SetValue {
                object: report.process_id.clone(),
                entry: metric.id.clone(),
                value: fact,
            });
        }
        self.record_user();
        let applied = self.engine.apply_batch(Scope::Root, commands);
        self.sync_canvas_from_engine();
        let user = self.user_shown();
        self.record(if marked_by_person { &user } else { &card.by }, evidence);
        applied.map_err(|(_, error)| error.to_string())?;
        self.note(
            acceptor,
            "Результат принят".to_owned(),
            &report.process_id,
            evidence,
        );

        if let Some(message) = self
            .sidebar
            .chats
            .get_mut(&report.process_id)
            .and_then(|messages| messages.get_mut(report.message_index))
        {
            message.widgets.extend(statuses);
            if let Some(card) = &mut message.result {
                (card.lines, card.accepted_by, card.accepted_at) =
                    (lines, acceptor.to_owned(), now_label());
            }
        }
        let source_name = self
            .canvas
            .objects
            .iter()
            .find(|object| object.id == report.process_id)
            .map_or_else(|| report.process_id.clone(), |object| object.name.clone());
        let shared = transferable_widgets(message.widgets);
        for (consumer, statuses) in consumers {
            let widgets = [shared.clone(), statuses].concat();
            // Отчёт только показывается: ответ потребителя он не запускает.
            self.sidebar.append_report(
                &consumer,
                &report.process_id,
                &source_name,
                &message.text,
                &widgets,
            );
        }
        persistence::save_now_result(self)
    }
}

/// Сначала проверяются все строки: при ошибке в одной не меняется ни одна.
pub(super) fn changes<'a>(
    metrics: &'a [ResultMetric],
    report: &ResultReport,
) -> Result<Vec<(&'a ResultMetric, MetricValue)>, String> {
    let mut changes = Vec::new();
    for metric in metrics {
        if let Some(input) = report.values.get(&metric.id) {
            if !input.trim().is_empty() {
                changes.push((metric, metric.next_fact(input)?));
            }
        }
    }
    if changes.is_empty() && !metrics.is_empty() {
        return Err("Введите хотя бы одно значение".to_owned());
    }
    Ok(changes)
}

pub(super) fn card_lines(changes: &[(&ResultMetric, MetricValue)]) -> Vec<CardLine> {
    let line = |(metric, fact): &(&ResultMetric, MetricValue)| CardLine {
        title: metric.title.clone(),
        was: metric.shown(&metric.fact),
        now: metric.shown(fact),
        // Ноль получается, когда никто ничего не запросил: «5 из 0» ничего не говорит.
        goal: if metric.goal.is_null() || metric.goal.as_f64() == Some(0.0) {
            String::new()
        } else {
            metric.shown(&metric.goal)
        },
    };
    changes.iter().map(line).collect()
}

impl super::super::SidebarState {
    pub(super) fn append_report(
        &mut self,
        target_id: &str,
        source_id: &str,
        source_name: &str,
        text: &str,
        widgets: &[ChatWidget],
    ) {
        let event_id = unique_id(&format!("result-{source_id}-{target_id}"));
        self.append_routed_message_once(
            target_id,
            source_id,
            source_name,
            text.to_owned(),
            event_id.clone(),
            widgets.to_vec(),
            0,
        );
        if let Some(session_id) = self.session_of_event(target_id, &event_id) {
            self.finish_session(target_id, &session_id, SessionStatus::Done);
        }
    }
}
