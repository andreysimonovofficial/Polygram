//! Markdown в сообщениях чата: жирный текст, списки, заголовки и код.

use egui::{text::LayoutJob, Align, Color32, FontId, Label, TextFormat, Ui};

use super::style;

const TEXT_SIZE: f32 = 12.5;
const LINE_HEIGHT: f32 = 18.125;
/// Отступ одного уровня списка.
const INDENT: f32 = 14.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Plain,
    Bold,
    Code,
}

#[derive(Debug, PartialEq, Eq)]
struct Line {
    /// Уровень пункта списка; `None` — обычная строка.
    bullet: Option<usize>,
    spans: Vec<(String, Kind)>,
}

/// Знаки разметки без пары остаются обычным текстом: сообщение ничего не теряет.
fn spans(text: &str, base: Kind) -> Vec<(String, Kind)> {
    let mut result: Vec<(String, Kind)> = Vec::new();
    let mut plain = String::new();
    let mut rest = text;
    while let Some(symbol) = rest.chars().next() {
        let marker = match symbol {
            '*' if rest.starts_with("**") => Some(("**", Kind::Bold)),
            '`' => Some(("`", Kind::Code)),
            _ => None,
        };
        let found = marker.and_then(|(marker, kind)| {
            let inner = &rest[marker.len()..];
            let end = inner.find(marker)?;
            let content = &inner[..end];
            (!content.is_empty() && (kind == Kind::Code || content.trim() == content))
                .then(|| (content, kind, &inner[end + marker.len()..]))
        });
        if let Some((content, kind, after)) = found {
            if !plain.is_empty() {
                result.push((std::mem::take(&mut plain), base));
            }
            result.push((content.to_owned(), kind));
            rest = after;
        } else {
            plain.push(symbol);
            rest = &rest[symbol.len_utf8()..];
        }
    }
    if !plain.is_empty() {
        result.push((plain, base));
    }
    result
}

fn parse(text: &str) -> Vec<Line> {
    let mut code = false;
    let mut lines = Vec::new();
    for source in text.lines() {
        let trimmed = source.trim_start();
        if trimmed.starts_with("```") {
            code = !code;
            continue;
        }
        if code {
            lines.push(Line { bullet: None, spans: vec![(source.to_owned(), Kind::Code)] });
            continue;
        }
        if let Some(item) = trimmed.strip_prefix("- ").or_else(|| trimmed.strip_prefix("* ")) {
            let spaces: usize = source[..source.len() - trimmed.len()]
                .chars()
                .map(|space| if space == '\t' { 2 } else { 1 })
                .sum();
            lines.push(Line { bullet: Some(spaces / 2), spans: spans(item, Kind::Plain) });
            continue;
        }
        let hashes = trimmed.chars().take_while(|symbol| *symbol == '#').count();
        let heading = (1..=6)
            .contains(&hashes)
            .then(|| trimmed[hashes..].strip_prefix(' '))
            .flatten();
        lines.push(Line {
            bullet: None,
            spans: match heading {
                Some(heading) => spans(heading, Kind::Bold),
                None => spans(source, Kind::Plain),
            },
        });
    }
    lines
}

fn format(font_id: FontId, color: Color32) -> TextFormat {
    TextFormat {
        font_id,
        color,
        line_height: Some(LINE_HEIGHT),
        valign: Align::Center,
        ..Default::default()
    }
}

fn job(spans: &[(String, Kind)], color: Color32) -> LayoutJob {
    let mut job = LayoutJob::default();
    for (text, kind) in spans {
        let font = match kind {
            Kind::Plain => style::regular(TEXT_SIZE),
            Kind::Bold => style::semibold(TEXT_SIZE),
            Kind::Code => style::mono(TEXT_SIZE - 1.0),
        };
        job.append(text, 0.0, format(font, color));
    }
    job
}

/// Рисует текст сообщения; длинные строки переносятся, у пунктов списка ровный отступ.
pub fn render(ui: &mut Ui, text: &str, color: Color32) {
    ui.spacing_mut().item_spacing.y = 0.0;
    for line in parse(text) {
        let content = job(&line.spans, color);
        match line.bullet {
            None if line.spans.is_empty() => {
                ui.add_space(LINE_HEIGHT);
            }
            None => {
                ui.add(Label::new(content).wrap());
            }
            Some(level) => {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    ui.add_space(level as f32 * INDENT);
                    let left = ui.cursor().left();
                    ui.label(job(&[("•".to_owned(), Kind::Plain)], color));
                    ui.add_space((left + INDENT - ui.cursor().left()).max(0.0));
                    ui.add(Label::new(content).wrap());
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn span(text: &str, kind: Kind) -> (String, Kind) {
        (text.to_owned(), kind)
    }

    #[test]
    fn bold_and_nested_lists_lose_their_marks() {
        let lines = parse("**Как супервайзер узла**\n\n- Сейчас:\n  - **В избытке:** «Эфиры»");
        assert_eq!(
            lines,
            [
                Line { bullet: None, spans: vec![span("Как супервайзер узла", Kind::Bold)] },
                Line { bullet: None, spans: vec![] },
                Line { bullet: Some(0), spans: vec![span("Сейчас:", Kind::Plain)] },
                Line {
                    bullet: Some(1),
                    spans: vec![span("В избытке:", Kind::Bold), span(" «Эфиры»", Kind::Plain)],
                },
            ]
        );
    }

    #[test]
    fn unpaired_marks_and_paths_stay_as_written() {
        for text in ["2 ** 3 ** 4", "**не закрыто", "C:\\Users\\a_b*\\file.png", "-5", "#Процесс", "---"] {
            assert_eq!(parse(text)[0], Line { bullet: None, spans: vec![span(text, Kind::Plain)] });
        }
    }

    #[test]
    fn code_keeps_marks_inside() {
        assert_eq!(
            parse("Файл `a**b**`\n```rust\n- **x**\n```\n## Итог"),
            [
                Line { bullet: None, spans: vec![span("Файл ", Kind::Plain), span("a**b**", Kind::Code)] },
                Line { bullet: None, spans: vec![span("- **x**", Kind::Code)] },
                Line { bullet: None, spans: vec![span("Итог", Kind::Bold)] },
            ]
        );
    }

    #[test]
    fn long_items_wrap_inside_the_bubble() {
        let context = egui::Context::default();
        polygram_canvas::register_inter_fonts(&context);
        let mut used = egui::Rect::NOTHING;
        let mut output = context.run_ui(egui::RawInput::default(), |context| {
            egui::CentralPanel::default().show(context, |ui| {
                used = ui
                    .allocate_ui(egui::vec2(220.0, 400.0), |ui| {
                        render(ui, &format!("  - **Важно:** {}", "слово ".repeat(30)), style::TEXT);
                    })
                    .response
                    .rect;
            });
        });
        output.textures_delta.clear();
        assert!(used.width() <= 220.5, "{used:?}");
        assert!(used.height() > LINE_HEIGHT * 3.0, "{used:?}");
    }
}
