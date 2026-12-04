//! QR コードからペアリング URI を取り出す。
//!
//! DS Bot 純正 GUI は phone 用のペアリング情報を QR でしか出さない（コードの有効期限は 5 分）。
//! 画像はクリップボード（arboard）かファイルから取り、rqrr でデコードする。

use anyhow::{bail, Context, Result};
use std::path::Path;

/// 画像バイト列（PNG/JPEG）から `dsbot://pair?...` を取り出す。
pub fn uri_from_image_bytes(bytes: &[u8]) -> Result<String> {
    let image = image::load_from_memory(bytes).context("画像を読み込めません")?;
    let luma = image.to_luma8();
    let (width, height) = (luma.width() as usize, luma.height() as usize);
    uri_from_luma(width, height, luma.as_raw())
}

/// 画像ファイルから取り出す。
pub fn uri_from_file(path: &Path) -> Result<String> {
    let bytes = std::fs::read(path)
        .with_context(|| format!("画像を開けません: {}", path.display()))?;
    uri_from_image_bytes(&bytes)
}

/// クリップボードの画像から取り出す。
pub fn uri_from_clipboard() -> Result<String> {
    let mut clipboard =
        arboard::Clipboard::new().context("クリップボードを使えません（DISPLAY が無い？）")?;
    if let Ok(text) = clipboard.get_text() {
        let trimmed = text.trim();
        if trimmed.starts_with("dsbot:") {
            return Ok(trimmed.to_string());
        }
    }
    let image = clipboard
        .get_image()
        .context("クリップボードに画像がありません（QR のスクショをコピーしてください）")?;
    let width = image.width;
    let height = image.height;
    let mut luma = Vec::with_capacity(width * height);
    for pixel in image.bytes.chunks_exact(4) {
        let r = pixel[0] as f32;
        let g = pixel[1] as f32;
        let b = pixel[2] as f32;
        let a = pixel[3] as f32 / 255.0;
        // 透過 PNG は白背景に合成してから輝度にする。
        let y = (0.2126 * r + 0.7152 * g + 0.0722 * b) * a + 255.0 * (1.0 - a);
        luma.push(y.clamp(0.0, 255.0) as u8);
    }
    uri_from_luma(width, height, &luma)
}

/// グレースケール画素から QR を探し、`dsbot://pair` の文字列を返す。
pub fn uri_from_luma(width: usize, height: usize, luma: &[u8]) -> Result<String> {
    if width == 0 || height == 0 || luma.len() < width * height {
        bail!("画像の大きさが不正です");
    }
    let mut prepared = rqrr::PreparedImage::prepare_from_greyscale(width, height, |x, y| {
        luma[y * width + x]
    });
    let grids = prepared.detect_grids();
    if grids.is_empty() {
        bail!("QR コードが見つかりません");
    }
    for grid in grids {
        let Ok((_meta, content)) = grid.decode() else {
            continue;
        };
        let text = content.trim();
        if text.starts_with("dsbot:") {
            return Ok(text.to_string());
        }
    }
    bail!("QR は読めましたが dsbot://pair ではありません")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// テスト用に固定で同梱した QR 画像（`dsbot://pair?...` を符号化したもの）。
    /// 生成方法は tests/data/README.md を参照。
    const FIXED_QR_PNG: &[u8] = include_bytes!("../tests/data/pair-qr.png");
    const FIXED_URI: &str = "dsbot://pair?v=1&server=wss%3A%2F%2Frelay.example%2Fsecret%2Fv1%2Flink&host=d-qqj_9wO1CyKX9PbhNQj3JA&key=B6N8vBQgk8i3VdwbEOhstCY3StFqqFPtC9_AsrhtHHw&code=QRTESTCODE123&name=%E3%83%86%E3%82%B9%E3%83%88%E6%A9%9F";

    #[test]
    fn decodes_fixed_qr_image_to_uri() {
        let uri = uri_from_image_bytes(FIXED_QR_PNG).expect("decode");
        assert_eq!(uri, FIXED_URI);
        // 取り出した URI は既存のパーサで検証できること。
        let offer = crate::uri::parse_pairing_uri(&uri).expect("parse");
        assert_eq!(offer.host_device_id, "d-qqj_9wO1CyKX9PbhNQj3JA");
        assert_eq!(offer.code, "QRTESTCODE123");
    }

    #[test]
    fn rejects_image_without_qr() {
        // 白一色の 32x32 PNG。
        let mut image = image::GrayImage::new(32, 32);
        for pixel in image.pixels_mut() {
            *pixel = image::Luma([255]);
        }
        let mut bytes = Vec::new();
        image::DynamicImage::ImageLuma8(image)
            .write_to(&mut std::io::Cursor::new(&mut bytes), image::ImageFormat::Png)
            .unwrap();
        assert!(uri_from_image_bytes(&bytes).is_err());
    }
}
