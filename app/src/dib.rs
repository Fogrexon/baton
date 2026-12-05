//! Windows のクリップボードが置く DIB（BITMAPINFOHEADER / V4 / V5）を輝度に変換する。
//!
//! Win+Shift+S は CF_DIBV5（BITMAPV5HEADER + 32bpp BGRA）で画像を置く。arboard は
//! これを変換できず「画像がありません」になっていたため、自前で読む。
//! 解析は純粋関数にして、固定バイト列のテストで確かめる（Windows 以外でも動く）。

use anyhow::{bail, Context, Result};

/// 変換結果（グレースケール）。
pub struct Bitmap {
    pub width: usize,
    pub height: usize,
    pub luma: Vec<u8>,
}

const BI_RGB: u32 = 0;
const BI_BITFIELDS: u32 = 3;

/// DIB のバイト列（BITMAPINFOHEADER から画素まで、ファイルヘッダ無し）を輝度にする。
pub fn decode_dib(bytes: &[u8]) -> Result<Bitmap> {
    if bytes.len() < 40 {
        bail!("DIB のヘッダが短すぎます（{} バイト）", bytes.len());
    }
    let header_size = u32::from_le_bytes(bytes[0..4].try_into().unwrap()) as usize;
    if header_size < 40 || header_size > bytes.len() {
        bail!("DIB のヘッダサイズが不正です: {header_size}");
    }
    let width = i32::from_le_bytes(bytes[4..8].try_into().unwrap());
    let height_field = i32::from_le_bytes(bytes[8..12].try_into().unwrap());
    let bit_count = u16::from_le_bytes(bytes[14..16].try_into().unwrap());
    let compression = u32::from_le_bytes(bytes[16..20].try_into().unwrap());

    if width <= 0 {
        bail!("DIB の幅が不正です: {width}");
    }
    let top_down = height_field < 0;
    let height = height_field.unsigned_abs() as usize;
    if height == 0 {
        bail!("DIB の高さが不正です");
    }
    if compression != BI_RGB && compression != BI_BITFIELDS {
        bail!("未対応の DIB 圧縮です: {compression}");
    }

    // マスク（BI_BITFIELDS / V4 / V5）。
    let mut masks = [0u32; 4];
    let mut offset = header_size;
    if compression == BI_BITFIELDS || header_size >= 108 {
        if header_size >= 108 {
            for (index, mask) in masks.iter_mut().enumerate().take(4) {
                let start = 40 + index * 4;
                *mask = u32::from_le_bytes(bytes[start..start + 4].try_into().unwrap());
            }
        } else {
            if bytes.len() < header_size + 12 {
                bail!("DIB のマスクがありません");
            }
            for (index, mask) in masks.iter_mut().enumerate().take(3) {
                let start = header_size + index * 4;
                *mask = u32::from_le_bytes(bytes[start..start + 4].try_into().unwrap());
            }
            offset = header_size + 12;
        }
    }
    if masks[0] == 0 && masks[1] == 0 && masks[2] == 0 {
        // マスク無しは BGR(A) 並びとみなす。
        masks = [0x00ff_0000, 0x0000_ff00, 0x0000_00ff, 0xff00_0000];
    }
    if bit_count == 16 && masks[3] == 0 {
        masks[3] = 0;
    }

    let pixel_offset = match bit_count {
        32 | 24 => {
            if compression == BI_BITFIELDS && header_size == 40 {
                offset
            } else {
                header_size
            }
        }
        8 => {
            // パレット（256 色 × 4 バイト）。
            let palette = 256 * 4;
            header_size + palette
        }
        16 => header_size.max(offset),
        other => bail!("未対応のビット深度です: {other}"),
    };
    if pixel_offset > bytes.len() {
        bail!("DIB の画素がありません（オフセット {pixel_offset}, 長さ {}）", bytes.len());
    }

    let stride = ((width as usize * bit_count as usize + 31) / 32) * 4;
    if bytes.len() < pixel_offset + stride * height {
        bail!(
            "DIB の画素が足りません（必要 {} バイト, 実際 {} バイト）",
            pixel_offset + stride * height,
            bytes.len()
        );
    }

    let mut rgba = Vec::with_capacity(width as usize * height);
    for row in 0..height {
        let source_row = if top_down { row } else { height - 1 - row };
        let start = pixel_offset + source_row * stride;
        for x in 0..width as usize {
            let pixel = &bytes[start..];
            let (r, g, b, a) = match bit_count {
                32 => {
                    let value = u32::from_le_bytes(pixel[x * 4..x * 4 + 4].try_into().unwrap());
                    (
                        shift_mask(value, masks[0]),
                        shift_mask(value, masks[1]),
                        shift_mask(value, masks[2]),
                        if masks[3] != 0 { shift_mask(value, masks[3]) } else { 255 },
                    )
                }
                24 => {
                    let p = &pixel[x * 3..x * 3 + 3];
                    (p[2], p[1], p[0], 255)
                }
                16 => {
                    let value = u16::from_le_bytes(pixel[x * 2..x * 2 + 2].try_into().unwrap()) as u32;
                    (
                        shift_mask(value, masks[0]),
                        shift_mask(value, masks[1]),
                        shift_mask(value, masks[2]),
                        if masks[3] != 0 { shift_mask(value, masks[3]) } else { 255 },
                    )
                }
                8 => {
                    let index = pixel[x] as usize;
                    let base = header_size + index * 4;
                    if base + 3 > bytes.len() {
                        bail!("DIB のパレットが足りません");
                    }
                    (bytes[base + 2], bytes[base + 1], bytes[base], 255)
                }
                _ => unreachable!(),
            };
            rgba.push((r, g, b, a));
        }
    }

    // alpha が全て 0 の画像は不透明として扱う（Windows の一部ツール）。
    if rgba.iter().all(|pixel| pixel.3 == 0) {
        for pixel in rgba.iter_mut() {
            pixel.3 = 255;
        }
    }

    let mut luma = Vec::with_capacity(rgba.len());
    for (r, g, b, a) in rgba {
        let alpha = a as f32 / 255.0;
        let y = (0.2126 * r as f32 + 0.7152 * g as f32 + 0.0722 * b as f32) * alpha
            + 255.0 * (1.0 - alpha);
        luma.push(y.clamp(0.0, 255.0) as u8);
    }

    Ok(Bitmap {
        width: width as usize,
        height,
        luma,
    })
}

/// マスクから 0..255 に正規化した値を取り出す。
fn shift_mask(value: u32, mask: u32) -> u8 {
    if mask == 0 {
        return 0;
    }
    let shift = mask.trailing_zeros();
    let max = mask >> shift;
    let raw = (value & mask) >> shift;
    if max == 0 {
        return 0;
    }
    ((raw as u64 * 255) / max as u64) as u8
}

/// CF_BITMAP（GDI ビットマップ）を GetDIBits で 32bpp にして渡すための補助。
/// Windows 以外では使わない。
pub fn dib_from_bitmap_bits(width: usize, height: usize, bottom_up_bgra: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(40 + bottom_up_bgra.len());
    out.extend_from_slice(&40u32.to_le_bytes()); // biSize
    out.extend_from_slice(&(width as i32).to_le_bytes());
    out.extend_from_slice(&(height as i32).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // biPlanes
    out.extend_from_slice(&32u16.to_le_bytes()); // biBitCount
    out.extend_from_slice(&BI_RGB.to_le_bytes());
    out.extend_from_slice(&((width * height * 4) as u32).to_le_bytes());
    out.extend_from_slice(&2835i32.to_le_bytes());
    out.extend_from_slice(&2835i32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(bottom_up_bgra);
    out
}

/// DIB を読み、ペアリング URI を取り出す（クリップボードのバイト列から）。
pub fn uri_from_dib(bytes: &[u8]) -> Result<String> {
    let bitmap = decode_dib(bytes).context("クリップボードの画像を変換できませんでした")?;
    crate::qr::uri_from_luma(bitmap.width, bitmap.height, &bitmap.luma)
        .context("クリップボードの画像から QR を読み取れませんでした")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 2x2 の 32bpp BGRA（下から上の行順）。左上=赤, 右上=緑, 左下=青, 右下=白。
    fn tiny_v5() -> Vec<u8> {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&124u32.to_le_bytes()); // bV5Size
        bytes.extend_from_slice(&2i32.to_le_bytes());
        bytes.extend_from_slice(&2i32.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&32u16.to_le_bytes());
        bytes.extend_from_slice(&BI_BITFIELDS.to_le_bytes());
        bytes.extend_from_slice(&16u32.to_le_bytes());
        bytes.extend_from_slice(&0i32.to_le_bytes());
        bytes.extend_from_slice(&0i32.to_le_bytes());
        bytes.extend_from_slice(&0u32.to_le_bytes());
        bytes.extend_from_slice(&0u32.to_le_bytes());
        bytes.extend_from_slice(&0x00ff_0000u32.to_le_bytes()); // R
        bytes.extend_from_slice(&0x0000_ff00u32.to_le_bytes()); // G
        bytes.extend_from_slice(&0x0000_00ffu32.to_le_bytes()); // B
        bytes.extend_from_slice(&0xff00_0000u32.to_le_bytes()); // A
        bytes.resize(124, 0);
        // 下の行（左=青 0,0,255,255 / 右=白）
        bytes.extend_from_slice(&[255, 0, 0, 255, 255, 255, 255, 255]);
        // 上の行（左=赤 / 右=緑）
        bytes.extend_from_slice(&[0, 0, 255, 255, 0, 255, 0, 255]);
        bytes
    }

    #[test]
    fn decodes_v5_top_and_bottom_rows() {
        let bitmap = decode_dib(&tiny_v5()).expect("decode");
        assert_eq!((bitmap.width, bitmap.height), (2, 2));
        // 上の行 = 赤, 緑
        assert!(bitmap.luma[0] < 120, "red luma {}", bitmap.luma[0]);
        assert!(bitmap.luma[1] > 150, "green luma {}", bitmap.luma[1]);
        // 下の行 = 青, 白
        assert!(bitmap.luma[2] < 120, "blue luma {}", bitmap.luma[2]);
        assert!(bitmap.luma[3] > 240, "white luma {}", bitmap.luma[3]);
    }

    #[test]
    fn negative_height_is_top_down() {
        let mut bytes = tiny_v5();
        bytes[8..12].copy_from_slice(&(-2i32).to_le_bytes());
        let bitmap = decode_dib(&bytes).expect("decode");
        // 先頭の行がそのまま上になる（赤, 緑）
        assert!(bitmap.luma[0] < 120);
        assert!(bitmap.luma[1] > 150);
    }

    #[test]
    fn all_zero_alpha_is_treated_as_opaque() {
        let mut bytes = tiny_v5();
        for pixel in bytes[124..].chunks_exact_mut(4) {
            pixel[3] = 0;
        }
        let bitmap = decode_dib(&bytes).expect("decode");
        // 透明扱いになると全部 255 になる。赤は暗いまま = 不透明として扱えている。
        assert!(bitmap.luma[0] < 120);
    }

    #[test]
    fn reads_24bpp_rgb_rows() {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&40u32.to_le_bytes());
        bytes.extend_from_slice(&2i32.to_le_bytes());
        bytes.extend_from_slice(&1i32.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&24u16.to_le_bytes());
        bytes.extend_from_slice(&BI_RGB.to_le_bytes());
        bytes.extend_from_slice(&8u32.to_le_bytes());
        bytes.extend_from_slice(&0i32.to_le_bytes());
        bytes.extend_from_slice(&0i32.to_le_bytes());
        bytes.extend_from_slice(&0u32.to_le_bytes());
        bytes.extend_from_slice(&0u32.to_le_bytes());
        // 1 行（下から上なのでこの 1 行が上）: 黒, 白 + パディング 2 バイト
        bytes.extend_from_slice(&[0, 0, 0, 255, 255, 255, 0, 0]);
        let bitmap = decode_dib(&bytes).expect("decode");
        assert_eq!((bitmap.width, bitmap.height), (2, 1));
        assert!(bitmap.luma[0] < 10);
        assert!(bitmap.luma[1] > 245);
    }

    #[test]
    fn rejects_short_or_broken_headers() {
        assert!(decode_dib(&[0u8; 10]).is_err());
        let mut bytes = tiny_v5();
        bytes[0..4].copy_from_slice(&8u32.to_le_bytes());
        assert!(decode_dib(&bytes).is_err());
    }
}
