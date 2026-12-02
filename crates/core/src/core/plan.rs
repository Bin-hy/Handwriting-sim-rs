//! 页面计划：先排版、后逐页光栅化。
//!
//! 计划里保存的是压缩后的墨迹掩码（每像素 1 bit），而不是整页图像：
//! - Web 预览只需当前页 ±1 的计算；
//! - 服务端导出逐页渲染并释放，内存不随页数线性增长；
//! - 每页使用独立的 `page_seed`，单独渲染第 N 页与全量渲染结果一致。

use crate::core::layout::PerturbStyle;
use crate::core::models::HandwritingParams;
use crate::core::shapes::ShapeSpec;

/// 每像素 1 bit 的布尔掩码。
#[derive(Debug, Clone)]
pub struct PackedMask {
    words: Vec<u64>,
    len: usize,
}

impl PackedMask {
    pub fn pack(mask: &[bool]) -> Self {
        let mut words = vec![0u64; mask.len().div_ceil(64)];
        for (i, &b) in mask.iter().enumerate() {
            if b {
                words[i / 64] |= 1u64 << (i % 64);
            }
        }
        Self {
            words,
            len: mask.len(),
        }
    }

    pub fn unpack(&self) -> Vec<bool> {
        let mut mask = vec![false; self.len];
        for (i, slot) in mask.iter_mut().enumerate() {
            *slot = (self.words[i / 64] >> (i % 64)) & 1 == 1;
        }
        mask
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
}

#[derive(Debug, Clone)]
pub struct PlannedLayer {
    pub style: PerturbStyle,
    pub mask: PackedMask,
}

#[derive(Debug, Clone)]
pub struct PlannedRegion {
    pub local_params: HandwritingParams,
    pub ox: usize,
    pub oy: usize,
    pub rw: usize,
    pub rh: usize,
    pub mask: PackedMask,
}

#[derive(Debug, Clone)]
pub struct PagePlan {
    pub index: usize,
    pub width: usize,
    pub height: usize,
    pub background_uri: String,
    pub page_seed: u64,
    pub fill: [u8; 3],
    pub main_layers: Vec<PlannedLayer>,
    pub regions: Vec<PlannedRegion>,
    pub shapes: Vec<ShapeSpec>,
}

/// 每页独立的扰动种子：单独渲染第 N 页与全量渲染第 N 页必须一致。
pub fn mix_seed(seed: u64, page: usize) -> u64 {
    let mut z = seed ^ (page as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packed_mask_round_trip() {
        let mask: Vec<bool> = (0..130).map(|i| i % 3 == 0 || i % 7 == 0).collect();
        let packed = PackedMask::pack(&mask);
        assert_eq!(packed.len(), 130);
        assert_eq!(packed.unpack(), mask);
    }

    #[test]
    fn page_seed_differs_and_is_stable() {
        assert_eq!(mix_seed(42, 0), mix_seed(42, 0));
        assert_ne!(mix_seed(42, 0), mix_seed(42, 1));
        assert_ne!(mix_seed(42, 1), mix_seed(43, 1));
    }
}
