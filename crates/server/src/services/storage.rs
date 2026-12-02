use std::path::Path;

use opendal::{Operator, services::Fs};

/// 对象存储抽象：开发用本地 fs，生产切 OSS 时只替换构建方式。
#[derive(Clone)]
pub struct Storage {
    op: Operator,
}

impl Storage {
    pub fn init_fs(root: &Path) -> Result<Self, String> {
        std::fs::create_dir_all(root).map_err(|e| format!("创建存储目录失败：{e}"))?;
        let builder = Fs::default().root(&root.to_string_lossy());
        let op = Operator::new(builder)
            .map_err(|e| format!("初始化本地存储失败：{e}"))?;
        Ok(Self { op })
    }

    pub async fn put(&self, key: &str, bytes: Vec<u8>) -> Result<(), String> {
        self.op
            .write(key, bytes)
            .await
            .map(|_| ())
            .map_err(|e| format!("写入存储失败：{e}"))
    }

    pub async fn get(&self, key: &str) -> Result<Vec<u8>, String> {
        let buf = self
            .op
            .read(key)
            .await
            .map_err(|e| format!("读取存储失败：{e}"))?;
        Ok(buf.to_vec())
    }

    pub async fn delete(&self, key: &str) -> Result<(), String> {
        self.op
            .delete(key)
            .await
            .map_err(|e| format!("删除存储失败：{e}"))
    }

    /// 开发环境直接走 API 文件路由；生产 OSS 换成原生签名 URL。
    pub fn signed_url(&self, key: &str) -> String {
        format!("/api/files/{key}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn put_get_delete_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let storage = Storage::init_fs(dir.path()).unwrap();
        storage.put("a/b.txt", b"hello".to_vec()).await.unwrap();
        assert_eq!(storage.get("a/b.txt").await.unwrap(), b"hello");
        storage.delete("a/b.txt").await.unwrap();
        assert!(storage.get("a/b.txt").await.is_err());
    }
}
