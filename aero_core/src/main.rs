use aero_core::bridge::eagle_watcher::EagleBridge;
use aero_core::db::AeroDatabase;
use aero_core::sync::crdt_manager::CrdtManager;
use aero_core::sync::server::{start_sync_server, ServerState};
use std::env;
use std::path::PathBuf;
use std::sync::Arc;

#[tokio::main]
async fn main() {
    println!("[Aero Daemon] Starting up...");

    // Basic args
    let args: Vec<String> = env::args().collect();
    let eagle_dir = if args.len() > 1 {
        PathBuf::from(&args[1])
    } else {
        // Fallback or demo dir
        PathBuf::from("test_eagle_library.eagle")
    };

    let db_path = eagle_dir.join("aero_cache.db");

    println!("[Aero Daemon] Eagle Directory: {:?}", eagle_dir);
    println!("[Aero Daemon] SQLite Path: {:?}", db_path);

    // 1. Initialize DB Actor
    let db_actor = AeroDatabase::start_actor(&db_path).expect("Failed to start DB Actor");

    // 2. Initialize CRDT Manager
    let crdt_manager = Arc::new(CrdtManager::new(Some(db_actor), Some(&db_path)));

    // 2.5 Initialize AI Models
    let ai_models = match aero_core::ai::clip::ClipModels::new("models") {
        Ok(models) => {
            println!("[Aero Daemon] CLIP Models loaded successfully.");
            Some(Arc::new(std::sync::Mutex::new(models)))
        }
        Err(e) => {
            eprintln!("[Aero Daemon] Failed to load CLIP models, AI features disabled: {:?}", e);
            None
        }
    };

    // 3. Initialize Eagle Watcher
    // Store in a variable to keep the watcher alive!
    let _bridge = EagleBridge::new(&eagle_dir, crdt_manager.clone(), ai_models.clone()).expect("Failed to start Eagle Bridge");

    // 4. Start Axum Server
    let state = ServerState {
        crdt: crdt_manager,
        db_path,
        eagle_dir,
        ai_models,
    };

    start_sync_server(state).await;
}
