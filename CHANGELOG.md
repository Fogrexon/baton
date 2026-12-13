# Changelog

## 0.7.7

- **入力欄の文字が上にずれていたのを直した**（帯の中心から約 7px 上 -> 中央）。カードのフォームの
  入力欄も同じく中央にした
- **ボタンの文字が上に寄っていたのを中央にした**（-> Bot を選ぶ、設定、<- 戻る、キャンセル、保存、
  コンボ、Ctrl+, のチップ）。Windows の実画面で -4px -> -0.5px
- **一覧のアバターを題名の頭文字にした**（小さな点だったのを、円の中心に置く）
- **設定画面の行の背景を本文の全幅にした**（ログイン時に起動、更新の自動確認・自動適用、更新欄、
  host 情報が文字幅に縮んでいた）
- **接続エラーの表示を入力欄の下の 1 行にした**（ヘッダーや入力欄に重ねず、一覧はその分下がる）。
  暗い赤地に読めない文字だったのを、コントラスト 6:1 以上にした

## 0.7.6

- **Windows の自動更新がダイアログで止まらなくなった**: 更新の適用を passive（`/P`）から完全サイレント（`/S`）に
  変えた。他プロセスが exe を掴んでいると、passive の NSIS が「Error opening file for writing」のダイアログを
  出して誰にも閉じられず、3 分待ってからロールバックしていた。サイレントにしたのでダイアログで止まらず、
  失敗時は約 2 秒でロールバックする。成否の判定は従来どおり終了コードに頼らず、入った exe の実物
  （サイズ・PE ヘッダ・`--update-probe`）で見る。待ちタイムアウト 180 秒は変えていない
- 更新の所要は、download 要求から新しい版を確認するまで 1.5 秒（失敗時は 182 秒）
- インストール先は per-user（`%LOCALAPPDATA%\Baton`）のまま。設定と鍵は前後で一致する
- 試験側（`e2e/phase0/egui-update-windows.ps1`）は、適用中にインストール先の exe を実行しないようにした
  （これが exe を掴んで衝突していた）

## 0.7.5

- **ウインドウの角丸を実形状に合わせた**: 描画の弧と窓の形が一致するように、窓自体を角丸矩形で切る。
  最大化したときは角丸を外す
- **起動時にコマンドプロンプトの窓が出ないようにした**: release ビルドは GUI subsystem。
  端末から起動したときだけ親コンソールを借り、新しいコンソールは作らない
- **一覧の行の文字組みを直した**: 文字を上下中央に揃え、題名と補足の塊が下にあふれないようにした。
  行の左位置は 50px に統一
- **右寄せの要素を 1 つの基準に揃えた**: ヘッダー、Esc、フッターのヒント、バナー、詳細 / 設定の
  ヘッダーとフッター、返信のコピーの右端を揃えた
- **一覧の最終行がフッターに隠れないようにした**: 窓の高さが中身に合わせて伸びる
  （同じ内容で 434 → 513）
- **キー表示の豆腐を直した**: 「⌘」が Windows で豆腐になっていたので、macOS 以外は「Ctrl+,」と表示する

## 0.7.4

- **ウインドウの縁取りを実形状に合わせた**: パネルの背景と枠をクライアント全面に描くようにし、
  四隅の角丸と枠が実際の窓の形と一致せず透明な帯が見えていた問題を直した（本文だけ 20px 内側）。
  エラーバウンダリの画面も同じく全面にした
- **OS のライト / ダークテーマに追従する**: Windows では egui がシステムテーマを返さない
  （`raw.system_theme` が None）ため、レジストリの `AppsUseLightTheme` を優先して読んで判定する。
  起動時と約 200ms ごとに変化を見て切り替える
- 実画面の撮影と、角・縁・テーマ追従を確かめる検査を CI に追加（Windows）

## 0.7.3

- **Tauri 版のソースを削除した**: 画面は v0.7.0 から egui + eframe（Rust only）に一本化しており、
  残していた `app/desktop` / `app/desktop/ui`（Tauri + React）と、Tauri 専用の画面・更新試験を削除した。
  配布済みの v0.6.x の資産は Release に残しているので、旧版からの自動更新はそのまま使える
- **macOS の署名を直した（ad-hoc）**: 公開していた `Baton.app` は壊れた署名で `codesign --verify` が
  通らなかった。署名済みの `.app` から `Baton.app.tar.gz` と dmg を作り直し、
  `codesign --verify --deep --strict` が通る状態にした。**公証（notarization）はしていない**
  （Apple Developer Program は使っていない）ため、ダウンロード版は「開発元を確認できません」の
  警告が残る

## 0.7.2

- **Windows の更新で、失敗を失敗として扱うようにした**: NSIS インストーラは失敗しても終了コード 0 を返すため、
  以前は更新に失敗しても成功と表示していた。終了コードではなく、インストールされた exe のサイズ・PE ヘッダ・版で
  成否を判定する（`--update-probe`）
- **ロールバック**: 適用前に現行 exe を退避し、新しい exe が壊れていたら退避から復元して旧版を起動する。
  ユーザーが起動不能な状態に残らない
- 更新の失敗は UI に `update.apply_failed` で表示する
- install mode は **per-user のまま**（machine-wide / UAC は今回対応していない）

## 0.7.1

- **Linux GUI が要求する glibc を 2.39 以下に下げた**（ビルドを Ubuntu 24.04 に固定）。
  0.7.0 の Linux GUI（`.deb` / AppImage）は Ubuntu 26.04 の環境で作られており **GLIBC_2.43** を要求したため、
  Ubuntu 24.04（2.39）や Debian 13（2.41）で起動しなかった。**v0.7.0 の Linux GUI は起動しないため、
  Linux 利用者は v0.7.1 に上げること**
- release CI に、Ubuntu 24.04 上で GUI を実際に起動して画面が出ることを確かめる段（Xvfb + openbox、
  phase0 と同じハーネス）と、配布物（AppImage / deb の中身）が要求する GLIBC の上限検査（2.39 以下）を追加
- Linux の実行時依存に `libxkbcommon-x11-0` を明記（無いと X11 で起動時に `libxkbcommon-x11.so` の panic）
- CLI の版を 0.7.1 に揃えた

## 0.7.0

- **Rust only 化（egui + eframe）**: 画面を WebView（React / TypeScript / Tailwind / Tauri v2）から
  egui 0.38 + eframe に置き換えた。ランタイムに WebView は無い。パッケージング（インストーラ生成）は
  `tauri-bundler` をビルド時のみ使う
- **描画は wgpu**: OpenGL 2.0+ が無い環境（GPU ドライバの無い VM / RDP）でも起動できる。
  Windows は D3D12 のソフトウェアアダプタ（WARP）に自動で落ちる
- **更新は自前実装**: `latest.json` → semver 比較 → 進捗付きダウンロード（キャンセル可）→
  `minisign-verify` → OS 別適用（Windows は NSIS `/UPDATE`、macOS は同一ボリューム内 rename、
  Linux は `$APPIMAGE` 上書き）。配信形式と署名鍵は v0.6.x と同じなので、v0.5.1 以降は自動更新で
  0.7.0 に上がる
- **Tauri 版の画面と同じ機能**: コマンドパレット、`@` の Tab 補完、一覧（回答待ち / 返信 / Bot / 操作）、
  返信詳細（Markdown・選択コピー）、回答カードと show_view のフォーム、設定、ペアリング、
  更新バナーと手動更新、トースト、3 言語（ja / en / zh）
- **既定の送信先を持たない**。`@Bot名`（候補から選ぶのも Tab 確定も）は一時的な宛先で、
  送信成功後に既定へ戻る（失敗時は戻さない）。一覧の「送信先にする」と設定の「既定の送信先」だけが保存する
- **macOS は Dock に出さない**（`LSUIElement`）。トレイ常駐のランチャー
- **CLI の版を 0.7.0 に揃えた**（`baton --version` = `baton 0.7.0`）。`baton update` が
  「新しい版があります」と言い続ける状態を解消
- **試験**: egui 版の画面試験（AccessKit 経由、3OS）と、v0.6.x → 0.7.0 の更新経路の実証
  （Windows の NSIS 上書き / macOS の app.tar.gz 差し替え / Linux の AppImage）を追加。
  Tauri 版 WebDriver の gui-smoke2 と update-e2e は無効化（egui 版の update e2e は未作成）

## 0.6.3

- **送信時の宛先の二重付与を修正**: 既定の送信先（`default_bot`）がある状態で本文が `@Bot名 ` で
  始まる場合、既定の宛先を前置せず、`@` の宛先を優先して送る。本文からは `@Bot名` を除いて送るので、
  ホストに届く本文に `@` が残らない。送信行に表示する宛先と実際に送る宛先を同じ値に統一
- コマンド判定（`pair` / `status` / `update`）は `@` を除いた本文で行う（`@bob status` は status、宛先は bob）
- `@` は一時的な宛先で `default_bot` を書き換えず、送信成功後に既定へ戻る（失敗時は戻さない）v0.6.2 の仕様は不変

## 0.6.2

- **`@` の Tab 補完**: `@` に続けて Bot 名を途中まで打つと候補が出て、`Tab` で補完できる。
  候補 1 件なら確定（末尾に空白）、複数は共通前方一致まで伸ばし、それ以上は `Tab` ごとに次の候補へ巡回。
  候補なし・`@` なしでは既定の `Tab` を奪わない
- **`@` は一時的な宛先**: `@Bot名`（候補から選ぶのも Tab 確定も）はその送信にだけ使い、
  `default_bot` に保存しない。送信成功後は既定の送信先に戻る（未設定なら未設定）。送信失敗時は戻さない。
  一覧の「送信先にする」と設定の「既定の送信先」は従来どおり保存する
- **窓と描画の同期、角丸の一本化**: 高さの決定を 1 か所に集約し、窓の実寸を中身の大きさに合わせた
  （Linux で下に出ていた 122px の透明な帯、実機 Windows でのパネルの 2px はみ出しを解消）。
  Windows は DWM の角丸を切り、角丸は CSS の 16px だけにした。gui-smoke2 に
  「窓とパネルの差が 1px 以内」の検査を追加。起動直後の一覧が空になることがあるバグも修正

## 0.6.1

- 同梱の既定 Bot を廃止（環境固有の名前を既定にしない）。送信先は `@` か一覧から選び、
  設定の「既定の送信先」（`default_bot`）に保存される。未設定のまま素の文を送ると送らずに案内する
- 着信通知も既定なし（`watch_bot` 未設定なら通知しない。既存の設定は尊重する）。CLI は `send --to` が必須
- 監視する Bot が未設定でも、回答待ちカードと Bot 一覧は定期更新する

## 0.6.0

- UI とアプリ自身の文言を **日本語 / English / 简体中文** の 3 言語に対応。
  設定の「言語」で切り替え（既定は OS の言語）。DS Bot から届く本文は対象外

## 0.5.0 — Baton

- アプリ名を **Baton** に変更（窓・トレイ・通知・インストーラ・実行ファイル）。
  GUI は baton-desktop、CLI は baton。bundle identifier は work.fogrex.baton
- 設定をダイアログから **push 画面**に変更。窓全体が設定に入れ替わり、上に「← 戻る」、
  本文はスクロール、下に固定の保存 / キャンセル。Windows の 125% 表示でも切れない
- 窓の高さ 560 に収まるよう、設定・回答カード・form・返信・ペアリングは本文だけスクロール。
  Select のドロップダウンは窓内に収まる向きに開く
- 旧 win-dev からの乗り換え: 設定ディレクトリを baton へ移行（0600 維持、CLI/GUI の
  どちらが先でも実行）、旧自動起動の登録を削除、Windows は NSIS の preinstall で旧版を削除
- アイコンを指揮棒（バトン）に作り直し

## 0.4.3

- ペアリングの失敗案内を改善。受付中に誤ったコード（期限切れ・使用済み）で接続すると
  DS Bot は拒否フレームを返さずトンネルを切るため、10 秒後に「時間切れ」とだけ出ていた。
  pair 中のタイムアウトは「QR を出し直す / リレー接続を確認する」案内に置き換える（GUI・CLI）
- pair 以外のタイムアウトは従来の文言のまま（原因が違うため区別する）
- GUI はペアリング中にスピナーと「DS Bot の応答を待っています…」を出す
- 文言の出し分けを cargo test / vitest の固定ケースで確認

## 0.4.2
## 0.4.2

- 詳細画面の下に**固定アクションバー**（区切り線・右寄せ・主操作は塗り）を置き、
  送信ボタンがスクロールで隠れないようにした。Cmd/Ctrl+Enter でも送信でき、キーヒントを併記
- 回答カード / form / multiSelect / 返信詳細で同じバーを使う
- `data-testid` を固定（cmd-input / cmd-row[data-kind,data-id] / detail-back / action-submit /
  action-cancel / card-option[data-value] / form-field-<id> / settings-button / settings-dialog /
  settings-<key> / conn-status）。tauri-driver の GUI 試験用
- `win-dev-desktop --show` で既存の窓を表示（single-instance。ホットキーが使えない環境向け）
- スクショ撮影手順をリポジトリ内に移動（app/desktop/scripts/screenshots、1 コマンドで全状態）。
  ペアリングは CLI で 1 回だけ行い、設定ディレクトリを使い回す

## 0.4.1
## 0.4.0

- GUI を egui から **Tauri v2 + React + TypeScript + Tailwind + shadcn/ui** に載せ替えた
  - Rust はライブラリ crate（`win-dev`）に切り出し、CLI（`win-dev`）とデスクトップ（`win-dev-desktop`）で共有
  - Raycast 風の Command UI（cmdk）。回答待ち・最近の返信・Bot・操作のグループ、送信先チップ、@ 補完
  - 回答カードの詳細パネル（選択肢 / form / inputs / multiSelect / 自由記述）。payload は 0.3.1 と同一
  - 返信は Markdown（react-markdown + remark-gfm）。待機中はスピナーとフッターの状態
  - 設定ダイアログ（ホットキー・watch_bot・テーマ・アクセント色・自動起動）
  - テーマは shadcn の CSS 変数。ダーク既定で OS に追従、アクセント色を 5 色から選択
  - Tauri plugin: global-shortcut / tray / notification / autostart / clipboard-manager /
    single-instance / window-state
  - 配布: Windows NSIS / macOS dmg（universal）/ Linux AppImage + deb。CLI バイナリも従来名で同梱
- `cargo test` 44 件はライブラリで維持。CLI の挙動は 0.3.1 のまま

## 0.3.1

- 回答カードの残りを実装:
  - `show_view` の form（fields: id/label/placeholder/value/multiline/readOnly、submitLabel/cancelLabel）を
    窓内で入力して送信（`{fields:{...}}` / キャンセル `{canceled:true}`）
  - `show_view` の inputs（slider / number / choice / toggle）を編集でき、送信時に `{inputs:{...}}` として付く
  - `ask_user` の multiSelect を複数選択で回答（選択したラベルをまとめて送信）。allowCustom の自由記述も併用可
- 送信形式は本体 client（client.js の WidgetView）と同じ。固定ケースを cargo test に追加
- 窓を 820x720 に広げ、カード欄を 360px に（フォームがスクロール無しで入るように）

## 0.3.0
## 0.3.0

- ランチャーを日常使いの水準へ:
  - 回答待ちカード（`ask_user` の選択カードと `show_view` の確認/選択/送信）を窓に一覧表示し、
    ボタンで回答（`answer-question` / `view-reply`）
  - 常駐監視による着信通知: 指定 Bot の新着を `state`/`chat` のポーリングで検知し、
    窓が隠れていれば OS 通知（notify-rust）
  - ↑/↓ の入力履歴（最大 200 件、`history.json` に 0600）
  - 返信の Markdown 表示（見出し・箇条書き・番号付き・コード・引用・`code`・**強調**・リンク）
  - OS ログイン時の自動起動（GUI のチェックボックス / `win-dev autostart on|off|status`）
- 接続は 1 本を共有（リレーは同じ端末 ID の 2 本目で 1 本目を切るため）
- 電話種別で質問カードを取る経路を確認: `state.questions` / `state.views` は
  `remoteState` が削る `userQuestions` とは別物で、phone でも取得できる
- 依存追加: auto-launch

## 0.2.2

- アプリの挙動は変更なし（版だけ上げる）
- CI: 3 OS 実機（ubuntu-latest / windows-latest / macos-latest）の相互接続 E2E を追加し、
  Release の前提にした。模擬ホスト（DS Bot 本体 link.js の HostLink）+ ローカル専用リレーで
  pair → status（Bot 3 体一致）→ send（固定返信）→ 未ペア鍵の NOT_PAIRED 拒否 →
  QR（pair --qr）→ クリップボード（pair --clipboard）を通す
- その環境で原理的に試せない段（例: runner でクリップボードに画像を置けない）は、
  その段だけ skip と理由を残す（黙って緑にしない）

## 0.2.1

- ペアリングを QR コードから行えるようにした（DS Bot 純正 GUI は phone 用を QR でしか出さない）
  - GUI: 入力欄に `pair` とだけ打つと、クリップボードの画像（arboard）を rqrr でデコードして
    `dsbot://pair?...` を取り出し、そのままペアリングする
  - CLI: `win-dev pair --qr <画像パス>` / `win-dev pair --clipboard` を追加
  - browser 種別の QR は拒否（state/send が制限されるため）。phone 用の QR を使う
  - 失敗理由（画像なし / QR なし / dsbot URI でない / コード違い・5 分超過）を窓に表示
- cargo test に QR 画像 → URI 抽出の固定ケースを追加（`tests/data/pair-qr.png` を同梱）
- 依存追加: arboard, rqrr, image(png/jpeg)

## 0.2.0

- Raycast 風ランチャー GUI（引数なし起動）を追加。CLI はそのまま
  - グローバルホットキー（既定 Alt+Space、`config.json` の `hotkey` で変更可）で画面中央に窓
  - 入力解釈: 素の文 → 送信先（当時の既定は 総指揮）/ `@Bot名 文` → その Bot（補完候補あり）/ `status` / `pair <dsbot://...>`
  - 送信後は `chat` をポーリングして返信を窓内に表示。窓が隠れていれば OS 通知
  - トレイアイコン（表示/終了）は Windows / macOS のみ。Linux は未対応（README に明記）
  - 日本語表示のため OS の CJK フォントを読み込む（見つからなければ既定フォント）
- 依存追加: eframe/egui, global-hotkey, notify-rust, tray-icon（windows/macOS のみ）
- 入力解釈とホットキー表記の固定ケースを cargo test に追加

## 0.1.0

- DS Bot のリンクプロトコル v1 クライアントを実装（`pair` / `status` / `send`）
  - リレー接続・Noise IK（snow）・分割/再組立て・RPC（`bot`）まで自前の Rust 実装
  - 互換性は link.js 由来の固定ベクトル（deviceId / prologue / ペアリングURI / フレーム / 分割）で `cargo test`
  - 使い捨て Pod 上の模擬ホスト（link.js `HostLink`）と相互接続試験を実施
- 端末鍵とペアリング情報を OS 標準の設定ディレクトリへ 0600 で保存
- `hello.py` を削除（0.0.1 の置換記録は README に残す）
- CI のスモークテストを hello 文字列から `win-dev --version` の一致に変更

## 0.0.3

- GitHub Actions による配布 CI を追加（`.github/workflows/release.yml`）
- `v*` タグで linux x86_64 / windows x86_64(`-gnu`) / macos aarch64 / macos x86_64 をビルドし Release に添付
- macOS は GitHub の macOS runner でビルドするため 0.0.2 の「未リンク」を解消
- 実機 Windows runner で exe の出力一致を検証する job を追加

## 0.0.2

- Python 版を Rust へ置換。linux と windows(`-gnu`) をビルド、mac は SDK 不在で未リンク

## 0.0.1

- Python による最小 hello（`app/hello.py`）
