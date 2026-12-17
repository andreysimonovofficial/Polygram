//! Детерминированная часть запроса и случайный цвет одной Добычи.

const MINE_PROMPT: &str = "A polished gemstone with clearly visible facets on a plain dark gray background, soft studio lighting, centered product photograph, no text.";

pub(super) fn mining_prompt() -> String {
    const COLORS: [&str; 8] = [
        "ruby red",
        "sapphire blue",
        "emerald green",
        "amethyst purple",
        "golden yellow",
        "aqua cyan",
        "rose pink",
        "obsidian black with violet reflections",
    ];
    let color = COLORS[rand::random_range(0..COLORS.len())];
    format!(
        "{}\nThe requested crystal color for this run is {color}.",
        MINE_PROMPT
    )
}
