import sys

with open('src/sync/server.rs', 'r', encoding='utf-8') as f:
    content = f.read()

# I am going to cleanly extract everything up to `async fn get_images` and everything after `async fn serve_asset`
idx_get_images = content.find("async fn get_images(")
idx_serve_asset = content.find("async fn serve_asset(")

part1 = content[:idx_get_images]
part_end = content[idx_serve_asset:]

get_images_code = """async fn get_images(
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
            // FTS Query
            let sql = "SELECT i.id, i.name, i.ext, f.tags FROM image_search f JOIN images i ON f.id = i.id WHERE image_search MATCH ?1";
            let mut stmt = conn.prepare(sql).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            let rows = stmt.query_map([&q], |row| {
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

"""

with open('src/sync/server.rs', 'w', encoding='utf-8') as f:
    f.write(part1 + get_images_code + part_end)
