use loro::LoroDoc;
use std::sync::{Arc, RwLock};
use crate::db::{AeroDatabase, DbActorHandle, DbMessage};

/// Aero's core synchronization manager utilizing Loro CRDT.
pub struct CrdtManager {
    doc: Arc<RwLock<LoroDoc>>,
    db: Option<DbActorHandle>,
}

impl CrdtManager {
    /// Initialize with an optional database actor for persistence and Hot Data projection.
    /// It automatically loads the CRDT snapshot if a snapshot exists in the DB.
    pub fn new(db: Option<DbActorHandle>, db_path: Option<&std::path::Path>) -> Self {
        let doc = LoroDoc::new();
        
        // If we have a database path, load the snapshot synchronously upon startup
        if let Some(path) = db_path {
            if let Ok(Some(snapshot)) = AeroDatabase::load_crdt_snapshot(path) {
                let _ = doc.import(&snapshot);
            }
        }

        Self {
            doc: Arc::new(RwLock::new(doc)),
            db,
        }
    }

    pub fn db_actor(&self) -> Option<DbActorHandle> {
        self.db.clone()
    }

    /// Insert or update an Eagle 4.0 metadata record
    pub fn upsert_image(&self, id: &str, name: &str, ext: &str, tags: Vec<String>) {
        let doc = self.doc.write().unwrap();
        let images = doc.get_map("images");
        
        // Use JSON for simplicity in the prototype
        let tags_json = serde_json::to_string(&tags).unwrap_or_else(|_| "[]".to_string());
        let json_data = format!(r#"{{"id":"{}","name":"{}","ext":"{}","tags":{}}}"#, id, name, ext, tags_json);
        images.insert(id, json_data).unwrap();
        
        doc.commit();
        
        // Drop write lock before saving
        drop(doc);

        // Dispatch messages to DB Actor (Non-blocking!)
        if let Some(ref db_actor) = self.db {
            // 1. Instantly project to Hot Data Read Model
            db_actor.send(DbMessage::UpsertHotData {
                id: id.to_string(),
                name: name.to_string(),
                ext: ext.to_string(),
                tags,
            });

            // 2. Schedule a snapshot dump (Debounced)
            let doc_clone = self.doc.clone();
            db_actor.send(DbMessage::ScheduleSnapshotDump(Arc::new(move || {
                let d = doc_clone.read().unwrap();
                d.export(loro::ExportMode::Snapshot).unwrap_or_default()
            })));
        }
    }

    pub fn get_all_images(&self) -> Vec<String> {
        let doc = self.doc.read().unwrap();
        let images = doc.get_map("images");
        let mut result = Vec::new();
        
        if let Ok(map) = images.get_value().into_map() {
            for (_k, v) in map.iter() {
                if let Some(s) = v.as_string() {
                    result.push(s.to_string());
                }
            }
        }
        result
    }

    pub fn get_snapshot(&self) -> Vec<u8> {
        let doc = self.doc.read().unwrap();
        (*doc).export(loro::ExportMode::Snapshot).unwrap_or_default()
    }

    /// Subscribe to root document changes
    pub fn subscribe(&self, callback: std::sync::Arc<dyn Fn(loro::event::DiffEvent) + Send + Sync>) -> loro::Subscription {
        let doc = self.doc.write().unwrap();
        doc.subscribe_root(callback)
    }
}
