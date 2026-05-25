fn main() {
    let conn = rusqlite::Connection::open("test_eagle_library.eagle/aero_cache.db").unwrap();
    unsafe {
        conn.load_extension_enable().unwrap();
        conn.load_extension("vec0", None).unwrap();
        conn.load_extension_disable().unwrap();
    }
    let mut stmt = conn.prepare("SELECT id, embedding FROM vec_images LIMIT 1").unwrap();
    let row: rusqlite::Result<(String, Vec<u8>)> = stmt.query_row([], |r| Ok((r.get(0)?, r.get(1)?)));
    match row {
        Ok((id, blob)) => {
            let floats: Vec<f32> = blob.chunks_exact(4)
                .map(|b| f32::from_ne_bytes(b.try_into().unwrap()))
                .collect();
            println!("ID: {}, Vec length: {}", id, floats.len());
        }
        Err(e) => {
            println!("Error: {}", e);
        }
    }
}
