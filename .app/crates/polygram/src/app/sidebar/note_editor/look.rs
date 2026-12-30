//! Вид текста заметки: шрифты и раскладка.

use super::*;

pub(super) fn font(look: Look, block: &Block, size: f32) -> FontId {
    let size = match block {
        Block::Heading(1) => size * 1.5,
        Block::Heading(2) => size * 1.28,
        Block::Heading(3) => size * 1.1,
        _ => size,
    };
    if look.code || look.math {
        style::mono(size * 0.88)
    } else if look.bold || matches!(block, Block::Heading(_)) {
        style::semibold(size)
    } else {
        style::regular(size)
    }
}

pub(super) fn format(look: Look, role: &Role, block: &Block, size: f32) -> TextFormat {
    let font_id = font(look, block, size);
    let mut color = match block {
        Block::Task(true) => style::TEXT_DIM,
        Block::Quote | Block::Code | Block::Math => style::TEXT_SECONDARY,
        _ => style::AGENT_TEXT,
    };
    if look.strike {
        color = style::TEXT_MUTED;
    }
    if look.comment || matches!(role, Role::Mark) {
        color = style::TEXT_DIM;
    }
    let mut format = TextFormat {
        line_height: Some((font_id.size * LINE_HEIGHT).round()),
        font_id,
        color,
        valign: Align::Center,
        italics: look.italic,
        ..TextFormat::default()
    };
    if look.strike {
        format.strikethrough = Stroke::new(1.0, color);
    }
    if look.mark {
        format.background = style::BORDER_HOVER;
    } else if look.code && !matches!(block, Block::Code | Block::Fence | Block::Table) {
        format.background = style::PROOF_BG;
    }
    match role {
        Role::Link(_) => {
            format.color = style::TEXT;
            format.underline = Stroke::new(1.0, style::TEXT_DIM);
        }
        Role::Mention(_) => {
            format.color = style::TEXT;
            format.font_id = style::medium(size);
            format.background = style::CHIP_BORDER;
            format.expand_bg = 3.0;
        }
        _ => {}
    }
    format
}

/// Раскладка всего текста. Знаки разметки видны только в строках `active`.
pub(super) fn layout(
    text: &str,
    lines: &[Line],
    active: Option<&Range<usize>>,
    size: f32,
    width: f32,
    picture: &dyn Fn(&str) -> Picture,
) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.wrap.max_width = width;
    job.break_on_newline = true;
    for (index, line) in lines.iter().enumerate() {
        let shown = active.is_some_and(|active| active.contains(&index));
        let mut end = format(Look::default(), &Role::Text, &line.block, size);
        for piece in &line.pieces {
            let mut format = format(piece.look, &piece.role, &line.block, size);
            let hidden = piece.role == Role::Hidden || piece.role == Role::Mark && !shown;
            if piece.role == Role::Lead {
                format.color = Color32::TRANSPARENT;
            } else if hidden {
                format.color = Color32::TRANSPARENT;
                format.background = Color32::TRANSPARENT;
                format.strikethrough = Stroke::NONE;
                format.font_id.size = HIDDEN;
                if let Block::Image(name) = &line.block {
                    if let Some((_, picture)) = picture(name) {
                        format.line_height = Some(fit(picture, width).y + 12.0);
                    } else {
                        // Картинки нет: видно, как она записана.
                        format = self::format(
                            piece.look,
                            &Role::Link(Link::File(name.clone())),
                            &line.block,
                            size,
                        );
                    }
                }
            }
            if matches!(line.block, Block::Image(_)) {
                end.line_height = format.line_height;
            }
            let mut shown = piece.range.clone();
            if date_mark(&piece.role) {
                // На месте «@» нарисован календарь.
                job.append(
                    &text[shown.start..shown.start + 1],
                    0.0,
                    TextFormat {
                        color: Color32::TRANSPARENT,
                        ..format.clone()
                    },
                );
                shown.start += 1;
            }
            job.append(&text[shown], 0.0, format);
        }
        if index + 1 < lines.len() {
            job.append("\n", 0.0, end);
        }
    }
    if job.sections.is_empty() {
        job.append(
            "",
            0.0,
            format(Look::default(), &Role::Text, &Block::Text, size),
        );
    }
    job
}

pub(super) fn date_mark(role: &Role) -> bool {
    matches!(role, Role::Mention(mark) if note_dates::is_date(mark))
}

pub(super) fn fit(size: Vec2, width: f32) -> Vec2 {
    size * (width / size.x.max(1.0))
        .min(PICTURE / size.y.max(1.0))
        .min(1.0)
}

/// Картинка из файла заметки для показа в тексте.
pub(in super::super) fn load(
    ctx: &egui::Context,
    cache: &mut super::super::state::SidebarState,
    path: Option<PathBuf>,
) -> Picture {
    let path = path?;
    let path = path.to_str()?;
    let (texture, size) = cache.image_cache.load(ctx, path, path).ok()?;
    Some((texture.id(), size))
}
