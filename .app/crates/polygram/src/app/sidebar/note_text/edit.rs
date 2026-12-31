//! Правка текста: клавиши, списки и оформление.

use super::*;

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

pub(super) fn touched(text: &str, selection: &Selection) -> Range<usize> {
    let start = text[..selection.start].rfind('\n').map_or(0, |at| at + 1);
    let end = text[selection.end..]
        .find('\n')
        .map_or(text.len(), |at| selection.end + at);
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
    let off = source
        .split('\n')
        .filter(used)
        .all(|line| same(&lead(line).0));
    let (mut result, mut number, mut delta_first) = (Vec::new(), 0, 0_isize);
    for (index, line) in source.split('\n').enumerate() {
        if !used(&line) {
            result.push(line.to_owned());
            continue;
        }
        let (block, length) = lead(line);
        let indent = if matches!(block, Block::Bullet | Block::Task(_) | Block::Number) {
            &line[..line.len() - line.trim_start().len()]
        } else {
            ""
        };
        let body = &line[length..];
        number += 1;
        let new = if off {
            body.to_owned()
        } else {
            match kind {
                Paragraph::Bullet => format!("{indent}- {body}"),
                Paragraph::Number => format!("{indent}{number}. {body}"),
                Paragraph::Task => format!(
                    "{indent}- [{}] {body}",
                    if block == Block::Task(true) { "x" } else { " " }
                ),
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
    let move_by = |at: usize, by: isize| {
        at.saturating_add_signed(by)
            .clamp(range.start, range.start + result.len())
    };
    let (start, end) = (
        move_by(selection.start, delta_first),
        move_by(selection.end, delta),
    );
    whole(text, start)..whole(text, end.max(start))
}

/// Ближайшая граница буквы: правка не режет букву пополам.
pub(super) fn whole(text: &str, mut at: usize) -> usize {
    while !text.is_char_boundary(at) {
        at += 1;
    }
    at
}

pub(super) fn word_at(text: &str, at: usize) -> Range<usize> {
    let part = |sign: char| sign.is_alphanumeric();
    let start = text[..at]
        .char_indices()
        .rev()
        .take_while(|(_, sign)| part(*sign))
        .last()
        .map_or(at, |(index, _)| index);
    let end = text[at..]
        .char_indices()
        .find(|(_, sign)| !part(*sign))
        .map_or(text.len(), |(index, _)| at + index);
    start..end
}

/// Ставит или снимает парные знаки вокруг выделения, без выделения — вокруг слова.
pub fn toggle(text: &mut String, selection: Selection, marker: &str) -> Selection {
    let mut range = if selection.is_empty() {
        word_at(text, selection.start)
    } else {
        selection.clone()
    };
    // Пробелы по краям и несколько строк разметка Markdown не переживает.
    let picked = &text[range.clone()];
    range = range.start + (picked.len() - picked.trim_start().len())
        ..range.end - (picked.len() - picked.trim_end().len());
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
    let outside = text[..range.start].ends_with(marker)
        && text[range.end..].starts_with(marker)
        && edge(text[..range.start - size].chars().last())
        && edge(text[range.end + size..].chars().next());
    if outside {
        text.replace_range(range.end..range.end + size, "");
        text.replace_range(range.start - size..range.start, "");
        return range.start - size..range.end - size;
    }
    let body = |line: &str| lead(line).1;
    let wrapped = |line: &str| {
        let inner = &line[body(line)..];
        inner.len() > 2 * size
            && inner.starts_with(marker)
            && inner.ends_with(marker)
            && edge(inner[size..].chars().next())
    };
    let off = source
        .split('\n')
        .filter(|line| !line.trim().is_empty())
        .all(wrapped);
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
    let range = if selection.is_empty() {
        touched(text, &selection)
    } else {
        selection
    };
    let marks: Vec<Range<usize>> = parse(text)
        .into_iter()
        .filter(|line| !matches!(line.block, Block::Fence | Block::Rule | Block::Image(_)))
        .flat_map(|line| line.pieces)
        // Знаки ссылок оформлением не считаются.
        .filter(|piece| piece.role == Role::Mark && piece.look != Look::default())
        .filter(|piece| {
            piece.range.start >= range.start.saturating_sub(2) && piece.range.end <= range.end + 2
        })
        .map(|piece| piece.range)
        .collect();
    let (mut start, mut end) = (range.start, range.end);
    for mark in marks.into_iter().rev() {
        let length = mark.len();
        start -= if mark.end <= start {
            length
        } else {
            start.saturating_sub(mark.start)
        };
        end -= if mark.end <= end {
            length
        } else {
            end.saturating_sub(mark.start)
        };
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
        let number = (1..)
            .find(|number| !text.contains(&format!("[^{number}]")))
            .unwrap_or(1);
        let mark = format!("[^{number}]");
        text.insert_str(selection.end, &mark);
        let end = text.trim_end().len().max(selection.end + mark.len());
        text.truncate(end);
        text.push_str(&format!("\n\n{mark}: "));
        return text.len()..text.len();
    }
    let picked = text[selection.clone()].to_owned();
    let quoted = picked
        .split('\n')
        .map(|line| format!("> {line}"))
        .collect::<Vec<_>>()
        .join("\n");
    // `¦` — где останется курсор.
    let block = match what {
        Insert::Table => format!(
            "| Столбец 1 | Столбец 2 |\n| --- | --- |\n| {}¦ |  |",
            picked.replace('\n', " ")
        ),
        Insert::Callout => format!("> [!note] Важно\n{quoted}¦"),
        Insert::Rule => format!(
            "{picked}{}---\n¦",
            if picked.is_empty() { "" } else { "\n\n" }
        ),
        Insert::Code => format!("```\n{picked}¦\n```"),
        Insert::Math => format!("$$\n{picked}¦\n$$"),
        Insert::Footnote => unreachable!("сноска вставлена выше"),
    };
    let line = touched(text, &selection);
    let mut before = if text[line.start..selection.start].trim().is_empty() {
        ""
    } else {
        "\n"
    };
    if what == Insert::Rule
        && before.is_empty()
        && !text[..line.start].trim().is_empty()
        && !text[..line.start].ends_with("\n\n")
    {
        // Черта сразу под текстом превратила бы его в заголовок.
        before = "\n";
    } else if what == Insert::Rule && !before.is_empty() {
        before = "\n\n";
    }
    let after = if text[selection.end..line.end].trim().is_empty() {
        ""
    } else {
        "\n"
    };
    let block = format!("{before}{block}{after}");
    let cursor = selection.start + block.find('¦').unwrap_or(block.len());
    text.replace_range(selection, &block.replacen('¦', "", 1));
    cursor..cursor
}

/// Enter продолжает список и цитату, а в пустом пункте снимает его. `None` — обычный перевод строки.
pub fn enter(text: &mut String, selection: &Selection) -> Option<Selection> {
    let lines = parse(text);
    let line = &lines[line_at(&lines, selection.start)];
    if !matches!(
        line.block,
        Block::Bullet | Block::Task(_) | Block::Number | Block::Quote
    ) {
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
        Block::Task(_) => format!(
            "{}- [ ] ",
            &source[..source.len() - source.trim_start().len()]
        ),
        Block::Number => {
            let indent = &source[..source.len() - source.trim_start().len()];
            let body = &head[indent.len()..];
            let digits = body.trim_end_matches([' ', '.', ')']);
            format!(
                "{indent}{}{}",
                digits.parse::<u64>().unwrap_or(0) + 1,
                &body[digits.len()..]
            )
        }
        _ => head.to_owned(),
    };
    text.replace_range(selection.clone(), &format!("\n{next}"));
    let at = selection.start + 1 + next.len();
    Some(at..at)
}

/// Backspace в начале пункта снимает его, а после отметки удаляет её целиком.
/// Между пустой парой скобок/кавычек/обратных кавычек удаляет оба знака.
pub fn backspace(text: &mut String, selection: &Selection) -> Option<Selection> {
    if !selection.is_empty() {
        return None;
    }
    let lines = parse(text);
    let line = &lines[line_at(&lines, selection.start)];
    let range = atoms(line)
        .into_iter()
        .find(|atom| atom.end == selection.start)
        .or_else(|| {
            let length = lead(&text[line.range.clone()]).1;
            let start = line.range.start;
            (length > 0
                && selection.start == start + length
                && line.block != Block::Code
                && line.block != Block::Math)
                .then_some(start..start + length)
        })
        .or_else(|| {
            let before = text[..selection.start].chars().next_back()?;
            let after = text[selection.start..].chars().next()?;
            (closing_pair(before) == Some(after))
                .then_some(selection.start - before.len_utf8()..selection.start + after.len_utf8())
        })?;
    text.replace_range(range.clone(), "");
    Some(range.start..range.start)
}

/// Delete перед отметкой удаляет её целиком.
pub fn delete(text: &mut String, selection: &Selection) -> Option<Selection> {
    let lines = parse(text);
    let line = &lines[line_at(&lines, selection.start)];
    let atom = atoms(line)
        .into_iter()
        .find(|atom| selection.is_empty() && atom.start == selection.start)?;
    text.replace_range(atom, "");
    Some(selection.clone())
}

/// Tab и Shift+Tab двигают пункты списка.
pub fn indent(text: &mut String, selection: &Selection, back: bool) -> Option<Selection> {
    let range = touched(text, selection);
    let source = text[range.clone()].to_owned();
    if !source
        .split('\n')
        .any(|line| matches!(lead(line).0, Block::Bullet | Block::Task(_) | Block::Number))
    {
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
                (true, None) => line[line
                    .bytes()
                    .take(4)
                    .take_while(|sign| *sign == b' ')
                    .count()..]
                    .to_owned(),
            };
            if index == 0 {
                first = new.len() as isize - line.len() as isize;
            }
            new
        })
        .collect();
    let result = lines.join("\n");
    text.replace_range(range.clone(), &result);
    let start = selection
        .start
        .saturating_add_signed(first)
        .max(range.start);
    let end = selection
        .end
        .saturating_add_signed(result.len() as isize - source.len() as isize)
        .max(start);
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
    let (Block::Task(done), Some(lead)) = (&line.block, line.lead()) else {
        return;
    };
    let Some(open) = text[lead.clone()].find('[') else {
        return;
    };
    let start = lead.start + open + 1;
    let end = lead.end - "] ".len();
    text.replace_range(start..end, if *done { " " } else { "x" });
}

/// Является ли строка пунктом списка (маркированного, нумерованного или с флажком).
pub fn is_list_block(block: &Block) -> bool {
    matches!(block, Block::Bullet | Block::Number | Block::Task(_))
}

/// Закрывающий знак для автозакрытия скобок, кавычек и обратных кавычек.
pub fn closing_pair(ch: char) -> Option<char> {
    match ch {
        '(' => Some(')'),
        '[' => Some(']'),
        '{' => Some('}'),
        '"' => Some('"'),
        '\'' => Some('\''),
        '«' => Some('»'),
        '`' => Some('`'),
        _ => None,
    }
}

fn is_closing_char(ch: char) -> bool {
    matches!(ch, ')' | ']' | '}' | '"' | '\'' | '»' | '`')
}

/// Автозакрытие скобок, кавычек и `` ` ``, а также перепрыгивание через закрывающий знак.
pub fn auto_pair(text: &mut String, selection: &Selection, ch: char) -> Option<Selection> {
    if !selection.is_empty() {
        let close = closing_pair(ch)?;
        let selected = text[selection.clone()].to_owned();
        let replacement = format!("{ch}{selected}{close}");
        text.replace_range(selection.clone(), &replacement);
        let shift = ch.len_utf8();
        return Some(selection.start + shift..selection.end + shift);
    }
    let at = selection.start;
    if is_closing_char(ch) && text[at..].chars().next() == Some(ch) {
        let next = at + ch.len_utf8();
        return Some(next..next);
    }
    let close = closing_pair(ch)?;
    // Апостроф внутри слова (don't) не удваивается.
    if ch == '\'' && text[..at].chars().next_back().is_some_and(char::is_alphanumeric) {
        return None;
    }
    // Третья обратная кавычка для блока кода ``` не оборачивается в пару.
    if ch == '`' && text[..at].ends_with("``") {
        return None;
    }
    let pair = format!("{ch}{close}");
    text.insert_str(at, &pair);
    let inner = at + ch.len_utf8();
    Some(inner..inner)
}

/// Переносит пункт списка на место перед или после другой строки и перенумеровывает нумерованные списки.
pub fn move_list_line(text: &mut String, from: usize, to: usize, lower: bool) -> bool {
    let parsed = parse(text);
    let Some(source_block) = parsed.get(from).map(|line| &line.block) else {
        return false;
    };
    if !is_list_block(source_block) || to >= parsed.len() || from == to {
        return false;
    }
    let mut lines: Vec<String> = text.split('\n').map(str::to_owned).collect();
    if from >= lines.len() || to >= lines.len() {
        return false;
    }
    let mut target = to + usize::from(lower);
    if from < target {
        target -= 1;
    }
    if target == from {
        return false;
    }
    let moved = lines.remove(from);
    lines.insert(target, moved);
    renumber_lists(&mut lines);
    let updated = lines.join("\n");
    if updated == *text {
        return false;
    }
    *text = updated;
    true
}

fn number_parts(line: &str) -> Option<(String, char, String)> {
    let indent_len = line.len() - line.trim_start().len();
    let body = &line[indent_len..];
    let digits = body.bytes().take_while(u8::is_ascii_digit).count();
    if !(1..=9).contains(&digits) {
        return None;
    }
    let rest = &body[digits..];
    let sep = if rest.starts_with(". ") {
        '.'
    } else if rest.starts_with(") ") {
        ')'
    } else {
        return None;
    };
    Some((line[..indent_len].to_owned(), sep, rest[2..].to_owned()))
}

fn renumber_lists(lines: &mut [String]) {
    let mut index = 0;
    while index < lines.len() {
        let Some((indent, sep, _)) = number_parts(&lines[index]) else {
            index += 1;
            continue;
        };
        let mut number = 1_usize;
        while index < lines.len() {
            let Some((next_indent, next_sep, body)) = number_parts(&lines[index]) else {
                break;
            };
            if next_indent != indent || next_sep != sep {
                break;
            }
            lines[index] = format!("{indent}{number}{sep} {body}");
            number += 1;
            index += 1;
        }
    }
}
