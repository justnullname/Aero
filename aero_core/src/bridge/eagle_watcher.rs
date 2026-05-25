use dashmap::DashMap;
use notify::{Config, Event, RecommendedWatcher, RecursiveMode, Watcher};
use serde::Deserialize;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::sync::crdt_manager::CrdtManager;

#[derive(Deserialize, Debug)]
pub struct EagleMetadata {
    pub id: String,
    pub name: String,
    pub ext: String,
    #[serde(default)]
    pub tags: Vec<String>,
}

/// EagleBridge watches the `.eagle` directory and manages bidirectional sync
pub struct EagleBridge {
    watcher: RecommendedWatcher,
    feedback_filter: Arc<DashMap<PathBuf, Instant>>,
    eagle_dir: PathBuf,
    _subscription: Option<loro::Subscription>,
}

impl EagleBridge {
    pub fn new<P: AsRef<Path>>(
        eagle_dir: P, 
        crdt: Arc<CrdtManager>,
        ai_models: Option<Arc<std::sync::Mutex<crate::ai::clip::ClipModels>>>
    ) -> notify::Result<Self> {
        let feedback_filter = Arc::new(DashMap::<PathBuf, Instant>::new());
        let filter_clone = feedback_filter.clone();
        let crdt_clone_for_watcher = crdt.clone();

        let eagle_dir_for_watcher = eagle_dir.as_ref().to_path_buf();

        let mut watcher = notify::RecommendedWatcher::new(
            move |res: notify::Result<Event>| {
                match res {
                    Ok(event) => {
                        for path in event.paths {
                            if !path.is_file() || !path.to_string_lossy().ends_with("metadata.json") {
                                continue;
                            }
                            // Check O(1) time-based feedback loop filter
                            if let Some(time_ref) = filter_clone.get(&path) {
                                if time_ref.elapsed() < Duration::from_secs(2) {
                                    // Silent Drop: this event was triggered by our own daemon
                                    println!("[EagleBridge] Silently dropping feedback event: {:?}", path);
                                    continue;
                                }
                            }
                            
                            // Otherwise, process the genuine external change
                            println!("[EagleBridge] Detected external change: {:?}", path);
                            if let Ok(content) = fs::read_to_string(&path) {
                                if let Ok(meta) = serde_json::from_str::<EagleMetadata>(&content) {
                                    println!("[EagleBridge] Successfully parsed metadata for: {}", meta.id);
                                    crdt_clone_for_watcher.upsert_image(&meta.id, &meta.name, &meta.ext, meta.tags);

                                    // AOT Thumbnail Generation
                                    let ext_clone = meta.ext.clone();
                                    let id_clone = meta.id.clone();
                                    let eagle_dir_clone = eagle_dir_for_watcher.clone();
                                    let models_clone = ai_models.clone();
                                    let db_clone = crdt_clone_for_watcher.db_actor();
                                    std::thread::spawn(move || {
                                        let image_path = eagle_dir_clone.join("images").join(format!("{}.info", id_clone)).join(format!("{}.{}", id_clone, ext_clone));
                                        let cache_dir = eagle_dir_clone.join(".aero").join("cache");
                                        if let Err(e) = crate::bridge::thumb_gen::generate_thumbnail(
                                            &image_path, 
                                            &cache_dir, 
                                            &id_clone,
                                            models_clone,
                                            db_clone
                                        ) {
                                            println!("[Aero ThumbGen] Error generating thumb for {}: {:?}", id_clone, e);
                                        }
                                    });

                                } else {
                                    println!("[EagleBridge] JSON parse failed for {:?}", path);
                                }
                            }
                        }
                    }
                    Err(e) => println!("[EagleBridge] Watch error: {:?}", e),
                }
            },
            Config::default(),
        )?;

        watcher.watch(eagle_dir.as_ref(), RecursiveMode::Recursive)?;

        let eagle_dir_clone = eagle_dir.as_ref().to_path_buf();
        let filter_for_sub = feedback_filter.clone();
        let crdt_for_sub = crdt.clone();

        // Subscribe to CRDT changes to write back to Eagle's directory
        let subscription = crdt.subscribe(Arc::new(move |_event| {
            let crdt_for_sub = crdt_for_sub.clone();
            let eagle_dir_clone = eagle_dir_clone.clone();
            let filter_for_sub = filter_for_sub.clone();
            
            // Spawn a thread to avoid deadlocking with the RwLock held by upsert_image's commit
            std::thread::spawn(move || {
                let images = crdt_for_sub.get_all_images();
                for json_str in images {
                    if let Ok(meta) = serde_json::from_str::<EagleMetadata>(&json_str) {
                        let target_dir = eagle_dir_clone.join("images").join(format!("{}.info", meta.id));
                        let _ = fs::create_dir_all(&target_dir);
                        let metadata_path = target_dir.join("metadata.json");

                        // MARK FEEDBACK FILTER: So notify ignores the upcoming write
                        filter_for_sub.insert(metadata_path.clone(), Instant::now());
                        
                        let _ = fs::write(&metadata_path, json_str.as_bytes());
                    }
                }
            });
        }));

        Ok(Self {
            watcher,
            feedback_filter,
            eagle_dir: eagle_dir.as_ref().to_path_buf(),
            _subscription: Some(subscription),
        })
    }

    /// Called by Daemon right before it writes back to the `.eagle` folder.
    /// This registers the path in the DashMap to ignore subsequent notify events.
    pub fn mark_internal_write(&self, path: PathBuf) {
        self.feedback_filter.insert(path, Instant::now());
    }
}
