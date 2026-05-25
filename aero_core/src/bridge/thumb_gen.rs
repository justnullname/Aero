use fast_image_resize as fr;
use fast_image_resize::images::Image;
use fast_image_resize::{IntoImageView, IntoImageViewMut};
use image::{ImageReader, ImageEncoder, ExtendedColorType};
use image::codecs::webp::WebPEncoder;
use std::path::Path;
use std::fs::File;
use std::io::BufWriter;
use std::sync::{Arc, Mutex};
use crate::ai::clip::ClipModels;
use crate::db::{DbActorHandle, DbMessage};

pub fn generate_thumbnail(
    image_path: &Path, 
    cache_dir: &Path, 
    id: &str,
    ai_models: Option<Arc<Mutex<ClipModels>>>,
    db: Option<DbActorHandle>,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    // Skip WebP generation if it already exists, but we might still need to extract features
    // Wait, if WebP exists but DB doesn't have vector, we still need to process.
    // For MVP, let's assume if WebP exists, we might skip. But to be safe and ensure
    // vector gets generated, we could check DB. For now, if WebP doesn't exist, we do both.
    let thumb_path = cache_dir.join(format!("thumb_{}.webp", id));
    let needs_webp = !thumb_path.exists();

    // 1. Decode original image
    let img = ImageReader::open(image_path)?.with_guessed_format()?.decode()?;

    // Perform AI Vision encoding if models are provided
    if let (Some(models_mutex), Some(db_actor)) = (ai_models, db) {
        let embedding_result = {
            // Lock briefly to encode
            if let Ok(mut models) = models_mutex.lock() {
                models.encode_image(&img)
            } else {
                Err(ort::Error::new("Mutex poisoned"))
            }
        };

        match embedding_result {
            Ok(embedding) => {
                db_actor.send(DbMessage::UpsertVector {
                    id: id.to_string(),
                    embedding,
                });
                println!("[Aero AI] Extracted 512d CLIP vector for: {}", id);
            }
            Err(e) => {
                eprintln!("[Aero AI] Failed to extract vector for {}: {}", id, e);
            }
        }
    }

    if !needs_webp {
        return Ok(());
    }

    let width = img.width();
    let height = img.height();

    // Calculate new dimensions (max width 400px)
    let dst_width = if width > 400 { 400 } else { width };
    let dst_height = (height as f32 * (dst_width as f32 / width as f32)).round() as u32;

    let src_image = Image::from_vec_u8(
        width,
        height,
        img.to_rgba8().into_raw(),
        fr::PixelType::U8x4,
    )?;

    // 2. Create destination image
    let mut dst_image = Image::new(dst_width, dst_height, src_image.pixel_type());

    // 3. Create Resizer and resize
    let mut resizer = fr::Resizer::new();
    let options = fr::ResizeOptions::new().resize_alg(fr::ResizeAlg::Convolution(fr::FilterType::Lanczos3));
    resizer.resize(&src_image, &mut dst_image, &options)?;

    // 4. Encode as WebP and save
    std::fs::create_dir_all(cache_dir)?;
    let out_file = File::create(thumb_path)?;
    let mut writer = BufWriter::new(out_file);
    let encoder = WebPEncoder::new_lossless(&mut writer);
    encoder.write_image(
        dst_image.buffer(),
        dst_width,
        dst_height,
        ExtendedColorType::Rgba8,
    )?;

    println!("[Aero ThumbGen] Generated AOT WebP for: {}", id);
    Ok(())
}
