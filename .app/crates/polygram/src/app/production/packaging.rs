//! Локальная Упаковка: рамка и лёгкий фильтр без второго обращения к модели.

use std::path::Path;

use image::{Rgba, RgbaImage};

/// Сохраняет центр исходного изображения и добавляет презентационную рамку.
pub(super) fn package_image(source: &Path, destination: &Path) -> Result<(), String> {
    let source_image = super::decode_image(source)
        .map_err(|error| format!("Не удалось прочитать исходный кристалл: {error}"))?;
    let mut output = source_image.to_rgba8();
    let (width, height) = output.dimensions();
    if width < 4 || height < 4 {
        return Err("Для рамки нужно изображение не меньше 4×4 пикселей.".to_owned());
    }
    let border = (width.min(height) / 24).clamp(1, 48);
    let line = (border / 12).max(1);
    let shadow = (border / 2).max(1);
    let original = output.clone();
    for y in 0..height {
        for x in 0..width {
            let edge = x.min(y).min(width - 1 - x).min(height - 1 - y);
            if edge < border {
                let outer_gold = edge < line;
                let inner_gold = edge >= border - line;
                let progress = edge as f32 / border as f32;
                output.put_pixel(
                    x,
                    y,
                    if outer_gold || inner_gold {
                        if outer_gold {
                            Rgba([184, 139, 67, 255])
                        } else {
                            Rgba([226, 194, 123, 255])
                        }
                    } else {
                        let shade = (progress * 12.0) as u8;
                        Rgba([12 + shade, 10 + shade, 18 + shade, 255])
                    },
                );
            } else if edge < border + shadow {
                // Лёгкая тень только вдоль рамки; центр кристалла не меняется.
                let alpha = 0.10 * (1.0 - (edge - border) as f32 / shadow as f32);
                let pixel = original.get_pixel(x, y);
                let mut filtered = *pixel;
                for channel in filtered.0.iter_mut().take(3) {
                    *channel = (*channel as f32 * (1.0 - alpha)).round() as u8;
                }
                output.put_pixel(x, y, filtered);
            } else {
                output.put_pixel(x, y, *original.get_pixel(x, y));
            }
        }
    }
    let temporary = destination.with_extension("packing.tmp");
    RgbaImage::from(output)
        .save_with_format(&temporary, image::ImageFormat::Png)
        .map_err(|error| format!("Не удалось подготовить рамку упаковки: {error}"))?;
    std::fs::rename(&temporary, destination)
        .map_err(|error| format!("Не удалось сохранить упакованное изображение: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_preserves_center_and_writes_real_png() {
        let directory = std::env::temp_dir().join(format!(
            "polygram_packaging_{}_{}",
            std::process::id(),
            crate::app::sources::model::unique_id("packaging")
        ));
        std::fs::create_dir_all(&directory).unwrap();
        let source = directory.join("crystal.png");
        let destination = directory.join("boxed.download");
        let original = RgbaImage::from_pixel(64, 64, Rgba([32, 80, 160, 210]));
        original.save(&source).unwrap();
        package_image(&source, &destination).unwrap();

        let bytes = std::fs::read(&destination).unwrap();
        assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
        let packaged = super::super::decode_image(&destination).unwrap().to_rgba8();
        assert_eq!(packaged.dimensions(), (64, 64));
        assert_eq!(packaged.get_pixel(32, 32), &Rgba([32, 80, 160, 210]));
        assert_eq!(packaged.get_pixel(0, 0), &Rgba([184, 139, 67, 255]));
        assert_ne!(packaged.get_pixel(1, 1), &Rgba([32, 80, 160, 210]));
        std::fs::remove_dir_all(directory).unwrap();
    }
}
