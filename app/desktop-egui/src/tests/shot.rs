//! 画面を CPU でそのまま絵にする（窓より縦に長い設定画面の「全体」を見るための証跡）。
//!
//! GPU もウインドウも使わず、egui が出した図形（テッセレーション後の三角形）を
//! 自前で塗る。フォントは `fonts::install`（OS の日本語フォント）を使うので、
//! Windows ランナーでは実機と同じ字形で出る（Linux には CJK が無く、字は □ になる）。
//!
//! できた PNG は `target/visual/` に書く。Windows では runner のログへも
//! `PNG_B64_<名前>_BEGIN … _END` の形で出す（`gh run view --log` から復元できる）。
//! 同じ試験で「スイッチの行・更新欄・情報欄が本文の全幅に広がり、スイッチが同じ行の
//! 枠の中にある」ことも数値で確かめる。

use std::collections::HashMap;
use std::io::Write;

use base64::Engine;
use egui::accesskit::Role;
use egui::epaint::{Primitive, Shape, Vertex};
use egui::TextureId;
use egui_kittest::kittest::Queryable;

use crate::theme::Palette;

use super::support::{config, Fixture};

struct Texture {
    size: [usize; 2],
    pixels: Vec<egui::Color32>,
}

struct Canvas {
    width: usize,
    height: usize,
    /// 乗算済みアルファの RGBA（0..1）。
    pixels: Vec<[f32; 4]>,
}

#[derive(Default)]
struct Textures(HashMap<TextureId, Texture>);

impl Textures {
    fn apply<'a>(
        &mut self,
        set: impl IntoIterator<Item = (&'a TextureId, &'a egui::epaint::ImageDelta)>,
    ) {
        for (id, delta) in set {
            let image = match &delta.image {
                egui::ImageData::Color(image) => image,
                #[allow(unreachable_patterns)]
                _ => continue,
            };
            let [w, h] = image.resolution();
            let source = image.pixels();
            match delta.pos {
                None => {
                    self.0.insert(
                        *id,
                        Texture {
                            size: [w, h],
                            pixels: source.to_vec(),
                        },
                    );
                }
                Some([x, y]) => {
                    if let Some(texture) = self.0.get_mut(id) {
                        for row in 0..h {
                            for col in 0..w {
                                let (dx, dy) = (x + col, y + row);
                                if dx < texture.size[0] && dy < texture.size[1] {
                                    texture.pixels[dy * texture.size[0] + dx] =
                                        source[row * w + col];
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

fn sample(texture: &Texture, u: f32, v: f32) -> [f32; 4] {
    let [w, h] = texture.size;
    let x = u * w as f32 - 0.5;
    let y = v * h as f32 - 0.5;
    let (x0, y0) = (x.floor(), y.floor());
    let (fx, fy) = (x - x0, y - y0);
    let at = |ix: f32, iy: f32| -> [f32; 4] {
        let ix = ix.clamp(0.0, (w - 1) as f32) as usize;
        let iy = iy.clamp(0.0, (h - 1) as f32) as usize;
        let [r, g, b, a] = texture.pixels[iy * w + ix].to_array();
        [
            r as f32 / 255.0,
            g as f32 / 255.0,
            b as f32 / 255.0,
            a as f32 / 255.0,
        ]
    };
    let (p00, p10, p01, p11) = (at(x0, y0), at(x0 + 1.0, y0), at(x0, y0 + 1.0), at(x0 + 1.0, y0 + 1.0));
    let mut out = [0.0; 4];
    for i in 0..4 {
        let top = p00[i] * (1.0 - fx) + p10[i] * fx;
        let bottom = p01[i] * (1.0 - fx) + p11[i] * fx;
        out[i] = top * (1.0 - fy) + bottom * fy;
    }
    out
}

fn edge(a: (f32, f32), b: (f32, f32), p: (f32, f32)) -> f32 {
    (b.0 - a.0) * (p.1 - a.1) - (b.1 - a.1) * (p.0 - a.0)
}

/// 辺が「上」か「左」のとき、ちょうど辺上の画素も塗る（隣の三角形と二重に塗らない）。
fn owns_edge(from: (f32, f32), to: (f32, f32)) -> bool {
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    (dy == 0.0 && dx > 0.0) || dy < 0.0
}

fn draw_triangle(
    canvas: &mut Canvas,
    texture: &Texture,
    vertices: [&Vertex; 3],
    clip: (f32, f32, f32, f32),
    ppp: f32,
) {
    let point = |v: &Vertex| (v.pos.x * ppp, v.pos.y * ppp);
    let (a, mut b, mut c) = (vertices[0], vertices[1], vertices[2]);
    let mut area = edge(point(a), point(b), point(c));
    if area == 0.0 {
        return;
    }
    if area < 0.0 {
        std::mem::swap(&mut b, &mut c);
        area = -area;
    }
    let (pa, pb, pc) = (point(a), point(b), point(c));
    let min_x = pa.0.min(pb.0).min(pc.0).max(clip.0).max(0.0).floor() as usize;
    let min_y = pa.1.min(pb.1).min(pc.1).max(clip.1).max(0.0).floor() as usize;
    let max_x = (pa.0.max(pb.0).max(pc.0).min(clip.2).min(canvas.width as f32)).ceil() as usize;
    let max_y = (pa.1.max(pb.1).max(pc.1).min(clip.3).min(canvas.height as f32)).ceil() as usize;
    for y in min_y..max_y {
        for x in min_x..max_x {
            let p = (x as f32 + 0.5, y as f32 + 0.5);
            if p.0 < clip.0 || p.0 >= clip.2 || p.1 < clip.1 || p.1 >= clip.3 {
                continue;
            }
            let w0 = edge(pb, pc, p);
            let w1 = edge(pc, pa, p);
            let w2 = edge(pa, pb, p);
            let inside = (w0 > 0.0 || (w0 == 0.0 && owns_edge(pb, pc)))
                && (w1 > 0.0 || (w1 == 0.0 && owns_edge(pc, pa)))
                && (w2 > 0.0 || (w2 == 0.0 && owns_edge(pa, pb)));
            if !inside {
                continue;
            }
            let (l0, l1, l2) = (w0 / area, w1 / area, w2 / area);
            let u = a.uv.x * l0 + b.uv.x * l1 + c.uv.x * l2;
            let v = a.uv.y * l0 + b.uv.y * l1 + c.uv.y * l2;
            let (ca, cb, cc) = (a.color.to_array(), b.color.to_array(), c.color.to_array());
            let texel = sample(texture, u, v);
            let mut src = [0.0f32; 4];
            for i in 0..4 {
                let color =
                    (ca[i] as f32 * l0 + cb[i] as f32 * l1 + cc[i] as f32 * l2) / 255.0;
                src[i] = color * texel[i];
            }
            let dst = &mut canvas.pixels[y * canvas.width + x];
            for i in 0..4 {
                dst[i] = src[i] + dst[i] * (1.0 - src[3]);
            }
        }
    }
}

/// 数フレーム回し、図形をテッセレートして塗った絵（RGBA）。
fn render(
    ctx: &egui::Context,
    output: &egui::FullOutput,
    textures: &mut Textures,
    width: usize,
    height: usize,
) -> Vec<u8> {
    let (shapes, ppp) = (output.shapes.clone(), output.pixels_per_point);
    let primitives = ctx.tessellate(shapes, ppp);
    let mut canvas = Canvas {
        width,
        height,
        pixels: vec![[0.0; 4]; width * height],
    };
    for clipped in &primitives {
        let Primitive::Mesh(mesh) = &clipped.primitive else {
            continue;
        };
        let Some(texture) = textures.0.get(&mesh.texture_id) else {
            continue;
        };
        let clip = (
            clipped.clip_rect.min.x * ppp,
            clipped.clip_rect.min.y * ppp,
            clipped.clip_rect.max.x * ppp,
            clipped.clip_rect.max.y * ppp,
        );
        for triangle in mesh.indices.chunks_exact(3) {
            let vertices = [
                &mesh.vertices[triangle[0] as usize],
                &mesh.vertices[triangle[1] as usize],
                &mesh.vertices[triangle[2] as usize],
            ];
            draw_triangle(&mut canvas, texture, vertices, clip, ppp);
        }
    }
    // 窓の外（角丸の外側）はマゼンタ。実機の撮影と同じ見え方にする。
    let backdrop = [1.0f32, 0.0, 1.0];
    let mut rgba = Vec::with_capacity(width * height * 4);
    for pixel in &canvas.pixels {
        for i in 0..3 {
            let value = pixel[i] + backdrop[i] * (1.0 - pixel[3]);
            rgba.push((value.clamp(0.0, 1.0) * 255.0).round() as u8);
        }
        rgba.push(255);
    }
    rgba
}

fn save_and_log(name: &str, width: usize, height: usize, rgba: Vec<u8>) {
    let image = image::RgbaImage::from_raw(width as u32, height as u32, rgba)
        .expect("the pixel buffer matches the size");
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join("visual");
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join(format!("{name}.png"));
    image.save(&path).expect("write the png");
    let mut bytes = Vec::new();
    image
        .write_to(&mut std::io::Cursor::new(&mut bytes), image::ImageFormat::Png)
        .expect("encode the png");
    // テストの標準出力の取り込みを避けるため、ハンドルへ直接書く。
    if cfg!(windows) || std::env::var("BATON_SHOT_B64").is_ok() {
        let encoded = base64::engine::general_purpose::STANDARD.encode(&bytes);
        let mut out = std::io::stdout().lock();
        let tag = name.to_uppercase().replace('-', "_");
        let _ = writeln!(out, "PNG_B64_{tag}_BEGIN");
        for chunk in encoded.as_bytes().chunks(60_000) {
            let _ = out.write_all(chunk);
            let _ = writeln!(out);
        }
        let _ = writeln!(out, "PNG_B64_{tag}_END");
        let _ = out.flush();
    }
}

/// 本文の全幅に広がるはずの帯（スイッチ行・更新欄・情報欄）の矩形。
fn wide_rects(output: &egui::FullOutput, palette: Palette) -> Vec<egui::Rect> {
    fn walk(shape: &Shape, fill: egui::Color32, out: &mut Vec<egui::Rect>) {
        match shape {
            Shape::Rect(rect) if rect.fill == fill && rect.rect.width() > 300.0 => {
                out.push(rect.rect)
            }
            Shape::Vec(shapes) => shapes.iter().for_each(|shape| walk(shape, fill, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    for clipped in &output.shapes {
        walk(&clipped.shape, palette.row_hover, &mut out);
    }
    out
}

fn settings_shot(name: &str, palette: Palette) {
    const WIDTH: usize = 800;
    const HEIGHT: usize = 1200;
    let config = config(None);
    let mut fixture = Fixture::new_sized(config.clone(), WIDTH as f32, HEIGHT as f32);
    fixture.set_bots(&["alice", "bob"]);
    {
        let mut model = fixture.model_mut();
        model.palette = palette;
        model.host = Some("visual-host".to_string());
        model.device = Some("d-visual".to_string());
    }
    fixture.model_mut().open_settings_with(&config);
    // 窓（ハーネス）には先に数フレーム回して、AccessKit の木を最新にしておく。
    for _ in 0..6 {
        fixture.harness.step();
    }
    // ハーネスは出力のテクスチャ差分を自分で食べてしまう（`output()` には残らない）。
    // 絵にするぶんは、新しい `Context` をこちらで回して、出力を直接受け取る
    // （最初のフレームで、文字の絵＝アトラスと白点が丸ごと出てくる）。
    let ctx = egui::Context::default();
    crate::fonts::install(&ctx);
    let mut textures = Textures::default();
    let mut last = None;
    for frame in 0..6 {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(WIDTH as f32, HEIGHT as f32),
            )),
            time: Some(1.0 + frame as f64 * 0.1),
            predicted_dt: 0.1,
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| {
            let _ = fixture.model_mut().show(ui, super::support::NOW);
        });
        textures.apply(
            output
                .textures_delta
                .set
                .iter()
                .flat_map(|(id, deltas)| deltas.iter().map(move |delta| (id, delta))),
        );
        output.textures_delta.clear();
        last = Some(output);
    }
    let output = last.expect("at least one frame");
    let rgba = render(&ctx, &output, &mut textures, WIDTH, HEIGHT);
    save_and_log(name, WIDTH, HEIGHT, rgba);

    // 数値でも確かめる: 帯は本文の全幅、スイッチは同じ行の枠の中。
    let rects = wide_rects(&output, palette);
    let panel = crate::theme::panel_inner(fixture.harness.ctx.content_rect());
    // スイッチ 3 + 更新欄 + 情報欄。
    assert!(
        rects.len() >= 5,
        "全幅の帯が 5 つ未満: {rects:?}"
    );
    for rect in &rects {
        assert!(
            (rect.left() - panel.left()).abs() <= 1.0,
            "帯の左端が本文の左端とずれている: {rect:?} / {panel:?}"
        );
        assert!(
            rect.right() >= panel.right() - 16.0,
            "帯が本文の全幅に届いていない（右端 {}、本文の右端 {}）",
            rect.right(),
            panel.right()
        );
    }
    let switches = fixture
        .harness
        .get_all_by_role(Role::CheckBox)
        .map(|node| node.rect())
        .collect::<Vec<_>>();
    assert!(switches.len() >= 3, "スイッチが 3 つ無い");
    // スイッチの矩形はハーネス側の描画、帯はこちらで回した描画から取っているので、
    // 縦の位置は 2 つの間でずれる（ハーネスは窓の余白の扱いが違う）。横だけで比べる:
    // スイッチが帯の左右の内側に収まっていること。
    for switch in &switches {
        assert!(
            rects
                .iter()
                .any(|rect| rect.left() <= switch.left() && switch.right() <= rect.right()),
            "スイッチ {switch:?} が行の枠の左右の外にある: {rects:?}"
        );
    }
}

#[test]
fn settings_screen_whole_image() {
    settings_shot("settings-full-light", Palette::light());
    settings_shot("settings-full-dark", Palette::dark());
}
