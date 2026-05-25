use axum::{
    extract::{ws::{Message, WebSocket, WebSocketUpgrade}, State, Path as AxumPath, Query},
    response::{Response, IntoResponse},
    routing::get,
    Json, Router,
    http::{header, StatusCode},
};
use std::sync::Arc;
use std::path::PathBuf;
use tokio::net::TcpListener;
use tokio::fs::File;
use tower_http::cors::{CorsLayer, Any};
use tokio_util::io::ReaderStream;
use serde::{Serialize, Deserialize};

use crate::sync::crdt_manager::CrdtManager;

#[derive(Clone)]
pub struct ServerState {
    pub crdt: Arc<CrdtManager>,
    pub db_path: PathBuf,
    pub eagle_dir: PathBuf,
    pub ai_models: Option<Arc<std::sync::Mutex<crate::ai::clip::ClipModels>>>,
}

#[derive(Serialize)]
pub struct ImageItem {
    pub id: String,
    pub name: String,
    pub ext: String,
    pub tags: Vec<String>,
}

#[derive(Serialize)]
pub struct GraphNode {
    pub id: String,
    pub name: String,
    pub ext: String,
    pub tags: Vec<String>,
}

#[derive(Serialize)]
pub struct GraphEdge {
    pub source: String,
    pub target: String,
    pub value: f32,
}

#[derive(Serialize)]
pub struct GraphData {
    pub nodes: Vec<GraphNode>,
    pub edges: Vec<GraphEdge>,
}

#[derive(Deserialize)]
pub struct SearchQuery {
    pub q: Option<String>,
}

pub async fn start_sync_server(state: ServerState) {
    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods(Any)
        .allow_headers(Any);

    let app = Router::new()
        .route("/api/images", get(get_images))
        .route("/api/search/semantic", get(semantic_search))
        .route("/api/graph", get(get_graph))
        .route("/assets/{id}", get(serve_asset))
        .route("/thumb/{id}", get(serve_thumb))
        .route("/sync/ws", get(ws_handler))
        .route("/sync/snapshot", get(snapshot_handler))
        .layer(cors)
        .with_state(state);

    let listener = TcpListener::bind("0.0.0.0:4188").await.unwrap();
    println!("[Aero Server] Listening on http://{}", listener.local_addr().unwrap());
    
    axum::serve(listener, app).await.unwrap();
}

async fn get_images(
    State(state): State<ServerState>,
    Query(query): Query<SearchQuery>,
) -> Result<Json<Vec<ImageItem>>, StatusCode> {
    let conn = rusqlite::Connection::open(&state.db_path).map_err(|e| {
        println!("[API Error] DB Open: {:?}", e);
        StatusCode::INTERNAL_SERVER_ERROR
    })?;
    
    let mut images = Vec::new();
    
    if let Some(q) = query.q {
        if !q.is_empty() {
            let sql = "SELECT i.id, i.name, i.ext, f.tags FROM image_search f JOIN images i ON f.id = i.id WHERE i.name LIKE ?1 OR f.tags LIKE ?1";
            let mut stmt = conn.prepare(sql).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            let like_q = format!("%{}%", q);
            let rows = stmt.query_map([&like_q], |row| {
                let tags_str: String = row.get(3)?;
                let tags = if tags_str.is_empty() { vec![] } else { tags_str.split(' ').map(|s| s.to_string()).collect() };
                Ok(ImageItem {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    ext: row.get(2)?,
                    tags,
                })
            }).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            
            for r in rows {
                if let Ok(item) = r { images.push(item); }
            }
            return Ok(Json(images));
        }
    }

    // Default: Return all with tags
    let sql = "SELECT i.id, i.name, i.ext, f.tags FROM images i LEFT JOIN image_search f ON i.id = f.id ORDER BY i.added_at DESC LIMIT 1000";
    let mut stmt = conn.prepare(sql).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let rows = stmt.query_map([], |row| {
        let tags_str: Option<String> = row.get(3)?;
        let tags = if let Some(s) = tags_str {
            if s.is_empty() { vec![] } else { s.split(' ').map(|tag| tag.to_string()).collect() }
        } else {
            vec![]
        };
        Ok(ImageItem {
            id: row.get(0)?,
            name: row.get(1)?,
            ext: row.get(2)?,
            tags,
        })
    }).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    
    for r in rows {
        if let Ok(item) = r { images.push(item); }
    }

    Ok(Json(images))
}

async fn semantic_search(
    State(state): State<ServerState>,
    Query(query): Query<SearchQuery>,
) -> Result<Json<Vec<ImageItem>>, StatusCode> {
    let q = match query.q {
        Some(text) if !text.is_empty() => text,
        _ => return Err(StatusCode::BAD_REQUEST),
    };

    let ai_models_arc = match state.ai_models {
        Some(models) => models,
        None => {
            println!("[Aero API] Semantic search failed: AI models not loaded");
            return Err(StatusCode::SERVICE_UNAVAILABLE);
        }
    };

    let embedding = {
        let mut models = ai_models_arc.lock().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        models.encode_text(&q).map_err(|e| {
            eprintln!("[Aero API] Text encoding failed: {:?}", e);
            StatusCode::INTERNAL_SERVER_ERROR
        })?
    };

    // Vector Search (KNN) via DB Actor or Read-Only Connection
    // Note: This blocking call should preferably run in spawn_blocking
    let db_path = state.db_path.clone();
    let knn_results = tokio::task::spawn_blocking(move || {
        crate::db::AeroDatabase::semantic_search(&db_path, &embedding, 50)
    }).await.map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
      .map_err(|e| {
          eprintln!("[Aero API] KNN Search failed: {:?}", e);
          StatusCode::INTERNAL_SERVER_ERROR
      })?;

    if knn_results.is_empty() {
        return Ok(Json(vec![]));
    }

    // Hydrate ImageItems
    let conn = rusqlite::Connection::open(&state.db_path).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let mut images = Vec::new();

    // Create a temporary table or use IN clause. IN clause is simpler for 50 items.
    let ids: Vec<String> = knn_results.into_iter().map(|(id, _)| id).collect();
    let placeholders = ids.iter().map(|_| "?").collect::<Vec<_>>().join(",");
    let sql = format!("SELECT i.id, i.name, i.ext, f.tags FROM images i LEFT JOIN image_search f ON i.id = f.id WHERE i.id IN ({})", placeholders);
    
    let mut stmt = conn.prepare(&sql).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    
    let mut params: Vec<&dyn rusqlite::ToSql> = Vec::new();
    for id in &ids {
        params.push(id as &dyn rusqlite::ToSql);
    }

    let rows = stmt.query_map(params.as_slice(), |row| {
        let tags_str: Option<String> = row.get(3).ok();
        let tags = match tags_str {
            Some(s) if !s.is_empty() => s.split(' ').map(|t| t.to_string()).collect(),
            _ => vec![],
        };
        Ok(ImageItem {
            id: row.get(0)?,
            name: row.get(1)?,
            ext: row.get(2)?,
            tags,
        })
    }).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let mut item_map = std::collections::HashMap::new();
    for r in rows {
        if let Ok(item) = r {
            item_map.insert(item.id.clone(), item);
        }
    }

    // Maintain KNN Order
    for id in ids {
        if let Some(item) = item_map.remove(&id) {
            images.push(item);
        }
    }

    Ok(Json(images))
}

async fn serve_asset(
    State(state): State<ServerState>,
    AxumPath(id): AxumPath<String>,
) -> Result<Response, StatusCode> {
    // 1. Get ext from DB
    let conn = rusqlite::Connection::open(&state.db_path).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let ext: String = conn.query_row("SELECT ext FROM images WHERE id = ?1", [&id], |row| row.get(0))
        .map_err(|_| StatusCode::NOT_FOUND)?;

    // 2. Locate Eagle file
    let path = state.eagle_dir.join("images").join(format!("{}.info", id)).join(format!("{}.{}", id, ext));
    
    let file = File::open(path).await.map_err(|_| StatusCode::NOT_FOUND)?;
    let stream = ReaderStream::new(file);
    let body = axum::body::Body::from_stream(stream);

    let content_type = match ext.to_lowercase().as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "webp" => "image/webp",
        "gif" => "image/gif",
        _ => "application/octet-stream",
    };

    Ok((
        [(header::CONTENT_TYPE, content_type)],
        body,
    ).into_response())
}

async fn serve_thumb(
    State(state): State<ServerState>,
    AxumPath(id): AxumPath<String>,
) -> Result<Response, StatusCode> {
    // 1. Try AOT Cache first
    let cache_path = state.eagle_dir.join(".aero").join("cache").join(format!("thumb_{}.webp", id));
    if cache_path.exists() {
        if let Ok(file) = File::open(&cache_path).await {
            let stream = ReaderStream::new(file);
            let body = axum::body::Body::from_stream(stream);
            return Ok((
                [(header::CONTENT_TYPE, "image/webp")],
                body,
            ).into_response());
        }
    }

    // 2. Fallback: stream original
    serve_asset(State(state), AxumPath(id)).await
}

async fn snapshot_handler(State(state): State<ServerState>) -> Vec<u8> {
    state.crdt.get_snapshot()
}

async fn ws_handler(ws: WebSocketUpgrade, State(state): State<ServerState>) -> Response {
    ws.on_upgrade(move |socket| handle_socket(socket, state.crdt))
}

async fn handle_socket(mut socket: WebSocket, crdt: Arc<CrdtManager>) {
    let snapshot = crdt.get_snapshot();
    if socket.send(Message::Binary(snapshot.into())).await.is_err() {
        return;
    }

    while let Some(Ok(msg)) = socket.recv().await {
        match msg {
            Message::Binary(_data) => {
                println!("[Aero Server] Received Delta from client");
            }
            _ => {}
        }
    }
}

async fn get_graph(
    State(state): State<ServerState>,
) -> Result<Json<GraphData>, StatusCode> {
    let conn = rusqlite::Connection::open(&state.db_path).map_err(|e| {
        println!("[API Error] DB Open in get_graph: {:?}", e);
        StatusCode::INTERNAL_SERVER_ERROR
    })?;

    // Load vec0 extension to allow MATCH and other operations
    unsafe {
        let _ = conn.load_extension_enable();
        if let Err(e) = conn.load_extension("vec0", None) {
            println!("[API Error] vec0 load error in get_graph: {:?}", e);
        }
        let _ = conn.load_extension_disable();
    }

    // 1. Fetch all nodes
    let sql = "SELECT i.id, i.name, i.ext, f.tags FROM images i LEFT JOIN image_search f ON i.id = f.id ORDER BY i.added_at DESC";
    let mut stmt = conn.prepare(sql).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let rows = stmt.query_map([], |row| {
        let tags_str: Option<String> = row.get(3)?;
        let tags = if let Some(s) = tags_str {
            if s.is_empty() { vec![] } else { s.split(' ').map(|tag| tag.to_string()).collect() }
        } else {
            vec![]
        };
        Ok(GraphNode {
            id: row.get(0)?,
            name: row.get(1)?,
            ext: row.get(2)?,
            tags,
        })
    }).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let mut nodes = Vec::new();
    for r in rows {
        if let Ok(node) = r {
            nodes.push(node);
        }
    }

    // 2. Generate edges based on KNN (k=4 to find top 3 neighbors excluding itself)
    let mut edges = Vec::new();
    let knn_sql = "SELECT id, distance FROM vec_images WHERE embedding MATCH (SELECT embedding FROM vec_images WHERE id = ?1) AND k = 4";
    let mut knn_stmt = conn.prepare(knn_sql).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    for node in &nodes {
        if let Ok(mut rows) = knn_stmt.query(rusqlite::params![node.id]) {
            while let Ok(Some(row)) = rows.next() {
                let neighbor_id: String = row.get(0).unwrap_or_default();
                let distance: f32 = row.get(1).unwrap_or(0.0);

                if neighbor_id != node.id && !neighbor_id.is_empty() {
                    // Cosine distance typically ranges from 0 to 2 (1 - cosine_similarity).
                    // We map distance back to similarity = 1.0 / (1.0 + distance)
                    let similarity = 1.0 / (1.0 + distance);
                    edges.push(GraphEdge {
                        source: node.id.clone(),
                        target: neighbor_id,
                        value: similarity,
                    });
                }
            }
        }
    }

    Ok(Json(GraphData { nodes, edges }))
}
