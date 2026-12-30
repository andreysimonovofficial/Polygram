//! Меню вставки и оформления.

use super::*;

/// Выполняет пункт меню. `true` — текст изменился.
pub(super) fn run(
    ctx: &egui::Context,
    id: Id,
    text: &mut String,
    range: Range<usize>,
    command: Command,
) -> bool {
    // Пока меню было открыто, заметку мог изменить агент.
    if !text.is_char_boundary(range.start)
        || !text.is_char_boundary(range.end)
        || range.end > text.len()
    {
        return false;
    }
    let was = text.clone();
    let new = match command {
        Command::Mention => {
            let at = note_mention::begin(text, range.end);
            at..at
        }
        Command::Wrap(marker) => note_text::toggle(text, range, marker),
        Command::Clear => note_text::clear(text, range),
        Command::Paragraph(kind) => note_text::paragraph(text, range, kind),
        Command::Insert(what) => note_text::insert(text, range, what),
        Command::Cut | Command::Copy => {
            if range.is_empty() {
                return false;
            }
            ctx.copy_text(text[range.clone()].to_owned());
            if command == Command::Cut {
                text.replace_range(range.clone(), "");
                range.start..range.start
            } else {
                range
            }
        }
        Command::Paste => {
            ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste);
            range
        }
        Command::SelectAll => 0..text.len(),
    };
    select(ctx, id, text, &new);
    *text != was
}

/// Рисует меню так же, как контекстное меню карты. Второе значение — меню пора закрыть.
pub(super) fn render_menu(ui: &Ui, id: Id, menu: &mut Menu) -> (Option<Command>, bool) {
    let theme = polygram_canvas::Theme::dark();
    let screen = ui.ctx().content_rect();
    let button = egui::TextStyle::Button.resolve(ui.style());
    let padding = crate::app::design::MENU_PADDING;
    let height = (button.size + 2.0 * padding.y) * 1.5;
    let width = |names: &mut dyn Iterator<Item = &'static str>| {
        let widest = names
            .map(|name| {
                ui.fonts_mut(|fonts| {
                    fonts
                        .layout_no_wrap(name.to_owned(), button.clone(), Color32::WHITE)
                        .size()
                        .x
                })
            })
            .fold(0.0, f32::max);
        widest + 2.0 * padding.x + 24.0
    };
    let frame = || {
        Frame::new()
            .fill(theme.menu_frame_fill)
            .stroke(Stroke::new(
                theme.menu_frame_stroke_width,
                theme.menu_frame_stroke_color,
            ))
            .corner_radius(theme.menu_frame_rounding)
            .inner_margin(theme.menu_frame_margin)
            .shadow(theme.shadow)
    };
    let margin = theme.menu_frame_margin.sum() + Vec2::splat(2.0 * theme.menu_frame_stroke_width);
    let mut picked = None;
    let main_width = width(
        &mut GROUPS
            .iter()
            .map(|group| group.0)
            .chain(PLAIN.iter().map(|item| item.0))
            .chain([MENTION]),
    ) + 20.0;
    let main_size =
        Vec2::new(main_width, height * (1 + GROUPS.len() + PLAIN.len()) as f32) + margin;
    let pos = menu.pos.min(screen.max - main_size).max(screen.min);
    let mut rows = Vec::new();
    let main = egui::Area::new(id.with("main"))
        .order(egui::Order::Foreground)
        .fixed_pos(pos)
        .constrain(false)
        .show(ui.ctx(), |ui| {
            frame().show(ui, |ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                let mention =
                    context_menu_item(ui, &theme, MENTION, Lucide::AtSign, main_width, height);
                if mention.hovered() {
                    menu.group = None;
                }
                if mention.clicked() {
                    picked = Some(Command::Mention);
                }
                for (index, (name, icon, _)) in GROUPS.iter().enumerate() {
                    let row = context_menu_item(ui, &theme, name, *icon, main_width, height);
                    ui.painter().text(
                        row.rect.right_center() - Vec2::new(padding.x, 0.0),
                        egui::Align2::RIGHT_CENTER,
                        ">",
                        button.clone(),
                        Color32::WHITE,
                    );
                    if row.hovered() || row.clicked() {
                        menu.group = Some(index);
                    }
                    rows.push(row.rect);
                }
                for (name, icon, command) in PLAIN {
                    let row = context_menu_item(ui, &theme, name, icon, main_width, height);
                    if row.hovered() {
                        menu.group = None;
                    }
                    if row.clicked() {
                        picked = Some(command);
                    }
                }
            });
        });
    let mut inside = main.response.rect;
    if let Some(group) = menu.group {
        let items = GROUPS[group].2;
        let width = width(&mut items.iter().map(|item| item.0));
        let size = Vec2::new(width, height * items.len() as f32) + margin;
        let mut pos = egui::pos2(
            inside.right(),
            rows[group].top() - f32::from(theme.menu_frame_margin.top),
        );
        if pos.x + size.x > screen.right() {
            pos.x = inside.left() - size.x;
        }
        pos.y = pos.y.min(screen.bottom() - size.y).max(screen.top());
        let sub = egui::Area::new(id.with("group"))
            .order(egui::Order::Foreground)
            .fixed_pos(pos)
            .constrain(false)
            .show(ui.ctx(), |ui| {
                frame().show(ui, |ui| {
                    ui.spacing_mut().item_spacing = Vec2::ZERO;
                    for (name, icon, command) in items {
                        if context_menu_item(ui, &theme, name, *icon, width, height).clicked() {
                            picked = Some(*command);
                        }
                    }
                });
            });
        inside = inside.union(sub.response.rect);
    }
    let away = ui.input(|input| {
        input.key_pressed(Key::Escape)
            || input.pointer.any_pressed()
                && input
                    .pointer
                    .interact_pos()
                    .is_some_and(|pos| !inside.contains(pos))
    });
    (picked, away)
}
