//! QR コードからペアリング URI を取り出す。
//!
//! DS Bot 純正 GUI は phone 用のペアリング情報を QR でしか出さない（コードの有効期限は 5 分）。
//! 画像はクリップボード（arboard）かファイルから取り、rqrr でデコードする。

use anyhow::{bail, Context, Result};

use crate::lang;
use std::path::Path;

/// 画像バイト列（PNG/JPEG）から `dsbot://pair?...` を取り出す。
pub fn uri_from_image_bytes(bytes: &[u8]) -> Result<String> {
    let image = image::load_from_memory(bytes).context(lang::t("qr.image_read_failed"))?;
    let luma = image.to_luma8();
    let (width, height) = (luma.width() as usize, luma.height() as usize);
    uri_from_luma(width, height, luma.as_raw())
}

/// 画像ファイルから取り出す。
pub fn uri_from_file(path: &Path) -> Result<String> {
    let bytes = std::fs::read(path)
        .with_context(|| lang::tf("qr.image_open_failed", &[&path.display().to_string()]))?;
    uri_from_image_bytes(&bytes)
}

/// クリップボードの画像から取り出す。
#[cfg(not(windows))]
pub fn uri_from_clipboard() -> Result<String> {
    let mut clipboard =
        arboard::Clipboard::new().context(lang::t("qr.clipboard_unavailable"))?;
    if let Ok(text) = clipboard.get_text() {
        let trimmed = text.trim();
        if trimmed.starts_with("dsbot:") {
            return Ok(trimmed.to_string());
        }
    }
    let image = clipboard
        .get_image()
        .context(lang::t("qr.clipboard_no_image"))?;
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

/// クリップボードの画像から取り出す（Windows）。
/// arboard は CF_DIBV5 を変換できないので、生の DIB を自前で読む。
#[cfg(windows)]
pub fn uri_from_clipboard() -> Result<String> {
    if let Ok(mut clipboard) = arboard::Clipboard::new() {
        if let Ok(text) = clipboard.get_text() {
            let trimmed = text.trim();
            if trimmed.starts_with("dsbot:") {
                return Ok(trimmed.to_string());
            }
        }
    }
    match crate::clipboard_win::read_image_luma() {
        Ok(Some(bitmap)) => uri_from_luma(bitmap.width, bitmap.height, &bitmap.luma),
        Ok(None) => Err(crate::clipboard_win::describe_missing()),
        Err(error) => Err(error),
    }
}

/// グレースケール画素から QR を探し、`dsbot://pair` の文字列を返す。
///
/// 画面の小さい QR（1 マス 2〜3px 程度）は等倍では rqrr が grid を検出できない。
/// その場合は 2 倍・3 倍に拡大して再試行する（nearest と Lanczos の両方）。
pub fn uri_from_luma(width: usize, height: usize, luma: &[u8]) -> Result<String> {
    if width == 0 || height == 0 || luma.len() < width * height {
        bail!("{}", lang::t("qr.image_size_invalid"));
    }
    let mut last_error: Option<anyhow::Error> = None;
    for attempt in attempts() {
        match decode_with(width, height, luma, attempt) {
            Ok(uri) => return Ok(uri),
            Err(error) => last_error = Some(error),
        }
    }
    Err(last_error.unwrap_or_else(|| anyhow::anyhow!(lang::t("qr.not_found"))))
}

/// 試す順番: 等倍 → 2倍 nearest → 3倍 nearest → 2倍 Lanczos → 3倍 Lanczos。
fn attempts() -> Vec<Scale> {
    vec![
        Scale { factor: 1, lanczos: false },
        Scale { factor: 2, lanczos: false },
        Scale { factor: 3, lanczos: false },
        Scale { factor: 2, lanczos: true },
        Scale { factor: 3, lanczos: true },
    ]
}

#[derive(Clone, Copy, Debug)]
struct Scale {
    factor: u32,
    lanczos: bool,
}

fn decode_with(width: usize, height: usize, luma: &[u8], scale: Scale) -> Result<String> {
    let (w, h, pixels) = if scale.factor == 1 {
        (width, height, luma.to_vec())
    } else {
        let gray = image::GrayImage::from_raw(width as u32, height as u32, luma.to_vec())
            .context(lang::t("qr.image_size_invalid"))?;
        let filter = if scale.lanczos {
            image::imageops::FilterType::Lanczos3
        } else {
            image::imageops::FilterType::Nearest
        };
        let scaled = image::imageops::resize(
            &gray,
            (width as u32) * scale.factor,
            (height as u32) * scale.factor,
            filter,
        );
        (scaled.width() as usize, scaled.height() as usize, scaled.into_raw())
    };

    let mut prepared = rqrr::PreparedImage::prepare_from_greyscale(w, h, |x, y| pixels[y * w + x]);
    let grids = prepared.detect_grids();
    if grids.is_empty() {
        bail!("{}", lang::t("qr.not_found"));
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
    bail!("{}", lang::t("qr.not_pair_uri"))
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

    /// 実物と同じ「1 マス約 3px で等倍では読めない」ダミー QR（e2e の fixture と同一）。
    const SMALL_QR_PNG: &[u8] = include_bytes!("../../e2e/fixtures/small-qr-192.png");

    #[test]
    fn decodes_small_qr_that_fails_at_native_scale() {
        // 等倍では grid が出ない（＝このテストが守っている性質）。
        let image = image::load_from_memory(SMALL_QR_PNG).expect("png");
        let luma = image.to_luma8();
        let (w, h) = (luma.width() as usize, luma.height() as usize);
        let native = decode_with(w, h, luma.as_raw(), Scale { factor: 1, lanczos: false });
        assert!(native.is_err(), "this fixture must not decode at 1x");

        let uri = uri_from_image_bytes(SMALL_QR_PNG).expect("decode with upscaling");
        assert!(uri.starts_with("dsbot://pair?"), "uri: {uri}");
        let offer = crate::uri::parse_pairing_uri(&uri).expect("parse");
        assert_eq!(offer.code, "QRTESTCODE123");
        assert_eq!(offer.host_device_id, "d-qqj_9wO1CyKX9PbhNQj3JA");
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
