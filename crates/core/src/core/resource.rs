//! 渲染资源访问抽象。
//!
//! 引擎不直接依赖文件系统：桌面/服务端用 [`FsProvider`] 读路径，WASM 用
//! [`MemoryProvider`] 读浏览器传入的字节。这样同一套排版/光栅化代码可以跨端复用。

use std::collections::HashMap;

/// 资源读取错误。
#[derive(Debug, thiserror::Error)]
pub enum ResourceError {
    #[error("资源不存在：{0}")]
    NotFound(String),
    #[error("读取资源失败：{uri}：{message}")]
    Io { uri: String, message: String },
    #[error("不支持的资源 URI：{0}")]
    UnsupportedUri(String),
}

/// 统一的资源读取接口。
///
/// URI 由调用方约定：桌面端通常是文件路径，Web 端使用 `asset://...` 逻辑 ID。
pub trait ResourceProvider: Send + Sync {
    fn read(&self, uri: &str) -> Result<Vec<u8>, ResourceError>;
}

/// 文件系统实现（桌面端、服务端临时文件）。
pub struct FsProvider;

impl ResourceProvider for FsProvider {
    fn read(&self, uri: &str) -> Result<Vec<u8>, ResourceError> {
        let path = uri.strip_prefix("file://").unwrap_or(uri);
        if path.is_empty() {
            return Err(ResourceError::NotFound(uri.to_string()));
        }
        std::fs::read(path).map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => ResourceError::NotFound(uri.to_string()),
            _ => ResourceError::Io {
                uri: uri.to_string(),
                message: e.to_string(),
            },
        })
    }
}

/// 内存实现（WASM / 测试）：URI 到字节的映射。
#[derive(Default)]
pub struct MemoryProvider {
    assets: HashMap<String, Vec<u8>>,
}

impl MemoryProvider {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&mut self, uri: impl Into<String>, bytes: Vec<u8>) {
        self.assets.insert(uri.into(), bytes);
    }

    pub fn remove(&mut self, uri: &str) -> Option<Vec<u8>> {
        self.assets.remove(uri)
    }

    pub fn clear(&mut self) {
        self.assets.clear();
    }
}

impl ResourceProvider for MemoryProvider {
    fn read(&self, uri: &str) -> Result<Vec<u8>, ResourceError> {
        self.assets
            .get(uri)
            .cloned()
            .ok_or_else(|| ResourceError::NotFound(uri.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fs_provider_reads_and_reports_missing() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.bin");
        std::fs::write(&path, b"hello").unwrap();

        let bytes = FsProvider.read(path.to_str().unwrap()).unwrap();
        assert_eq!(bytes, b"hello");

        let missing = FsProvider.read(dir.path().join("missing.bin").to_str().unwrap());
        assert!(matches!(missing, Err(ResourceError::NotFound(_))));
    }

    #[test]
    fn memory_provider_round_trip() {
        let mut p = MemoryProvider::new();
        p.insert("asset://font/1", b"font".to_vec());
        assert_eq!(p.read("asset://font/1").unwrap(), b"font");
        assert!(matches!(
            p.read("asset://font/2"),
            Err(ResourceError::NotFound(_))
        ));
        p.clear();
        assert!(p.read("asset://font/1").is_err());
    }
}
