#!/usr/bin/env python3
"""小さい QR（Windows のスクショ相当）の固定試験データを作る。

会長の Windows 実機で失敗した画像（Win+Shift+S で切り取った 192x195 の QR）と
同じ性質・同じ壊れ方をするダミーを作る。本物のコード・秘密は使わない。

  - ペイロードは 221 文字の dsbot://pair?...（ダミー。server は 127.0.0.1:1 なので、
    復号できてもどこにも繋がらない）
  - QR は version 11 / 誤り訂正 L（実物を rqrr で読んだ値）
  - QR 本体を 176x179 に縮小して 192x195 の白い余白に置き、GaussianBlur(0.4) で縁をぼかす
    （実物は 1 マス約 2.7px。こちらは約 2.9px）

この画像は「前処理なしの rqrr」（今のアプリ）では読めず、2 倍に拡大すると読める。
実物と同じ壊れ方（nearest / Lanczos の 2 倍で読める、二値化だけでは読めない）になる。
回帰試験の固定データとして e2e/fixtures/ に置く。

使い方: python3 make_small_qr.py [出力ディレクトリ]
必要: pip install qrcode pillow
"""
import sys
from pathlib import Path

import qrcode
from PIL import Image, ImageFilter
from qrcode.constants import ERROR_CORRECT_L

TARGET_LEN = 221
VERSION = 11
BOX = 8
BORDER = 4
QR_SIZE = (176, 179)
CANVAS = (192, 195)
BLUR = 0.4

SECRET = "dummysecret"  # ダミー（本物の秘密は使わない）
PREFIX = "dsbot://pair?v=1&server=ws%3A%2F%2F127.0.0.1%3A1%2F" + SECRET + "%2Fv1%2Flink"
FIELDS = "&host=d-qqj_9wO1CyKX9PbhNQj3JA&key=B6N8vBQgk8i3VdwbEOhstCY3StFqqFPtC9_AsrhtHHw&code=QRTESTCODE123&name="
NAME = "テスト機"
encoded_name = "".join(f"%{b:02X}" for b in NAME.encode("utf-8"))

uri = PREFIX + FIELDS + encoded_name
pad = TARGET_LEN - len(uri)
if pad > 0:
    uri = PREFIX + FIELDS + "Test" + "A" * max(0, pad - 4) + encoded_name
assert len(uri) == TARGET_LEN, f"uri length {len(uri)} != {TARGET_LEN}"


def main() -> None:
    out = Path(sys.argv[1] if len(sys.argv) > 1 else ".")
    out.mkdir(parents=True, exist_ok=True)
    qr = qrcode.QRCode(version=VERSION, error_correction=ERROR_CORRECT_L, box_size=BOX, border=BORDER)
    qr.add_data(uri)
    qr.make(fit=False)
    img = qr.make_image(fill_color="black", back_color="white").convert("L")
    small = img.resize(QR_SIZE, Image.LANCZOS).filter(ImageFilter.GaussianBlur(BLUR))
    canvas = Image.new("L", CANVAS, 255)
    canvas.paste(small, ((CANVAS[0] - QR_SIZE[0]) // 2, (CANVAS[1] - QR_SIZE[1]) // 2))
    png = out / "small-qr-192.png"
    canvas.save(png)
    (out / "small-qr-192.txt").write_text(uri + "\n", encoding="utf-8")
    print(f"wrote {png} {CANVAS[0]}x{CANVAS[1]} uri_chars={len(uri)} modules={qr.modules_count}")


if __name__ == "__main__":
    main()
