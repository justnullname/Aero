use aero_core::db::AeroDatabase;
use aero_core::ai::clip::ClipModels;
use std::path::PathBuf;
use rusqlite::Connection;
use image::ImageReader;

fn main() {
    println!("[Backfill] Starting AI backfill for existing images...");
    let eagle_dir = PathBuf::from("test_eagle_library.eagle");
    let db_path = eagle_dir.join("aero_cache.db");

    let conn = Connection::open(&db_path).unwrap();
    
    // Load extension to query vec_images
    unsafe {
        conn.load_extension_enable().unwrap();
        conn.load_extension("vec0", None).unwrap();
        conn.load_extension_disable().unwrap();
    }

    // Query images that don't have embeddings
    let mut stmt = conn.prepare("SELECT id, ext FROM images WHERE id NOT IN (SELECT rowid FROM vec_images) AND id NOT IN (SELECT id FROM vec_images)").unwrap();
    let rows = stmt.query_map([], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
    }).unwrap();

    let mut pending = Vec::new();
    for r in rows {
        if let Ok((id, ext)) = r {
            pending.push((id, ext));
        }
    }

    if pending.is_empty() {
        println!("[Backfill] All images have embeddings. Nothing to do.");
        return;
    }

    println!("[Backfill] Found {} images missing embeddings. Loading models...", pending.len());

    let mut models = ClipModels::new("models").expect("Failed to load models");
    let db_actor = AeroDatabase::start_actor(&db_path).expect("Failed to start DB Actor");

    for (id, ext) in pending {
        let image_path = eagle_dir.join("images").join(format!("{}.info", id)).join(format!("{}.{}", id, ext));
        if !image_path.exists() {
            println!("[Backfill] Skipping {} (file not found)", id);
            continue;
        }

        println!("[Backfill] Processing {}...", id);
        if let Ok(img_reader) = ImageReader::open(&image_path) {
            if let Ok(guessed) = img_reader.with_guessed_format() {
                if let Ok(img) = guessed.decode() {
                    if let Ok(embedding) = models.encode_image(&img) {
                        let embedding_bytes: Vec<u8> = embedding.iter().flat_map(|f| f.to_ne_bytes()).collect();
                        let res = conn.execute(
                            "INSERT INTO vec_images (id, embedding) VALUES (?1, ?2)",
                            rusqlite::params![id, embedding_bytes],
                        );
                        match res {
                            Ok(_) => println!("[Backfill] Extracted and inserted embedding for {}", id),
                            Err(e) => println!("[Backfill] SQL Error inserting embedding for {}: {:?}", id, e),
                        }
                    }
                }
            }
        }
    }

    // Give DB actor a moment to finish processing inserts
    std::thread::sleep(std::time::Duration::from_secs(3));
    println!("[Backfill] Backfill completed!");
}
