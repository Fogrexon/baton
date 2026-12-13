//! OS のフォントから日本語・中国語（簡体字）のグリフを探して egui に渡す。
//!
//! 同梱はしない（インストーラが +20〜30MB になるため）。見つからない場合は
//! 画面に警告を出し、同梱に切り替える判断材料にする。

use std::sync::Arc;

const JA: &[&str] = &[
    "Yu Gothic UI",
    "Yu Gothic",
    "Meiryo",
    "Hiragino Sans",
    "Hiragino Kaku Gothic ProN",
    "Noto Sans CJK JP",
    "Noto Sans JP",
    "Source Han Sans JP",
    "IPAPGothic",
];
const ZH: &[&str] = &[
    "Microsoft YaHei",
    "PingFang SC",
    "Noto Sans CJK SC",
    "Noto Sans SC",
    "Source Han Sans SC",
    "WenQuanYi Micro Hei",
    "Noto Sans CJK JP",
];

#[derive(Clone, Debug, Default)]
pub struct FontReport {
    pub japanese: Option<String>,
    pub chinese: Option<String>,
    pub note: Option<String>,
}

impl FontReport {
    pub fn ok(&self) -> bool {
        self.japanese.is_some() || self.chinese.is_some()
    }
}

struct Loaded {
    faces: Vec<(String, Vec<u8>)>,
    report: FontReport,
}

fn find_face(db: &fontdb::Database, candidates: &[&str]) -> Option<(String, Vec<u8>)> {
    for name in candidates {
        let query = fontdb::Query {
            families: &[fontdb::Family::Name(name)],
            weight: fontdb::Weight::NORMAL,
            stretch: fontdb::Stretch::Normal,
            style: fontdb::Style::Normal,
        };
        let Some(id) = db.query(&query) else {
            continue;
        };
        let bytes = db.with_face_data(id, |data, _index| data.to_vec());
        if let Some(bytes) = bytes {
            return Some(((*name).to_string(), bytes));
        }
    }
    None
}

fn load() -> Loaded {
    let mut db = fontdb::Database::new();
    db.load_system_fonts();
    let japanese = find_face(&db, JA);
    let chinese = find_face(&db, ZH);
    let mut faces = Vec::new();
    let mut report = FontReport::default();
    if let Some((name, bytes)) = &japanese {
        report.japanese = Some(name.clone());
        faces.push((format!("cjk-ja:{name}"), bytes.clone()));
    }
    if let Some((name, bytes)) = &chinese {
        report.chinese = Some(name.clone());
        // 同じフェイスを二重に積まない。
        if report.japanese.as_deref() != Some(name.as_str()) {
            faces.push((format!("cjk-zh:{name}"), bytes.clone()));
        }
    }
    if faces.is_empty() {
        report.note = Some(crate::text::t("fonts.missing").to_string());
    }
    Loaded { faces, report }
}

/// egui に登録する。戻り値は見つかったフォントの報告。
pub fn install(ctx: &egui::Context) -> FontReport {
    let loaded = load();
    if loaded.faces.is_empty() {
        return loaded.report;
    }
    // OS のフォントは行送りの上が広く、文字のインクが枠の中心より ~0.18em 上に出る
    // （Yu Gothic UI / Noto Sans CJK で実測）。字を少し下げて、ボタン・入力欄・行・
    // チップ・アバターのどこでも視覚的に中央へ来るようにする。
    const INK_SHIFT: f32 = 0.18;
    let mut fonts = egui::FontDefinitions::default();
    let mut names = Vec::new();
    for (index, (_name, bytes)) in loaded.faces.into_iter().enumerate() {
        let key = format!("cjk-{index}");
        fonts
            .font_data
            .insert(
                key.clone(),
                Arc::new(
                    egui::FontData::from_owned(bytes).tweak(egui::FontTweak {
                        y_offset_factor: INK_SHIFT,
                        ..Default::default()
                    }),
                ),
            );
        names.push(key);
    }
    for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
        if let Some(list) = fonts.families.get_mut(&family) {
            // 先頭に置いて、CJK のグリフを優先して引かせる。
            for (offset, name) in names.iter().enumerate() {
                list.insert(offset, name.clone());
            }
        }
    }
    ctx.set_fonts(fonts);
    loaded.report
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn candidates_are_not_empty() {
        assert!(!JA.is_empty());
        assert!(!ZH.is_empty());
        assert!(JA.iter().any(|name| name.contains("Gothic") || name.contains("CJK")));
        assert!(ZH.iter().any(|name| name.contains("YaHei") || name.contains("CJK")));
    }
}
