use rusqlite::{Connection, Result};
use std::path::Path;
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::Duration;

pub enum DbMessage {
    /// 插入或更新热数据，用于 CQRS Read Model 的视图投影
    UpsertHotData {
        id: String,
        name: String,
        ext: String,
        tags: Vec<String>,
    },
    /// 插入图像特征向量
    UpsertVector {
        id: String,
        embedding: Vec<f32>,
    },
    /// CRDT 变更通知。DB Actor 将执行 5 秒防抖，防抖结束后执行给定的闭包获取快照并落盘
    ScheduleSnapshotDump(Arc<dyn Fn() -> Vec<u8> + Send + Sync>),
}

#[derive(Clone)]
pub struct DbActorHandle {
    sender: mpsc::Sender<DbMessage>,
}

impl DbActorHandle {
    pub fn send(&self, msg: DbMessage) {
        let _ = self.sender.send(msg);
    }
}

pub struct AeroDatabase;

impl AeroDatabase {
    /// 启动一个 OS 级后台线程，独占一个 SQLite Connection 处理写入。
    pub fn start_actor<P: AsRef<Path>>(path: P) -> Result<DbActorHandle> {
        let path = path.as_ref().to_path_buf();
        let (tx, rx) = mpsc::channel();
        
        thread::spawn(move || {
            let mut conn = Self::open_connection(path).expect("Failed to open DB in actor");
            Self::init_schema(&conn).expect("Failed to init DB schema");

            let mut snapshot_dumper: Option<Arc<dyn Fn() -> Vec<u8> + Send + Sync>> = None;

            loop {
                // 如果有待执行的快照任务，使用 recv_timeout (防抖)；否则使用无限等待 recv()
                let msg_res = if snapshot_dumper.is_some() {
                    rx.recv_timeout(Duration::from_secs(5))
                } else {
                    rx.recv().map_err(|_| mpsc::RecvTimeoutError::Disconnected)
                };

                match msg_res {
                    Ok(msg) => {
                        match msg {
                            DbMessage::UpsertHotData { id, name, ext, tags } => {
                                Self::handle_upsert_hot_data(&mut conn, &id, &name, &ext, &tags);
                            }
                            DbMessage::UpsertVector { id, embedding } => {
                                let embedding_bytes: Vec<u8> = embedding.iter().flat_map(|f| f.to_ne_bytes()).collect();
                                let _ = conn.execute(
                                    "INSERT INTO vec_images (id, embedding) VALUES (?1, ?2) 
                                     ON CONFLICT(id) DO UPDATE SET embedding = excluded.embedding",
                                    rusqlite::params![id, embedding_bytes],
                                );
                            }
                            DbMessage::ScheduleSnapshotDump(dumper) => {
                                snapshot_dumper = Some(dumper);
                            }
                        }
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        // 5 秒内没有新的写请求，触发落盘
                        if let Some(dumper) = snapshot_dumper.take() {
                            let snapshot = dumper();
                            let _ = Self::handle_save_snapshot(&conn, &snapshot);
                            println!("[DB Actor] CRDT Snapshot debounced and persisted ({} bytes)", snapshot.len());
                        }
                    }
                    Err(mpsc::RecvTimeoutError::Disconnected) => {
                        println!("[DB Actor] Channel disconnected. Shutting down.");
                        // 优雅退出前如果还有缓冲的快照，刷出它
                        if let Some(dumper) = snapshot_dumper.take() {
                            let snapshot = dumper();
                            let _ = Self::handle_save_snapshot(&conn, &snapshot);
                        }
                        break;
                    }
                }
            }
        });

        Ok(DbActorHandle { sender: tx })
    }

    /// 同步读取 CRDT 快照（用于应用启动时）
    pub fn load_crdt_snapshot<P: AsRef<Path>>(path: P) -> Result<Option<Vec<u8>>> {
        let conn = Self::open_connection(path)?;
        Self::init_schema(&conn)?; // 确保表存在
        let mut stmt = conn.prepare("SELECT snapshot FROM crdt_store WHERE id = 1")?;
        let mut rows = stmt.query([])?;
        
        if let Some(row) = rows.next()? {
            let blob: Vec<u8> = row.get(0)?;
            Ok(Some(blob))
        } else {
            Ok(None)
        }
    }

    fn open_connection<P: AsRef<Path>>(path: P) -> Result<Connection> {
        let conn = Connection::open(path)?;
        
        // 加载 sqlite-vec 扩展
        unsafe {
            conn.load_extension_enable()?;
            conn.load_extension("vec0", None)?;
            conn.load_extension_disable()?;
        }

        // 极致性能调优
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA cache_size = -64000; -- 64MB 缓存
             PRAGMA foreign_keys = ON;"
        )?;
        Ok(conn)
    }

    fn init_schema(conn: &Connection) -> Result<()> {
        // 热数据表：图片基础信息
        conn.execute(
            "CREATE TABLE IF NOT EXISTS images (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                ext TEXT NOT NULL,
                added_at DATETIME DEFAULT CURRENT_TIMESTAMP
            )",
            [],
        )?;

        // FTS5 热数据全文检索虚拟表
        // id 设置为 UNINDEXED，我们只需要检索 name 和 tags
        conn.execute(
            "CREATE VIRTUAL TABLE IF NOT EXISTS image_search USING fts5(
                id UNINDEXED,
                name,
                tags
            )",
            [],
        )?;

        // CRDT 快照表
        conn.execute(
            "CREATE TABLE IF NOT EXISTS crdt_store (
                id INTEGER PRIMARY KEY CHECK (id = 1),
                snapshot BLOB NOT NULL,
                updated_at DATETIME DEFAULT CURRENT_TIMESTAMP
            )",
            [],
        )?;

        // sqlite-vec 向量索引虚拟表
        conn.execute(
            "CREATE VIRTUAL TABLE IF NOT EXISTS vec_images USING vec0(
                id TEXT PRIMARY KEY,
                embedding float[512]
            )",
            [],
        )?;

        Ok(())
    }

    fn handle_upsert_hot_data(conn: &mut Connection, id: &str, name: &str, ext: &str, tags: &[String]) {
        let tx = match conn.transaction() {
            Ok(tx) => tx,
            Err(_) => return,
        };

        let _ = tx.execute(
            "INSERT INTO images (id, name, ext) VALUES (?1, ?2, ?3)
             ON CONFLICT(id) DO UPDATE SET name = excluded.name, ext = excluded.ext",
            (id, name, ext),
        );

        let tags_flat = tags.join(" ");
        let _ = tx.execute("DELETE FROM image_search WHERE id = ?1", [id]);
        let _ = tx.execute(
            "INSERT INTO image_search (id, name, tags) VALUES (?1, ?2, ?3)",
            (id, name, tags_flat),
        );

        let _ = tx.commit();
    }

    fn handle_save_snapshot(conn: &Connection, snapshot: &[u8]) -> Result<()> {
        conn.execute(
            "INSERT INTO crdt_store (id, snapshot, updated_at) 
             VALUES (1, ?1, CURRENT_TIMESTAMP)
             ON CONFLICT(id) DO UPDATE SET 
                snapshot = excluded.snapshot, 
                updated_at = CURRENT_TIMESTAMP",
            [snapshot],
        )?;
        Ok(())
    }

    pub fn semantic_search<P: AsRef<Path>>(path: P, embedding: &[f32], k: usize) -> Result<Vec<(String, f32)>> {
        let conn = Self::open_connection(path)?;
        
        let embedding_bytes: Vec<u8> = embedding.iter().flat_map(|f| f.to_ne_bytes()).collect();
        
        // sqlite-vec KNN search syntax
        let mut stmt = conn.prepare(
            "SELECT id, distance FROM vec_images 
             WHERE embedding MATCH ?1 AND k = ?2 
             ORDER BY distance ASC"
        )?;

        let mut rows = stmt.query(rusqlite::params![embedding_bytes, k as i64])?;
        let mut results = Vec::new();
        while let Some(row) = rows.next()? {
            let id: String = row.get(0)?;
            let distance: f32 = row.get(1)?;
            results.push((id, distance));
        }

        Ok(results)
    }
}
