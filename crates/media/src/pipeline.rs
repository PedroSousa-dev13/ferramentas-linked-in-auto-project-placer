use std::path::Path;

use domain::{CapturedImage, DomainError};
use image::ImageFormat;
use sha2::{Digest, Sha256};

/// Reencodeia para PNG, o que remove EXIF/metadados, e limita a dimensão maior a 1600 px.
pub fn process_image(input: &Path, data_dir: &Path) -> Result<CapturedImage, DomainError> {
    let raw = std::fs::read(input).map_err(|e| DomainError::Storage(e.to_string()))?;
    if raw.is_empty() {
        return Err(DomainError::Storage("imagem vazia".into()));
    }
    let hash: String = Sha256::digest(&raw)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();

    let mut image = image::open(input).map_err(|e| DomainError::Storage(e.to_string()))?;
    if image.width() > 1600 || image.height() > 1600 {
        image = image.thumbnail(1600, 1600);
    }

    let media_dir = data_dir.join("media");
    std::fs::create_dir_all(&media_dir).map_err(|e| DomainError::Storage(e.to_string()))?;
    let stored = media_dir.join(format!("{hash}.png"));
    if !stored.exists() {
        image
            .save_with_format(&stored, ImageFormat::Png)
            .map_err(|e| DomainError::Storage(e.to_string()))?;
    }

    let bytes = std::fs::metadata(&stored)
        .map_err(|e| DomainError::Storage(e.to_string()))?
        .len();
    Ok(CapturedImage {
        stored_path: stored.to_string_lossy().into_owned(),
        sha256: hash,
        width: image.width(),
        height: image.height(),
        bytes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn processa_png_e_remove_metadados() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("original.png");
        let image::DynamicImage::ImageRgba8(canvas) = image::DynamicImage::new_rgba8(20, 10) else {
            unreachable!()
        };
        image::DynamicImage::ImageRgba8(canvas)
            .save_with_format(&source, ImageFormat::Png)
            .unwrap();

        let out = process_image(&source, dir.path()).unwrap();
        assert_eq!(out.width, 20);
        assert_eq!(out.height, 10);
        assert_eq!(out.sha256.len(), 64);
        assert!(Path::new(&out.stored_path).is_file());
        assert!(out.stored_path.contains("media"));
    }

    #[test]
    fn redimensiona_imagem_grande() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("grande.png");
        image::DynamicImage::new_rgb8(2000, 1000)
            .save_with_format(&source, ImageFormat::Png)
            .unwrap();
        let out = process_image(&source, dir.path()).unwrap();
        assert_eq!(out.width, 1600);
        assert_eq!(out.height, 800);
    }
}
