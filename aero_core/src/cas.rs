use blake3::Hasher;
use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

/// 计算文件的 BLAKE3 哈希值并返回其十六进制字符串表示
pub fn hash_file<P: AsRef<Path>>(path: P) -> io::Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Hasher::new();
    
    // 使用一块缓冲区来流式读取，避免将整个大文件读入内存
    let mut buffer = [0; 65536];
    loop {
        let count = file.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        hasher.update(&buffer[..count]);
    }
    
    Ok(hasher.finalize().to_hex().to_string())
}
