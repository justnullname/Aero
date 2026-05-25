use aero_core::bridge::eagle_watcher::{EagleBridge, EagleMetadata};
use aero_core::db::AeroDatabase;
use aero_core::sync::crdt_manager::CrdtManager;
use std::fs::{self, File};
use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

#[test]
fn test_eagle_bridge_sync() {
    let test_dir = PathBuf::from("test_eagle_library.eagle");
    let images_dir = test_dir.join("images");
    let target_dir = images_dir.join("test_item_L8R9Q.info");
    
    // Clean up from previous runs
    let _ = fs::remove_dir_all(&test_dir);
    fs::create_dir_all(&target_dir).unwrap();

    // 1. Initialize DB Actor
    let db_path = test_dir.join("aero_test.db");
    let db_actor = AeroDatabase::start_actor(&db_path).unwrap();

    // 2. Initialize CRDT Manager
    let crdt_manager = Arc::new(CrdtManager::new(Some(db_actor), None));

    // 3. Initialize Eagle Watcher pointing to the mock eagle dir
    let bridge = EagleBridge::new(&test_dir, crdt_manager.clone(), None).unwrap();

    // 3. Simulate an external software (e.g., Eagle 4.0) creating a new metadata.json
    let metadata_path = target_dir.join("metadata.json");
    let raw_json = r#"{
        "id": "L8R9Q",
        "name": "super_cool_design",
        "ext": "png"
    }"#;

    let mut file = File::create(&metadata_path).unwrap();
    file.write_all(raw_json.as_bytes()).unwrap();
    file.sync_all().unwrap(); // Force flush

    // 4. Wait a moment for `notify` to catch the filesystem event
    std::thread::sleep(Duration::from_millis(100));

    // 5. Verify the CRDT Manager successfully picked it up and merged it
    let snapshot = crdt_manager.get_snapshot();
    assert!(!snapshot.is_empty(), "CRDT snapshot should not be empty");

    // Re-instantiate a LoroDoc to verify its inner content
    let doc = loro::LoroDoc::new();
    doc.import(&snapshot).unwrap();
    
    let images = doc.get_map("images");
    let item_json = images.get("L8R9Q").unwrap().into_value().unwrap();
    let parsed: EagleMetadata = serde_json::from_str(&item_json.into_string().unwrap()).unwrap();
    
    assert_eq!(parsed.id, "L8R9Q");
    assert_eq!(parsed.name, "super_cool_design");
    assert_eq!(parsed.ext, "png");

    // 6. Test Reverse Sync: Update CRDT directly and verify file is written back
    crdt_manager.upsert_image("NEW_ID", "aero_generated", "jpg", vec!["test".to_string()]);
    
    // Give it a moment to serialize and write
    std::thread::sleep(Duration::from_millis(100));

    // Check if the file was created in the mock directory
    let new_metadata_path = images_dir.join("NEW_ID.info").join("metadata.json");
    assert!(new_metadata_path.exists(), "Reverse sync failed: file was not written to disk");
    
    let written_content = fs::read_to_string(&new_metadata_path).unwrap();
    assert!(written_content.contains("NEW_ID"));
    assert!(written_content.contains("aero_generated"));

    // 7. Verify DB Hot Data CQRS persistence
    // Debounce timer is 5 seconds for snapshot, but Hot Data is instant!
    // Let's connect directly to DB to verify
    std::thread::sleep(Duration::from_millis(100)); // wait for actor to process
    let conn = rusqlite::Connection::open(&db_path).unwrap();
    
    // Check 'images' table
    let count: i64 = conn.query_row("SELECT COUNT(*) FROM images", [], |row| row.get(0)).unwrap();
    assert!(count > 0, "CQRS failed: images table is empty");
    
    // Debug print
    let mut stmt = conn.prepare("SELECT id, name, tags FROM image_search").unwrap();
    let rows = stmt.query_map([], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?, row.get::<_, String>(2)?))
    }).unwrap();
    for r in rows {
        let (i, n, t) = r.unwrap();
        println!("FTS ROW: id={}, name={}, tags={}", i, n, t);
    }

    // Check FTS5 table
    let fts_count: i64 = conn.query_row("SELECT COUNT(*) FROM image_search WHERE image_search MATCH 'test'", [], |row| row.get(0)).unwrap_or(0);
    assert_eq!(fts_count, 1, "FTS5 query failed");

    // Clean up
    let _ = fs::remove_dir_all(&test_dir);
}
