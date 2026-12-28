//! Разметка заметки: разбор Markdown для живого показа и правки текста, как в Obsidian.
//!
//! Все позиции — байты исходного текста. Сам текст заметки остаётся обычным Markdown.

use std::ops::Range;

use super::markdown::{self, Link};

/// Как выглядит кусок строки.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Look {
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub mark: bool,
    pub code: bool,
    pub math: bool,
    pub comment: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Role {
    Text,
    /// Знаки разметки: видны, только пока курсор в этой строке.
    Mark,
    /// Начало пункта, галочки, цитаты: вместо знаков нарисован значок, курсор внутрь не заходит.
    Lead,
    /// Скрытые части отметки.
    Hidden,
    Link(Link),
    /// Отметка узла или показателя `[@Имя](polygram:номер)`.
    Mention(String),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Piece {
    pub range: Range<usize>,
    pub look: Look,
    pub role: Role,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Block {
    Text,
    Heading(u8),
    Bullet,
    Task(bool),
    Number,
    Quote,
    Rule,
    Fence,
    Code,
    Math,
    Table,
    /// Строка целиком — вложенная картинка.
    Image(String),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Line {
    pub range: Range<usize>,
    pub block: Block,
    pub pieces: Vec<Piece>,
}

impl Line {
    /// Конец значка в начале строки.
    pub fn lead(&self) -> Option<Range<usize>> {
        self.pieces.first().filter(|piece| piece.role == Role::Lead).map(|piece| piece.range.clone())
    }
}

pub const MENTION: &str = "polygram:";

fn escaped(sign: char) -> bool {
    sign.is_ascii_punctuation()
}

/// Конец пары для знака `marker`: байт внутри `inner`.
fn closing(inner: &str, marker: &str, code: bool) -> Option<usize> {
    let mut from = 0;
    while let Some(found) = inner[from..].find(marker).map(|at| at + from) {
        let mut at = found;
        // `**жирный *курсив***`: закрывают последние знаки ряда.
        while marker == "**" && inner[at + 1..].starts_with("**") {
            at += 1;
        }
        let single = marker == "*" && (inner[at + 1..].starts_with('*') || inner[..at].ends_with('*'));
        let blank = inner[..at].is_empty() || !code && inner[..at].ends_with(char::is_whitespace);
        let after = inner[at + marker.len()..].chars().next();
        let word = marker.starts_with('_') && after.is_some_and(char::is_alphanumeric);
        let money = marker == "$" && after.is_some_and(|sign| sign.is_ascii_digit());
        if !(single || blank || word || money || !code && inner[..at].ends_with('\\')) {
            return Some(at);
        }
        // «$5 и $6» — деньги, а не формула.
        if marker == "$" {
            return None;
        }
        from = at + marker.len();
        if single {
            from += inner[from..].len() - inner[from..].trim_start_matches('*').len();
        }
    }
    None
}

fn inline(text: &str, at: usize, look: Look, out: &mut Vec<Piece>) {
    let (mut index, mut plain) = (0, 0);
    let push = |out: &mut Vec<Piece>, range: Range<usize>, look: Look, role: Role| {
        if !range.is_empty() {
            out.push(Piece { range: at + range.start..at + range.end, look, role });
        }
    };
    let mut before = None;
    while let Some(sign) = text[index..].chars().next() {
        let rest = &text[index..];
        if sign == '\\' && rest[1..].chars().next().is_some_and(escaped) {
            push(out, plain..index, look, Role::Text);
            push(out, index..index + 1, look, Role::Mark);
            plain = index + 1;
            index += 2;
            before = Some('\\');
            continue;
        }
        if matches!(sign, '!' | '[' | 'h') {
            if let Some((label, link, after)) = markdown::link(rest) {
                push(out, plain..index, look, Role::Text);
                let length = rest.len() - after.len();
                let mention = matches!(&link, Link::File(target) if label.starts_with('@') && target.starts_with(MENTION));
                let start = rest[..length].find(&label).filter(|_| !matches!(&link, Link::Url(url) if *url == label && sign == 'h')).unwrap_or(0);
                // У `[[Имя]]` и `[подпись](адрес)` видна только подпись.
                let start = if matches!(link, Link::Note(_)) { rest[..length].rfind(&label).unwrap_or(start) } else { start };
                let (side, role) = match link {
                    Link::File(target) if mention => (Role::Hidden, Role::Mention(target[MENTION.len()..].to_owned())),
                    link => (Role::Mark, Role::Link(link)),
                };
                push(out, index..index + start, look, side.clone());
                push(out, index + start..index + start + label.len(), look, role);
                push(out, index + start + label.len()..index + length, look, side);
                index += length;
                plain = index;
                before = text[..index].chars().last();
                continue;
            }
        }
        let markers = ["**", "__", "~~", "==", "%%", "`", "$", "*", "_"];
        let found = markers.iter().find(|marker| rest.starts_with(**marker)).and_then(|marker| {
            let inner = &rest[marker.len()..];
            let code = *marker == "`";
            let blank = inner.is_empty() || !code && inner.starts_with(char::is_whitespace);
            let word = marker.starts_with('_') && before.is_some_and(char::is_alphanumeric);
            (!blank && !word).then(|| closing(inner, marker, code)).flatten().map(|end| (*marker, end))
        });
        if let Some((marker, end)) = found {
            push(out, plain..index, look, Role::Text);
            let start = index + marker.len();
            let mut inner = look;
            match marker {
                "**" | "__" => inner.bold = true,
                "~~" => inner.strike = true,
                "==" => inner.mark = true,
                "%%" => inner.comment = true,
                "`" => inner.code = true,
                "$" => inner.math = true,
                _ => inner.italic = true,
            }
            push(out, index..start, inner, Role::Mark);
            if matches!(marker, "`" | "$" | "%%") {
                push(out, start..start + end, inner, Role::Text);
            } else {
                inline(&text[start..start + end], at + start, inner, out);
            }
            push(out, start + end..start + end + marker.len(), inner, Role::Mark);
            index = start + end + marker.len();
            plain = index;
            before = marker.chars().last();
            continue;
        }
        // Ряд знаков без пары не разбирается заново с середины.
        let step = if "*_~=$`".contains(sign) { rest.len() - rest.trim_start_matches(sign).len() } else { sign.len_utf8() };
        index += step;
        before = Some(sign);
    }
    push(out, plain..text.len(), look, Role::Text);
}

/// Начало строки: вид и длина его знаков.
fn lead(line: &str) -> (Block, usize) {
    let indent = line.len() - line.trim_start().len();
    let body = &line[indent..];
    let hashes = body.bytes().take_while(|sign| *sign == b'#').count();
    if (1..=6).contains(&hashes) && body[hashes..].starts_with(' ') {
        return (Block::Heading(hashes as u8), indent + hashes + 1);
    }
    if body.starts_with(['-', '*', '+']) && body[1..].starts_with(' ') {
        let task = body[2..].strip_prefix('[').and_then(|rest| {
            let sign = rest.chars().next()?;
            rest[sign.len_utf8()..].starts_with("] ").then_some((sign != ' ', 2 + 1 + sign.len_utf8() + 2))
        });
        return match task {
            Some((done, length)) => (Block::Task(done), indent + length),
            None => (Block::Bullet, indent + 2),
        };
    }
    let digits = body.bytes().take_while(u8::is_ascii_digit).count();
    if (1..=9).contains(&digits) && (body[digits..].starts_with(". ") || body[digits..].starts_with(") ")) {
        return (Block::Number, indent + digits + 2);
    }
    if body.starts_with('>') {
        let signs = body.len() - body.trim_start_matches(['>', ' ']).len();
        return (Block::Quote, indent + signs);
    }
    (Block::Text, 0)
}

pub fn parse(text: &str) -> Vec<Line> {
    let mut lines = Vec::new();
    let (mut fence, mut math): (Option<&str>, bool) = (None, false);
    let mut start = 0;
    for source in text.split('\n') {
        let range = start..start + source.len();
        start = range.end + 1;
        let trimmed = source.trim();
        let whole = |look: Look, role: Role| if range.is_empty() { Vec::new() } else { vec![Piece { range: range.clone(), look, role }] };
        let code = Look { code: true, ..Look::default() };
        let formula = Look { math: true, ..Look::default() };
        let (block, pieces) = if let Some(open) = fence {
            if trimmed.starts_with(open) {
                fence = None;
                (Block::Fence, whole(code, Role::Mark))
            } else {
                (Block::Code, whole(code, Role::Text))
            }
        } else if trimmed == "$$" {
            math = !math;
            (Block::Fence, whole(formula, Role::Mark))
        } else if math {
            (Block::Math, whole(formula, Role::Text))
        } else if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            fence = Some(if trimmed.starts_with('`') { "```" } else { "~~~" });
            (Block::Fence, whole(code, Role::Mark))
        } else if trimmed.len() >= 3 && ["-", "*", "_"].iter().any(|sign| trimmed.replace(sign, "").is_empty()) {
            (Block::Rule, whole(Look::default(), Role::Mark))
        } else if trimmed.starts_with('|') && trimmed.len() > 1 {
            let mut pieces = Vec::new();
            inline(source, range.start, code, &mut pieces);
            (Block::Table, pieces)
        } else if let Some(name) = image(trimmed) {
            (Block::Image(name), whole(Look::default(), Role::Mark))
        } else {
            let (block, length) = lead(source);
            let role = if matches!(block, Block::Heading(_)) { Role::Mark } else { Role::Lead };
            let mut pieces = Vec::new();
            if block == Block::Number {
                pieces.push(Piece { range: range.start..range.start + length, look: Look::default(), role: Role::Text });
            } else if length > 0 {
                pieces.push(Piece { range: range.start..range.start + length, look: Look::default(), role });
            }
            inline(&source[length..], range.start + length, Look::default(), &mut pieces);
            (block, pieces)
        };
        lines.push(Line { range, block, pieces });
    }
    lines
}

/// Имя картинки, если строка — только она.
fn image(line: &str) -> Option<String> {
    if !line.starts_with('!') {
        return None;
    }
    let (_, link, after) = markdown::link(line)?;
    let Link::File(name) = link else { return None };
    let path = name.split('|').next().unwrap_or_default().to_lowercase();
    let picture = [".png", ".jpg", ".jpeg", ".webp", ".gif", ".bmp"].iter().any(|end| path.ends_with(end));
    (after.is_empty() && picture).then_some(name)
}

pub fn line_at(lines: &[Line], at: usize) -> usize {
    lines.partition_point(|line| line.range.end < at).min(lines.len().saturating_sub(1))
}

/// Курсор не остаётся внутри значков и отметок. `before` — где он стоял до нажатия.
pub fn settle(lines: &[Line], at: usize, before: usize) -> usize {
    let line = &lines[line_at(lines, at)];
    if let Some(lead) = line.lead().filter(|lead| at < lead.end) {
        // Стрелка влево с начала текста пункта ведёт в конец прошлой строки.
        return if before == lead.end && lead.start > 0 && at + 4 > before { lead.start - 1 } else { lead.end };
    }
    for atom in atoms(line) {
        if at > atom.start && at < atom.end {
            return if before >= atom.end { atom.start } else { atom.end };
        }
    }
    at
}

/// Отметки строки целиком, вместе со скрытыми знаками.
pub fn atoms(line: &Line) -> Vec<Range<usize>> {
    let found = line.pieces.windows(3).filter(|three| matches!(three[1].role, Role::Mention(_)));
    found.map(|three| three[0].range.start..three[2].range.end).collect()
}

/// Что поставить в начало абзаца.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Paragraph {
    Bullet,
    Number,
    Task,
    Heading(u8),
    Plain,
    Quote,
}

/// Результат правки: новое выделение.
pub type Selection = Range<usize>;

fn touched(text: &str, selection: &Selection) -> Range<usize> {
    let start = text[..selection.start].rfind('\n').map_or(0, |at| at + 1);
    let end = text[selection.end..].find('\n').map_or(text.len(), |at| selection.end + at);
    start..end
}

/// Меняет вид выбранных абзацев. Повторный выбор того же вида возвращает обычный текст.
pub fn paragraph(text: &mut String, selection: Selection, kind: Paragraph) -> Selection {
    let range = touched(text, &selection);
    let source = text[range.clone()].to_owned();
    let same = |block: &Block| match kind {
        Paragraph::Bullet => *block == Block::Bullet,
        Paragraph::Number => *block == Block::Number,
        Paragraph::Task => matches!(block, Block::Task(_)),
        Paragraph::Heading(level) => *block == Block::Heading(level),
        Paragraph::Quote => *block == Block::Quote,
        Paragraph::Plain => false,
    };
    let many = source.contains('\n');
    let used = |line: &&str| !many || !line.trim().is_empty();
    let off = source.split('\n').filter(used).all(|line| same(&lead(line).0));
    let (mut result, mut number, mut delta_first) = (Vec::new(), 0, 0_isize);
    for (index, line) in source.split('\n').enumerate() {
        if !used(&line) {
            result.push(line.to_owned());
            continue;
        }
        let (block, length) = lead(line);
        let indent = if matches!(block, Block::Bullet | Block::Task(_) | Block::Number) { &line[..line.len() - line.trim_start().len()] } else { "" };
        let body = &line[length..];
        number += 1;
        let new = if off {
            body.to_owned()
        } else {
            match kind {
                Paragraph::Bullet => format!("{indent}- {body}"),
                Paragraph::Number => format!("{indent}{number}. {body}"),
                Paragraph::Task => format!("{indent}- [{}] {body}", if block == Block::Task(true) { "x" } else { " " }),
                Paragraph::Heading(level) => format!("{} {body}", "#".repeat(level.into())),
                Paragraph::Quote => format!("> {body}"),
                Paragraph::Plain => body.to_owned(),
            }
        };
        if index == 0 {
            delta_first = new.len() as isize - line.len() as isize;
        }
        result.push(new);
    }
    let result = result.join("\n");
    let delta = result.len() as isize - source.len() as isize;
    text.replace_range(range.clone(), &result);
    let move_by = |at: usize, by: isize| at.saturating_add_signed(by).clamp(range.start, range.start + result.len());
    let (start, end) = (move_by(selection.start, delta_first), move_by(selection.end, delta));
    whole(text, start)..whole(text, end.max(start))
}

/// Ближайшая граница буквы: правка не режет букву пополам.
fn whole(text: &str, mut at: usize) -> usize {
    while !text.is_char_boundary(at) {
        at += 1;
    }
    at
}

fn word_at(text: &str, at: usize) -> Range<usize> {
    let part = |sign: char| sign.is_alphanumeric();
    let start = text[..at].char_indices().rev().take_while(|(_, sign)| part(*sign)).last().map_or(at, |(index, _)| index);
    let end = text[at..].char_indices().find(|(_, sign)| !part(*sign)).map_or(text.len(), |(index, _)| at + index);
    start..end
}

/// Ставит или снимает парные знаки вокруг выделения, без выделения — вокруг слова.
pub fn toggle(text: &mut String, selection: Selection, marker: &str) -> Selection {
    let mut range = if selection.is_empty() { word_at(text, selection.start) } else { selection.clone() };
    // Пробелы по краям и несколько строк разметка Markdown не переживает.
    let picked = &text[range.clone()];
    range = range.start + (picked.len() - picked.trim_start().len())..range.end - (picked.len() - picked.trim_end().len());
    if range.start > range.end {
        range = selection.start..selection.start;
    }
    if range.is_empty() {
        text.insert_str(range.start, &marker.repeat(2));
        return range.start + marker.len()..range.start + marker.len();
    }
    let source = text[range.clone()].to_owned();
    let size = marker.len();
    let edge = |sign: Option<char>| marker != "*" || sign != Some('*');
    let outside = text[..range.start].ends_with(marker) && text[range.end..].starts_with(marker)
        && edge(text[..range.start - size].chars().last()) && edge(text[range.end + size..].chars().next());
    if outside {
        text.replace_range(range.end..range.end + size, "");
        text.replace_range(range.start - size..range.start, "");
        return range.start - size..range.end - size;
    }
    let body = |line: &str| lead(line).1;
    let wrapped = |line: &str| {
        let inner = &line[body(line)..];
        inner.len() > 2 * size && inner.starts_with(marker) && inner.ends_with(marker) && edge(inner[size..].chars().next())
    };
    let off = source.split('\n').filter(|line| !line.trim().is_empty()).all(wrapped);
    let lines: Vec<String> = source
        .split('\n')
        .map(|line| {
            let (head, inner) = line.split_at(body(line));
            if inner.trim().is_empty() {
                line.to_owned()
            } else if off {
                format!("{head}{}", &inner[size..inner.len() - size])
            } else {
                format!("{head}{marker}{inner}{marker}")
            }
        })
        .collect();
    let result = lines.join("\n");
    text.replace_range(range.clone(), &result);
    if source.contains('\n') || off {
        return range.start..range.start + result.len();
    }
    let head = body(&source);
    range.start + head + size..range.start + result.len() - size
}

/// Убирает знаки оформления внутри выделения, без выделения — в строке.
pub fn clear(text: &mut String, selection: Selection) -> Selection {
    let range = if selection.is_empty() { touched(text, &selection) } else { selection };
    let marks: Vec<Range<usize>> = parse(text)
        .into_iter()
        .filter(|line| !matches!(line.block, Block::Fence | Block::Rule | Block::Image(_)))
        .flat_map(|line| line.pieces)
        // Знаки ссылок оформлением не считаются.
        .filter(|piece| piece.role == Role::Mark && piece.look != Look::default())
        .filter(|piece| piece.range.start >= range.start.saturating_sub(2) && piece.range.end <= range.end + 2)
        .map(|piece| piece.range)
        .collect();
    let (mut start, mut end) = (range.start, range.end);
    for mark in marks.into_iter().rev() {
        let length = mark.len();
        start -= if mark.end <= start { length } else { start.saturating_sub(mark.start) };
        end -= if mark.end <= end { length } else { end.saturating_sub(mark.start) };
        text.replace_range(mark, "");
    }
    start..end.max(start)
}

/// Что вставляет меню «Вставка».
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Insert {
    Footnote,
    Table,
    Callout,
    Rule,
    Code,
    Math,
}

pub fn insert(text: &mut String, selection: Selection, what: Insert) -> Selection {
    if what == Insert::Footnote {
        let number = (1..).find(|number| !text.contains(&format!("[^{number}]"))).unwrap_or(1);
        let mark = format!("[^{number}]");
        text.insert_str(selection.end, &mark);
        let end = text.trim_end().len().max(selection.end + mark.len());
        text.truncate(end);
        text.push_str(&format!("\n\n{mark}: "));
        return text.len()..text.len();
    }
    let picked = text[selection.clone()].to_owned();
    let quoted = picked.split('\n').map(|line| format!("> {line}")).collect::<Vec<_>>().join("\n");
    // `¦` — где останется курсор.
    let block = match what {
        Insert::Table => format!("| Столбец 1 | Столбец 2 |\n| --- | --- |\n| {}¦ |  |", picked.replace('\n', " ")),
        Insert::Callout => format!("> [!note] Важно\n{quoted}¦"),
        Insert::Rule => format!("{picked}{}---\n¦", if picked.is_empty() { "" } else { "\n\n" }),
        Insert::Code => format!("```\n{picked}¦\n```"),
        Insert::Math => format!("$$\n{picked}¦\n$$"),
        Insert::Footnote => unreachable!("сноска вставлена выше"),
    };
    let line = touched(text, &selection);
    let mut before = if text[line.start..selection.start].trim().is_empty() { "" } else { "\n" };
    if what == Insert::Rule && before.is_empty() && !text[..line.start].trim().is_empty() && !text[..line.start].ends_with("\n\n") {
        // Черта сразу под текстом превратила бы его в заголовок.
        before = "\n";
    } else if what == Insert::Rule && !before.is_empty() {
        before = "\n\n";
    }
    let after = if text[selection.end..line.end].trim().is_empty() { "" } else { "\n" };
    let block = format!("{before}{block}{after}");
    let cursor = selection.start + block.find('¦').unwrap_or(block.len());
    text.replace_range(selection, &block.replacen('¦', "", 1));
    cursor..cursor
}

/// Enter продолжает список и цитату, а в пустом пункте снимает его. `None` — обычный перевод строки.
pub fn enter(text: &mut String, selection: &Selection) -> Option<Selection> {
    let lines = parse(text);
    let line = &lines[line_at(&lines, selection.start)];
    if !matches!(line.block, Block::Bullet | Block::Task(_) | Block::Number | Block::Quote) {
        return None;
    }
    let source = &text[line.range.clone()];
    let length = lead(source).1;
    if selection.start < line.range.start + length {
        return None;
    }
    if source[length..].trim().is_empty() && selection.is_empty() {
        text.replace_range(line.range.clone(), "");
        return Some(line.range.start..line.range.start);
    }
    let head = &source[..length];
    let next = match line.block {
        Block::Task(_) => format!("{}- [ ] ", &source[..source.len() - source.trim_start().len()]),
        Block::Number => {
            let indent = &source[..source.len() - source.trim_start().len()];
            let body = &head[indent.len()..];
            let digits = body.trim_end_matches([' ', '.', ')']);
            format!("{indent}{}{}", digits.parse::<u64>().unwrap_or(0) + 1, &body[digits.len()..])
        }
        _ => head.to_owned(),
    };
    text.replace_range(selection.clone(), &format!("\n{next}"));
    let at = selection.start + 1 + next.len();
    Some(at..at)
}

/// Backspace в начале пункта снимает его, а после отметки удаляет её целиком.
pub fn backspace(text: &mut String, selection: &Selection) -> Option<Selection> {
    if !selection.is_empty() {
        return None;
    }
    let lines = parse(text);
    let line = &lines[line_at(&lines, selection.start)];
    let range = atoms(line).into_iter().find(|atom| atom.end == selection.start).or_else(|| {
        let length = lead(&text[line.range.clone()]).1;
        let start = line.range.start;
        (length > 0 && selection.start == start + length && line.block != Block::Code && line.block != Block::Math).then_some(start..start + length)
    })?;
    text.replace_range(range.clone(), "");
    Some(range.start..range.start)
}

/// Delete перед отметкой удаляет её целиком.
pub fn delete(text: &mut String, selection: &Selection) -> Option<Selection> {
    let lines = parse(text);
    let line = &lines[line_at(&lines, selection.start)];
    let atom = atoms(line).into_iter().find(|atom| selection.is_empty() && atom.start == selection.start)?;
    text.replace_range(atom, "");
    Some(selection.clone())
}

/// Tab и Shift+Tab двигают пункты списка.
pub fn indent(text: &mut String, selection: &Selection, back: bool) -> Option<Selection> {
    let range = touched(text, selection);
    let source = text[range.clone()].to_owned();
    if !source.split('\n').any(|line| matches!(lead(line).0, Block::Bullet | Block::Task(_) | Block::Number)) {
        return None;
    }
    let mut first = 0_isize;
    let lines: Vec<String> = source
        .split('\n')
        .enumerate()
        .map(|(index, line)| {
            let new = match (back, line.strip_prefix('\t')) {
                (false, _) => format!("\t{line}"),
                (true, Some(rest)) => rest.to_owned(),
                (true, None) => line[line.bytes().take(4).take_while(|sign| *sign == b' ').count()..].to_owned(),
            };
            if index == 0 {
                first = new.len() as isize - line.len() as isize;
            }
            new
        })
        .collect();
    let result = lines.join("\n");
    text.replace_range(range.clone(), &result);
    let start = selection.start.saturating_add_signed(first).max(range.start);
    let end = selection.end.saturating_add_signed(result.len() as isize - source.len() as isize).max(start);
    Some(start..end)
}

/// `[] ` и `[ ] ` в начале строки становятся задачей.
pub fn typed(text: &mut String, at: usize) -> Option<usize> {
    let start = text[..at].rfind('\n').map_or(0, |found| found + 1);
    let head = text[start..at].trim_start();
    if head != "[] " && head != "[ ] " {
        return None;
    }
    let from = at - head.len();
    text.replace_range(from..at, "- [ ] ");
    Some(from + "- [ ] ".len())
}

/// Ставит или снимает галочку задачи.
pub fn check(text: &mut String, line: &Line) {
    let (Block::Task(done), Some(lead)) = (&line.block, line.lead()) else { return };
    let Some(open) = text[lead.clone()].find('[') else { return };
    let start = lead.start + open + 1;
    let end = lead.end - "] ".len();
    text.replace_range(start..end, if *done { " " } else { "x" });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Видимый текст строки без знаков разметки.
    fn shown(text: &str) -> Vec<(String, Block)> {
        let lines = parse(text);
        lines
            .iter()
            .map(|line| {
                // Куски строки покрывают её целиком и не пересекаются.
                let mut at = line.range.start;
                for piece in &line.pieces {
                    assert_eq!(piece.range.start, at, "{line:?}");
                    at = piece.range.end;
                }
                assert_eq!(at, line.range.end, "{line:?}");
                let visible = line.pieces.iter().filter(|piece| !matches!(piece.role, Role::Mark | Role::Lead | Role::Hidden));
                (visible.map(|piece| &text[piece.range.clone()]).collect(), line.block.clone())
            })
            .collect()
    }

    #[test]
    fn markdown_is_shown_while_typing() {
        let text = "## Цель\n- пункт\n- [x] сделано\n3. третий\n> цитата\n---\n```rust\nlet **a** = 1;\n```\n| а | б |\n![[схема.png|300]]\nпросто #тег";
        let blocks = [
            ("Цель", Block::Heading(2)), ("пункт", Block::Bullet), ("сделано", Block::Task(true)), ("3. третий", Block::Number),
            ("цитата", Block::Quote), ("", Block::Rule), ("", Block::Fence), ("let **a** = 1;", Block::Code), ("", Block::Fence),
            ("| а | б |", Block::Table), ("", Block::Image("схема.png|300".to_owned())), ("просто #тег", Block::Text),
        ];
        let expected: Vec<_> = blocks.into_iter().map(|(text, block)| (text.to_owned(), block)).collect();
        assert_eq!(shown(text), expected);
        assert_eq!(shown("## ")[0].1, Block::Heading(2));
        assert_eq!(shown("##")[0].1, Block::Text);
        assert_eq!(shown("")[0].1, Block::Text);
    }

    #[test]
    fn inline_marks_nest_and_unpaired_stay() {
        let text = "**жирный *оба***, ~~нет~~ ==да== `*код*` \\*звезда\\* 2 * 3 * 4 snake_case_name $5 и $6 $x^2$ %%тихо%%";
        assert_eq!(shown(text)[0].0, "жирный оба, нет да *код* *звезда* 2 * 3 * 4 snake_case_name $5 и $6 x^2 тихо");
        let line = &parse(text)[0];
        let look = |part: &str| line.pieces.iter().find(|piece| &text[piece.range.clone()] == part).unwrap().look;
        assert!(look("оба").bold && look("оба").italic && !look("жирный ").italic);
        assert!(look("да").mark && look("*код*").code && look("x^2").math && look("тихо").comment);
        assert_eq!(shown("**нет пары")[0].0, "**нет пары");
        assert_eq!(shown("***")[0].1, Block::Rule);
        assert_eq!(shown("[[Папка/План#x|наш план]], [сайт](https://a.b/c) https://a.b/c, [[План]]")[0].0, "наш план, сайт https://a.b/c, План");
    }

    #[test]
    fn mention_is_one_piece() {
        let mut text = "Спросить [@Маркетинг](polygram:370) завтра".to_owned();
        assert_eq!(shown(&text)[0].0, "Спросить @Маркетинг завтра");
        let lines = parse(&text);
        assert!(lines[0].pieces.iter().any(|piece| piece.role == Role::Mention("370".to_owned())));
        let atom = atoms(&lines[0])[0].clone();
        assert_eq!(settle(&lines, atom.start + 1, atom.start), atom.end);
        assert_eq!(settle(&lines, atom.end - 1, atom.end), atom.start);
        assert_eq!(backspace(&mut text.clone(), &(atom.end..atom.end)), Some(atom.start..atom.start));
        assert_eq!(delete(&mut text, &(atom.start..atom.start)), Some(atom.start..atom.start));
        assert_eq!(text, "Спросить  завтра");
    }

    /// `|` — курсор или края выделения.
    fn at(marked: &str) -> (String, Selection) {
        let start = marked.find('|').unwrap();
        let text = marked.replacen('|', "", 1);
        let end = text.find('|').unwrap_or(start);
        (text.replacen('|', "", 1), start..end)
    }

    fn done((mut text, selection): (String, Selection), edit: impl Fn(&mut String, Selection) -> Selection) -> String {
        let new = edit(&mut text, selection);
        if !new.is_empty() {
            text.insert(new.end, '|');
        }
        text.insert(new.start, '|');
        text
    }

    #[test]
    fn enter_and_backspace_follow_lists() {
        let enter = |marked: &str| done(at(marked), |text, selection| enter(text, &selection).unwrap());
        assert_eq!(enter("- раз|"), "- раз\n- |");
        assert_eq!(enter("\t- [x] ра|з"), "\t- [x] ра\n\t- [ ] |з");
        assert_eq!(enter("9. раз|"), "9. раз\n10. |");
        assert_eq!(enter("> раз|"), "> раз\n> |");
        assert_eq!(enter("- раз\n- |"), "- раз\n|");
        assert_eq!(super::enter(&mut "раз".to_owned(), &(6..6)), None);
        let back = |marked: &str| done(at(marked), |text, selection| backspace(text, &selection).unwrap());
        assert_eq!(back("# |Имя"), "|Имя");
        assert_eq!(back("а\n- [ ] |б"), "а\n|б");
        assert_eq!(backspace(&mut "- аб".to_owned(), &(4..4)), None);
        let mut text = "[ ] ".to_owned();
        assert_eq!((typed(&mut text, 4), text.as_str()), (Some(6), "- [ ] "));
        let tab = |marked: &str, back| done(at(marked), |text, selection| indent(text, &selection, back).unwrap());
        assert_eq!(tab("- а|", false), "\t- а|");
        assert_eq!(tab("\t- а|", true), "- а|");
    }

    #[test]
    fn menu_edits_keep_the_selection() {
        let bold = |marked: &str| done(at(marked), |text, selection| toggle(text, selection, "**"));
        assert_eq!(bold("Наш |план| тут"), "Наш **|план|** тут");
        assert_eq!(bold("Наш **|план|** тут"), "Наш |план| тут");
        assert_eq!(bold("Наш пл|ан"), "Наш **|план|**");
        assert_eq!(bold("|- раз\n- два|"), "|- **раз**\n- **два**|");
        assert_eq!(bold("|- **раз**\n- **два**|"), "|- раз\n- два|");
        assert_eq!(bold("а | б"), "а **|** б");
        assert_eq!(done(at("**|план|**"), |text, selection| toggle(text, selection, "*")), "***|план|***");
        let kind = |marked: &str, kind| done(at(marked), |text, selection| paragraph(text, selection, kind));
        assert_eq!(kind("пла|н", Paragraph::Heading(2)), "## пла|н");
        assert_eq!(kind("## пла|н", Paragraph::Heading(2)), "пла|н");
        assert_eq!(kind("## пла|н", Paragraph::Task), "- [ ] пла|н");
        assert_eq!(kind("|раз\n\nдва|", Paragraph::Number), "1. |раз\n\n2. два|");
        assert_eq!(kind("- [x] |раз", Paragraph::Plain), "|раз");
        assert_eq!(done(at("**ра|з** и `два`"), clear), "|раз и два|");
        assert_eq!(done(at("|см. [[План]] **а**|"), clear), "|см. [[План]] а|");
    }

    #[test]
    fn inserts_stay_valid_markdown() {
        let put = |marked: &str, what| done(at(marked), |text, selection| insert(text, selection, what));
        assert_eq!(put("слово|\nдальше", Insert::Footnote), "слово[^1]\nдальше\n\n[^1]: |");
        assert_eq!(put("текст|", Insert::Rule), "текст\n\n---\n|");
        assert_eq!(put("текст\n|", Insert::Rule), "текст\n\n---\n|");
        assert_eq!(put("|а = 1|", Insert::Code), "```\nа = 1|\n```");
        assert_eq!(put("|а\nб|", Insert::Callout), "> [!note] Важно\n> а\n> б|");
        assert_eq!(shown(&put("|", Insert::Table).replace("|  |", "| б |"))[0].1, Block::Table);
        let mut text = "- [ ] раз".to_owned();
        let line = parse(&text)[0].clone();
        check(&mut text, &line);
        assert_eq!(text, "- [x] раз");
    }
}
