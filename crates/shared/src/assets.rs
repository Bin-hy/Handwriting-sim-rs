//! 内置字体 / 背景 / 预设的清单结构。

use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(TS, Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LicenseInfo {
    pub name: String,
    pub url: String,
    pub spdx: String,
}

#[derive(TS, Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FontAsset {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub tags: Vec<String>,
    pub file_url: String,
    pub preview_url: String,
    pub license: LicenseInfo,
    pub sha256: String,
    pub size: u64,
}

#[derive(TS, Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackgroundAsset {
    pub id: String,
    pub name: String,
    pub file_url: String,
    pub thumb_url: String,
    pub width: u32,
    pub height: u32,
    pub sha256: String,
}

#[derive(TS, Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PresetAsset {
    pub id: String,
    pub name: String,
    pub url: String,
}

#[derive(TS, Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetManifest {
    pub version: u32,
    pub fonts: Vec<FontAsset>,
    /// 印刷体兜底字体；与手写字体 `fonts` 分离，不进入手写字体选择器。
    #[serde(default)]
    pub print_fonts: Vec<FontAsset>,
    pub backgrounds: Vec<BackgroundAsset>,
    pub presets: Vec<PresetAsset>,
}
