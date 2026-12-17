//! Проверка и атомарное сохранение PNG-доказательств.

use std::path::Path;

pub(super) fn validate_png(source: &Path, destination: &Path) -> Result<(), String> {
    let decoded = decode_image(source)
        .map_err(|error| format!("Модель вернула некорректное изображение: {error}"))?;
    let temporary = destination.with_extension("png.tmp");
    decoded
        .save_with_format(&temporary, image::ImageFormat::Png)
        .map_err(|error| format!("Не удалось закодировать PNG: {error}"))?;
    std::fs::rename(&temporary, destination)
        .map_err(|error| format!("Не удалось атомарно сохранить PNG: {error}"))
}

pub(super) fn decode_image(source: &Path) -> Result<image::DynamicImage, String> {
    image::ImageReader::open(source)
        .map_err(|error| error.to_string())?
        .with_guessed_format()
        .map_err(|error| error.to_string())?
        .decode()
        .map_err(|error| error.to_string())
}

pub(super) fn atomic_copy(source: &Path, destination: &Path) -> Result<(), String> {
    let decoded =
        decode_image(source).map_err(|error| format!("Входной PNG повреждён: {error}"))?;
    let temporary = destination.with_extension("png.tmp");
    decoded
        .save_with_format(&temporary, image::ImageFormat::Png)
        .map_err(|error| format!("Не удалось подготовить файл Склада: {error}"))?;
    std::fs::rename(&temporary, destination)
        .map_err(|error| format!("Не удалось сохранить файл Склада: {error}"))
}
