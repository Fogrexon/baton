# tests/data

`cargo test` 用の固定入力。

## pair-qr.png

`src/qr.rs` の `decodes_fixed_qr_image_to_uri` が読む QR 画像（520x520, 1-bit PNG）。
中身は次の文字列（テストの `FIXED_URI` と同じ）:

```
dsbot://pair?v=1&server=wss%3A%2F%2Frelay.example%2Fsecret%2Fv1%2Flink&host=d-qqj_9wO1CyKX9PbhNQj3JA&key=B6N8vBQgk8i3VdwbEOhstCY3StFqqFPtC9_AsrhtHHw&code=QRTESTCODE123&name=%E3%83%86%E3%82%B9%E3%83%88%E6%A9%9F
```

再生成する場合:

```sh
qrencode -o pair-qr.png -s 8 -m 4 -l M '<上の文字列>'
```

QR の内容はテスト用のダミー（relay.example / 固定の鍵・コード）で、実在の秘密は含まない。
