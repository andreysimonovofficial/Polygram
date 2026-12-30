//! Markdown в сообщениях чата: жирный текст, списки, заголовки и код.

use egui::{
    text::LayoutJob, Align, Color32, CursorIcon, FontId, Label, Sense, Stroke, TextFormat, Ui,
};

use super::style;

pub const TEXT_SIZE: f32 = 12.5;
const LINE_HEIGHT: f32 = 1.45;
/// Отступ одного уровня списка.
const INDENT: f32 = 14.0;

/// Куда ведёт ссылка в тексте.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Link {
    Url(String),
    File(String),
    Note(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Kind {
    Plain,
    Bold,
    Heading,
    Code,
    Link(Link),
}

#[derive(Debug, PartialEq, Eq)]
struct Line {
    /// Уровень пункта списка; `None` — обычная строка.
    bullet: Option<usize>,
    spans: Vec<(String, Kind)>,
}

/// Адрес из ссылки: `%20` и другие коды становятся буквами.
pub(super) fn decoded(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut result = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        let code = (bytes[index] == b'%')
            .then(|| text.get(index + 1..index + 3))
            .flatten();
        if let Some(byte) = code.and_then(|code| u8::from_str_radix(code, 16).ok()) {
            result.push(byte);
            index += 3;
        } else {
            result.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(result).unwrap_or_else(|_| text.to_owned())
}

fn is_url(text: &str) -> bool {
    text.starts_with("https://") || text.starts_with("http://")
}

fn is_disk_path(text: &str) -> bool {
    let mut letters = text.chars();
    letters
        .next()
        .is_some_and(|letter| letter.is_ascii_alphabetic())
        && letters.next() == Some(':')
        && matches!(letters.next(), Some('\\' | '/'))
}

fn address(text: &str) -> Link {
    let text = text.trim().trim_matches(['<', '>']);
    if is_url(text) {
        return Link::Url(text.to_owned());
    }
    let text = decoded(text);
    Link::File(text.strip_prefix("file:///").unwrap_or(&text).to_owned())
}

/// Ссылка в начале текста: подпись, цель и остаток после неё.
pub(super) fn link(rest: &str) -> Option<(String, Link, &str)> {
    let embedded = rest.starts_with('!');
    let body = rest.strip_prefix('!').unwrap_or(rest);
    if let Some(inner) = body.strip_prefix("[[") {
        let end = inner.find("]]")?;
        let target = &inner[..end];
        if target.trim().is_empty() {
            return None;
        }
        let link = if embedded {
            Link::File(target.to_owned())
        } else {
            Link::Note(target.to_owned())
        };
        return Some((
            super::notes::link_label(target).to_owned(),
            link,
            &inner[end + 2..],
        ));
    }
    if let Some(inner) = body.strip_prefix('[') {
        let middle = inner.find("](")?;
        let label = &inner[..middle];
        let target = &inner[middle + 2..];
        let end = target.find(')')?;
        if label.contains(['[', ']']) || target[..end].trim().is_empty() {
            return None;
        }
        let label = if label.trim().is_empty() {
            &target[..end]
        } else {
            label
        };
        return Some((
            label.to_owned(),
            address(&target[..end]),
            &target[end + 1..],
        ));
    }
    if embedded || !is_url(rest) {
        return None;
    }
    let end = rest
        .find(|letter: char| letter.is_whitespace() || "<>\"«»`".contains(letter))
        .unwrap_or(rest.len());
    let url = rest[..end].trim_end_matches(['.', ',', ';', ':', '!', '?', '*']);
    // Скобка в конце чаще закрывает фразу, чем адрес.
    let url = if url.contains('(') {
        url
    } else {
        url.trim_end_matches(')')
    };
    (url.len() > "https://".len()).then(|| {
        (
            url.to_owned(),
            Link::Url(url.to_owned()),
            &rest[url.len()..],
        )
    })
}

/// Знаки разметки без пары остаются обычным текстом: сообщение ничего не теряет.
fn spans(text: &str, base: Kind) -> Vec<(String, Kind)> {
    let mut result: Vec<(String, Kind)> = Vec::new();
    let mut plain = String::new();
    let mut rest = text;
    while let Some(symbol) = rest.chars().next() {
        let found = if matches!(symbol, '!' | '[' | 'h') {
            link(rest)
        } else {
            None
        };
        if let Some((label, link, after)) = found {
            if !plain.is_empty() {
                result.push((std::mem::take(&mut plain), base.clone()));
            }
            result.push((label, Kind::Link(link)));
            rest = after;
            continue;
        }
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
                result.push((std::mem::take(&mut plain), base.clone()));
            }
            let kind = if kind == Kind::Code && is_disk_path(content) {
                Kind::Link(Link::File(content.to_owned()))
            } else {
                kind
            };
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
            lines.push(Line {
                bullet: None,
                spans: vec![(source.to_owned(), Kind::Code)],
            });
            continue;
        }
        if let Some(item) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
        {
            let spaces: usize = source[..source.len() - trimmed.len()]
                .chars()
                .map(|space| if space == '\t' { 2 } else { 1 })
                .sum();
            lines.push(Line {
                bullet: Some(spaces / 2),
                spans: spans(item, Kind::Plain),
            });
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
                Some(heading) => spans(heading, Kind::Heading),
                None => spans(source, Kind::Plain),
            },
        });
    }
    lines
}

fn job(text: &str, kind: &Kind, color: Color32, size: f32) -> LayoutJob {
    let (font_id, line) = match kind {
        Kind::Plain | Kind::Link(_) => (style::regular(size), size),
        Kind::Bold => (style::semibold(size), size),
        // В заметке заголовок крупнее, в чате остаётся размером с текст.
        Kind::Heading if size > TEXT_SIZE => (style::semibold(size + 3.0), size + 3.0),
        Kind::Heading => (style::semibold(size), size),
        Kind::Code => (style::mono(size - 1.0), size),
    };
    let mut format = format(font_id, color, line);
    if matches!(kind, Kind::Link(_)) {
        format.underline = Stroke::new(1.0, style::TEXT_DIM);
        format.color = style::TEXT;
    }
    LayoutJob::single_section(text.to_owned(), format)
}

fn format(font_id: FontId, color: Color32, size: f32) -> TextFormat {
    TextFormat {
        font_id,
        color,
        line_height: Some(size * LINE_HEIGHT),
        valign: Align::Center,
        ..Default::default()
    }
}

/// Рисует строку и возвращает нажатую ссылку. Без ссылок строка остаётся одним текстом.
fn draw(ui: &mut Ui, spans: &[(String, Kind)], color: Color32, size: f32) -> Option<Link> {
    if !spans.iter().any(|(_, kind)| matches!(kind, Kind::Link(_))) {
        let mut whole = LayoutJob::default();
        for (text, kind) in spans {
            let part = job(text, kind, color, size);
            whole.append(text, 0.0, part.sections[0].format.clone());
        }
        ui.add(Label::new(whole).wrap());
        return None;
    }
    let mut clicked = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
        for (text, kind) in spans {
            let label = Label::new(job(text, kind, color, size)).wrap();
            let Kind::Link(link) = kind else {
                ui.add(label);
                continue;
            };
            let (Link::Url(target) | Link::File(target) | Link::Note(target)) = link;
            let response = ui
                .add(label.sense(Sense::click()))
                .on_hover_cursor(CursorIcon::PointingHand);
            // Подпись может скрывать другой адрес, поэтому он всегда виден при наведении.
            if response.on_hover_text(target).clicked() {
                clicked = Some(link.clone());
            }
        }
    });
    clicked
}

/// Рисует текст сообщения или заметки и возвращает нажатую ссылку. Длинные строки переносятся,
/// у пунктов списка ровный отступ. `image` рисует картинку по ссылке или отвечает, что её нет.
pub fn render(
    ui: &mut Ui,
    text: &str,
    color: Color32,
    size: f32,
    image: &mut dyn FnMut(&mut Ui, &str) -> bool,
) -> Option<Link> {
    ui.spacing_mut().item_spacing.y = 0.0;
    let mut clicked = None;
    for line in parse(text) {
        if let [(_, Kind::Link(Link::File(path)))] = line.spans.as_slice() {
            if image(ui, path) {
                continue;
            }
        }
        let pressed = match line.bullet {
            None if line.spans.is_empty() => {
                ui.add_space(size * LINE_HEIGHT);
                None
            }
            None => draw(ui, &line.spans, color, size),
            Some(level) => {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    ui.add_space(level as f32 * INDENT);
                    let left = ui.cursor().left();
                    ui.label(job("•", &Kind::Plain, color, size));
                    ui.add_space((left + INDENT - ui.cursor().left()).max(0.0));
                    draw(ui, &line.spans, color, size)
                })
                .inner
            }
        };
        clicked = clicked.or(pressed);
    }
    clicked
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
                Line {
                    bullet: None,
                    spans: vec![span("Как супервайзер узла", Kind::Bold)]
                },
                Line {
                    bullet: None,
                    spans: vec![]
                },
                Line {
                    bullet: Some(0),
                    spans: vec![span("Сейчас:", Kind::Plain)]
                },
                Line {
                    bullet: Some(1),
                    spans: vec![
                        span("В избытке:", Kind::Bold),
                        span(" «Эфиры»", Kind::Plain)
                    ],
                },
            ]
        );
    }

    #[test]
    fn unpaired_marks_and_paths_stay_as_written() {
        for text in [
            "2 ** 3 ** 4",
            "**не закрыто",
            "C:\\Users\\a_b*\\file.png",
            "-5",
            "#Процесс",
            "---",
        ] {
            assert_eq!(
                parse(text)[0],
                Line {
                    bullet: None,
                    spans: vec![span(text, Kind::Plain)]
                }
            );
        }
    }

    #[test]
    fn links_are_recognised_and_ordinary_brackets_are_not() {
        let url = |text: &str| Kind::Link(Link::Url(text.to_owned()));
        let file = |text: &str| Kind::Link(Link::File(text.to_owned()));
        let note = |text: &str| Kind::Link(Link::Note(text.to_owned()));
        for (text, wanted) in [
            (
                "см. https://a.io/x?b=1.",
                vec![
                    span("см. ", Kind::Plain),
                    span("https://a.io/x?b=1", url("https://a.io/x?b=1")),
                    span(".", Kind::Plain),
                ],
            ),
            (
                "[сайт](https://a.io)",
                vec![span("сайт", url("https://a.io"))],
            ),
            (
                "[[Папка/План.md#Цель|план]]",
                vec![span("план", note("Папка/План.md#Цель|план"))],
            ),
            ("[[План.md]]", vec![span("План", note("План.md"))]),
            ("![[a.png]]", vec![span("a.png", file("a.png"))]),
            (
                "[код](src/my%20app.rs:12)",
                vec![span("код", file("src/my app.rs:12"))],
            ),
            (
                "`C:\\a\\b.png`",
                vec![span("C:\\a\\b.png", file("C:\\a\\b.png"))],
            ),
            ("- [ ] дело", vec![span("[ ] дело", Kind::Plain)]),
            (
                "[1] и [[]] (http)",
                vec![span("[1] и [[]] (http)", Kind::Plain)],
            ),
        ] {
            assert_eq!(parse(text)[0].spans, wanted, "{text}");
        }
    }

    #[test]
    fn code_keeps_marks_inside() {
        assert_eq!(
            parse("Файл `a**b**`\n```rust\n- **x**\n```\n## Итог"),
            [
                Line {
                    bullet: None,
                    spans: vec![span("Файл ", Kind::Plain), span("a**b**", Kind::Code)]
                },
                Line {
                    bullet: None,
                    spans: vec![span("- **x**", Kind::Code)]
                },
                Line {
                    bullet: None,
                    spans: vec![span("Итог", Kind::Heading)]
                },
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
                        render(
                            ui,
                            &format!("  - **Важно:** {}", "слово ".repeat(30)),
                            style::TEXT,
                            TEXT_SIZE,
                            &mut |_, _| false,
                        );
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
