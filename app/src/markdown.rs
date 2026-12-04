//! 返信の Markdown を最小限だけ描くためのパーサ。
//!
//! 見出し・箇条書き・番号付き・コードブロック・引用・段落と、
//! インライン（`code` / **bold** / [link](url)）だけを扱う。
//! 外部クレートに依存せず、描画は egui 側で行う。

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block {
    Heading { level: u8, text: String },
    Bullet { depth: u8, text: String },
    Numbered { number: String, text: String },
    Code { lang: String, text: String },
    Quote(String),
    Paragraph(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Inline {
    Text(String),
    Code(String),
    Bold(String),
    Link { label: String, url: String },
}

pub fn parse(input: &str) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut paragraph = String::new();
    let mut code: Option<(String, String)> = None;

    for raw in input.lines() {
        if let Some((lang, body)) = code.as_mut() {
            if raw.trim_start().starts_with("```") {
                blocks.push(Block::Code {
                    lang: std::mem::take(lang),
                    text: body.trim_end_matches('\n').to_string(),
                });
                code = None;
            } else {
                body.push_str(raw);
                body.push('\n');
            }
            continue;
        }
        let trimmed = raw.trim_end();
        let indent = raw.len() - raw.trim_start().len();
        if trimmed.trim_start().starts_with("```") {
            flush_paragraph(&mut blocks, &mut paragraph);
            let lang = trimmed.trim_start().trim_start_matches("```").trim();
            code = Some((lang.to_string(), String::new()));
            continue;
        }
        if trimmed.trim().is_empty() {
            flush_paragraph(&mut blocks, &mut paragraph);
            continue;
        }
        let line = trimmed.trim_start();
        if let Some((level, text)) = heading(line) {
            flush_paragraph(&mut blocks, &mut paragraph);
            blocks.push(Block::Heading { level, text });
            continue;
        }
        if let Some(text) = line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")) {
            flush_paragraph(&mut blocks, &mut paragraph);
            let depth = (indent / 2).min(4) as u8;
            blocks.push(Block::Bullet {
                depth,
                text: text.to_string(),
            });
            continue;
        }
        if let Some((number, text)) = numbered(line) {
            flush_paragraph(&mut blocks, &mut paragraph);
            blocks.push(Block::Numbered { number, text });
            continue;
        }
        if let Some(text) = line.strip_prefix("> ") {
            flush_paragraph(&mut blocks, &mut paragraph);
            blocks.push(Block::Quote(text.to_string()));
            continue;
        }
        if !paragraph.is_empty() {
            paragraph.push('\n');
        }
        paragraph.push_str(line);
    }
    if let Some((lang, body)) = code {
        blocks.push(Block::Code {
            lang,
            text: body.trim_end_matches('\n').to_string(),
        });
    }
    flush_paragraph(&mut blocks, &mut paragraph);
    blocks
}

fn flush_paragraph(blocks: &mut Vec<Block>, paragraph: &mut String) {
    let text = paragraph.trim();
    if !text.is_empty() {
        blocks.push(Block::Paragraph(text.to_string()));
    }
    paragraph.clear();
}

fn heading(line: &str) -> Option<(u8, String)> {
    let hashes = line.chars().take_while(|c| *c == '#').count();
    if hashes == 0 || hashes > 6 {
        return None;
    }
    let rest = line[hashes..].strip_prefix(' ')?;
    Some((hashes as u8, rest.trim().to_string()))
}

fn numbered(line: &str) -> Option<(String, String)> {
    let digits = line.chars().take_while(|c| c.is_ascii_digit()).count();
    if digits == 0 || digits > 3 {
        return None;
    }
    let (number, rest) = line.split_at(digits);
    let rest = rest.strip_prefix(". ").or_else(|| rest.strip_prefix(") "))?;
    Some((number.to_string(), rest.trim().to_string()))
}

/// インライン要素に分解する。閉じていない記法はそのまま文字として残す。
///
/// 位置はバイト単位で扱う（日本語を含む文字列で壊れないように）。
pub fn inline(text: &str) -> Vec<Inline> {
    let mut out = Vec::new();
    let mut buffer = String::new();
    let mut index = 0usize;
    while index < text.len() {
        let rest = &text[index..];
        if let Some(after) = rest.strip_prefix('`') {
            if let Some(end) = after.find('`') {
                let code = &after[..end];
                if !buffer.is_empty() {
                    out.push(Inline::Text(std::mem::take(&mut buffer)));
                }
                out.push(Inline::Code(code.to_string()));
                index += 1 + end + 1;
                continue;
            }
        }
        if let Some(after) = rest.strip_prefix("**") {
            if let Some(end) = after.find("**") {
                if end > 0 {
                    let bold = &after[..end];
                    if !buffer.is_empty() {
                        out.push(Inline::Text(std::mem::take(&mut buffer)));
                    }
                    out.push(Inline::Bold(bold.to_string()));
                    index += 2 + end + 2;
                    continue;
                }
            }
        }
        if let Some(after) = rest.strip_prefix('[') {
            if let Some(close) = after.find("](") {
                let tail = &after[close + 2..];
                if let Some(end) = tail.find(')') {
                    let label = &after[..close];
                    let url = &tail[..end];
                    if !label.is_empty() && !url.is_empty() {
                        if !buffer.is_empty() {
                            out.push(Inline::Text(std::mem::take(&mut buffer)));
                        }
                        out.push(Inline::Link {
                            label: label.to_string(),
                            url: url.to_string(),
                        });
                        index += 1 + close + 2 + end + 1;
                        continue;
                    }
                }
            }
        }
        let ch = rest.chars().next().expect("non-empty");
        buffer.push(ch);
        index += ch.len_utf8();
    }
    if !buffer.is_empty() {
        out.push(Inline::Text(buffer));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks() {
        let input = "# Title\n\nintro text\ncontinues here\n\n- one\n  - nested\n1. first\n2. second\n\n> quoted\n\n```rust\nfn main() {}\n```\n";
        let blocks = parse(input);
        assert_eq!(
            blocks,
            vec![
                Block::Heading { level: 1, text: "Title".into() },
                Block::Paragraph("intro text\ncontinues here".into()),
                Block::Bullet { depth: 0, text: "one".into() },
                Block::Bullet { depth: 1, text: "nested".into() },
                Block::Numbered { number: "1".into(), text: "first".into() },
                Block::Numbered { number: "2".into(), text: "second".into() },
                Block::Quote("quoted".into()),
                Block::Code { lang: "rust".into(), text: "fn main() {}".into() },
            ]
        );
    }

    #[test]
    fn inline_marks() {
        let parts = inline("plain `code` and **bold** and [site](https://example.com) end");
        assert_eq!(
            parts,
            vec![
                Inline::Text("plain ".into()),
                Inline::Code("code".into()),
                Inline::Text(" and ".into()),
                Inline::Bold("bold".into()),
                Inline::Text(" and ".into()),
                Inline::Link {
                    label: "site".into(),
                    url: "https://example.com".into()
                },
                Inline::Text(" end".into()),
            ]
        );
    }

    #[test]
    fn inline_marks_with_japanese() {
        // バイト位置と文字位置を取り違えると壊れるケース。
        assert_eq!(
            inline("これは **強調** と [リンク](https://example.com/doc) です"),
            vec![
                Inline::Text("これは ".into()),
                Inline::Bold("強調".into()),
                Inline::Text(" と ".into()),
                Inline::Link {
                    label: "リンク".into(),
                    url: "https://example.com/doc".into()
                },
                Inline::Text(" です".into()),
            ]
        );
        assert_eq!(
            inline("`コード` と 日本語"),
            vec![
                Inline::Code("コード".into()),
                Inline::Text(" と 日本語".into())
            ]
        );
    }

    #[test]
    fn unclosed_marks_are_literal() {
        assert_eq!(inline("a **b"), vec![Inline::Text("a **b".into())]);
        assert_eq!(inline("x `y"), vec![Inline::Text("x `y".into())]);
        assert_eq!(inline("[a](b"), vec![Inline::Text("[a](b".into())]);
    }

    #[test]
    fn plain_text_is_one_paragraph() {
        assert_eq!(
            parse("ただの文です"),
            vec![Block::Paragraph("ただの文です".into())]
        );
        assert!(parse("   \n\n").is_empty());
    }
}
