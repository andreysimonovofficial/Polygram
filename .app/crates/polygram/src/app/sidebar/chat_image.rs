//! Надёжные превью чата из байтов файла, без URI ImageLoader.

use std::{collections::BTreeMap, path::Path, time::UNIX_EPOCH};

use egui::{ColorImage, TextureHandle, TextureOptions, Vec2};

#[derive(Default)]
pub struct ImageCache {
    entries: BTreeMap<String, CachedImage>,
}

struct CachedImage {
    modified: u64,
    texture: TextureHandle,
    size: Vec2,
}

impl ImageCache {
    /// Декодирует PNG/JPEG из байтов; повторный кадр использует кэш по mtime.
    pub fn load(
        &mut self,
        context: &egui::Context,
        path: &str,
        instance_id: &str,
    ) -> Result<(TextureHandle, Vec2), String> {
        let modified = std::fs::metadata(path)
            .ok()
            .and_then(|metadata| metadata.modified().ok())
            .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
            .map(|duration| duration.as_secs())
            .unwrap_or(0);
        if let Some(cached) = self.entries.get(path) {
            if cached.modified == modified {
                return Ok((cached.texture.clone(), cached.size));
            }
        }
        let bytes = std::fs::read(path)
            .map_err(|error| format!("Не удалось прочитать изображение: {error}"))?;
        let decoded = image::load_from_memory(&bytes)
            .map_err(|error| format!("Не удалось декодировать изображение: {error}"))?;
        let rgba = decoded.to_rgba8();
        let (width, height) = rgba.dimensions();
        let size = Vec2::new(width as f32, height as f32);
        let color_image =
            ColorImage::from_rgba_unmultiplied([width as usize, height as usize], rgba.as_raw());
        let texture = context.load_texture(
            format!("chat-image:{instance_id}"),
            color_image,
            TextureOptions::LINEAR,
        );
        if self.entries.len() >= 16 {
            if let Some(oldest) = self.entries.keys().next().cloned() {
                self.entries.remove(&oldest);
            }
        }
        self.entries.insert(
            path.to_owned(),
            CachedImage {
                modified,
                texture: texture.clone(),
                size,
            },
        );
        Ok((texture, size))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn png_and_jpeg_load_from_cyrillic_paths_without_uri_loader() {
        let directory = std::env::temp_dir().join(format!(
            "polygram_chat_image_{}",
            crate::app::sources::model::unique_id("превью")
        ));
        std::fs::create_dir_all(&directory).unwrap();
        let context = egui::Context::default();
        let mut cache = ImageCache::default();
        for extension in ["png", "jpg"] {
            let path = directory.join(format!("Кристалл 100%.{extension}"));
            let image = image::RgbaImage::from_pixel(3, 2, image::Rgba([20, 40, 60, 255]));
            if extension == "jpg" {
                image::DynamicImage::ImageRgba8(image)
                    .into_rgb8()
                    .save(&path)
                    .unwrap();
            } else {
                image.save(&path).unwrap();
            }
            let (_texture, size) = cache
                .load(&context, path.to_str().unwrap(), "test")
                .expect("load image from bytes");
            assert_eq!(size, Vec2::new(3.0, 2.0));
        }
        context
            .run_ui(egui::RawInput::default(), |_context| {})
            .textures_delta
            .clear();
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn corrupt_file_returns_error_instead_of_loader_warning() {
        let path =
            std::env::temp_dir().join(format!("polygram_corrupt_image_{}.png", std::process::id()));
        std::fs::write(&path, b"not an image").unwrap();
        let context = egui::Context::default();
        let mut cache = ImageCache::default();
        let error = match cache.load(&context, path.to_str().unwrap(), "corrupt") {
            Ok(_) => panic!("corrupt image unexpectedly loaded"),
            Err(error) => error,
        };
        assert!(error.contains("декодировать"));
        let _ = std::fs::remove_file(path);
    }
}
