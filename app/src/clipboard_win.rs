//! Windows のクリップボードから DIB を取り出す。
//!
//! Win+Shift+S は CF_DIBV5（BITMAPV5HEADER + 32bpp BGRA）で置く。arboard は
//! これを読めないため、生の DIB をそのまま受け取って自前で解析する。

#![cfg(windows)]

use anyhow::{Context, Result};

use crate::dib;

const CF_DIB: u32 = 8;
const CF_DIBV5: u32 = 17;

/// クリップボードの DIB（V5 → 旧 DIB の順）を取る。
/// 画像が無いときは `Ok(None)`、形式はあるが読めないときはエラー。
pub fn read_dib() -> Result<Option<Vec<u8>>> {
    let v5 = clipboard_win::raw::register_format("CF_DIBV5")
        .map(|format| format.get())
        .unwrap_or(CF_DIBV5);
    // raw::get は open 済みのクリップボードを要求する（高レベル API は内部で開く）。
    if clipboard_win::raw::open().is_err() {
        return Ok(None);
    }
    let mut found: Option<Vec<u8>> = None;
    for format in [v5, CF_DIB] {
        if !clipboard_win::raw::is_format_avail(format) {
            continue;
        }
        let Some(size) = clipboard_win::raw::size(format) else {
            continue;
        };
        if size.get() < 40 {
            continue;
        }
        let mut buffer = vec![0u8; size.get()];
        if let Ok(read) = clipboard_win::raw::get(format, &mut buffer) {
            buffer.truncate(read);
            if buffer.len() >= 40 {
                found = Some(buffer);
                break;
            }
        }
    }
    let _ = clipboard_win::raw::close();
    Ok(found)
}

/// クリップボードの画像を輝度にする。画像が無ければ `Ok(None)`。
pub fn read_image_luma() -> Result<Option<dib::Bitmap>> {
    let Some(bytes) = read_dib()? else {
        return Ok(None);
    };
    let bitmap = dib::decode_dib(&bytes).context("クリップボードの画像を変換できませんでした")?;
    Ok(Some(bitmap))
}

/// CF_BITMAP しか無い場合の案内（GetDIBits は未実装）。
pub fn bitmap_only_hint() -> anyhow::Error {
    anyhow::anyhow!(
        "クリップボードの画像を変換できませんでした（CF_BITMAP 形式）。\
         スクリーンショットを撮り直すか、QR の画像をファイルに保存して `pair --qr <パス>` を使ってください"
    )
}

/// 何も無いときの案内。
pub fn missing_hint() -> anyhow::Error {
    anyhow::anyhow!("クリップボードに画像がありません（QR のスクショをコピーしてください）")
}

/// クリップボードの状態を見て、適切なエラーを返す（診断用）。
pub fn describe_missing() -> anyhow::Error {
    if clipboard_win::raw::is_format_avail(2) {
        return bitmap_only_hint();
    }
    if clipboard_win::raw::is_format_avail(CF_DIB) {
        return anyhow::anyhow!("クリップボードの画像を変換できませんでした（CF_DIB を読めません）");
    }
    missing_hint()
}
