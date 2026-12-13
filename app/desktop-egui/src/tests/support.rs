//! 試験の土台（ハーネス・入力・クリック・状態の取り出し）。

use std::cell::{Cell, Ref, RefCell, RefMut};
use std::rc::Rc;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::SystemTime;

use baton::config::Config;
use baton::worker::Event;
use egui_kittest::kittest::{NodeT, Queryable};
use egui_kittest::Harness;

use crate::theme::Palette;
use crate::ui::{Screen, UiAction, UiModel};

pub const NOW: f64 = 1_000.0;
pub const VERSION: &str = "0.7.0";

/// 試験用の設定（既定の送信先だけ指定できる）。
pub fn config(default_bot: Option<&str>) -> Config {
    let mut config = Config::default();
    config.default_bot = default_bot.map(str::to_string);
    config
}

/// 言語の上書きはプロセス全体で 1 つしかない。試験は並列に走るので、言語を見る試験
/// （`Fixture` を含む）は同時に 1 本だけにする。同じスレッドでの二重取得は許す。
static LANG: Mutex<()> = Mutex::new(());

thread_local! {
    static HELD: Cell<usize> = const { Cell::new(0) };
    static GUARD: RefCell<Option<MutexGuard<'static, ()>>> = const { RefCell::new(None) };
}

pub struct LangLock;

pub fn lang_lock() -> LangLock {
    HELD.with(|held| {
        if held.get() == 0 {
            let guard = LANG.lock().unwrap_or_else(PoisonError::into_inner);
            GUARD.with(|slot| *slot.borrow_mut() = Some(guard));
        }
        held.set(held.get() + 1);
    });
    LangLock
}

impl Drop for LangLock {
    fn drop(&mut self) {
        HELD.with(|held| {
            held.set(held.get() - 1);
            if held.get() == 0 {
                GUARD.with(|slot| slot.borrow_mut().take());
            }
        });
    }
}

pub struct Fixture {
    _lang: LangLock,
    pub harness: Harness<'static, ()>,
    model: Rc<RefCell<UiModel>>,
    actions: Rc<RefCell<Vec<UiAction>>>,
}

impl Fixture {
    pub fn new(config: Config) -> Self {
        Self::new_sized(config, 800.0, 420.0)
    }

    /// 画面の大きさを決めて始める（設定は縦に長いので、スクロールせずに見たいとき用）。
    pub fn new_sized(config: Config, width: f32, height: f32) -> Self {
        // 文言は日本語に固定する（3 言語の切り替えは settings の試験で見る）。
        let lang = lang_lock();
        baton::lang::set_override(Some(baton::lang::Lang::Ja));
        let model = Rc::new(RefCell::new(UiModel::new(
            VERSION,
            Palette::dark(),
            &config,
            "/tmp/baton/config.json".to_string(),
        )));
        let actions = Rc::new(RefCell::new(Vec::new()));
        let (ui_model, sink) = (model.clone(), actions.clone());
        let mut harness = Harness::builder()
            .with_size(egui::vec2(width, height))
            // フォントは同梱しない方針。CI の Linux ランナーには CJK が無いので、
            // 日本語の描画で落ちないよう豆腐を許す（文字はラベルで見るので絵に依存しない）。
            .allow_missing_glyphs()
            .build_ui(move |ui| {
                let emitted = ui_model.borrow_mut().show(ui, NOW);
                sink.borrow_mut().extend(emitted);
            });
        let mut fixture = Self {
            _lang: lang,
            harness,
            model,
            actions,
        };
        fixture.refresh();
        fixture
    }

    /// Bot 一覧を持った状態で始める。
    pub fn with_bots(bots: &[&str]) -> Self {
        let mut fixture = Self::new(config(None));
        fixture.set_bots(bots);
        fixture.refresh();
        fixture
    }

    pub fn with_bots_and_default(bots: &[&str], default_bot: &str) -> Self {
        let mut fixture = Self::new(config(Some(default_bot)));
        fixture.set_bots(bots);
        fixture.refresh();
        fixture
    }

    // ── 状態 ─────────────────────────────────────────────
    pub fn set_bots(&self, bots: &[&str]) {
        self.model
            .borrow_mut()
            .set_bots(bots.iter().map(|name| name.to_string()).collect());
    }

    pub fn model(&self) -> Ref<'_, UiModel> {
        self.model.borrow()
    }

    pub fn model_mut(&self) -> RefMut<'_, UiModel> {
        self.model.borrow_mut()
    }

    pub fn snapshot(&self) -> serde_json::Value {
        self.model.borrow().snapshot()
    }

    pub fn screen(&self) -> Screen {
        self.model.borrow().screen.clone()
    }

    pub fn input(&self) -> String {
        self.model.borrow().input.clone()
    }

    pub fn target(&self) -> Option<String> {
        self.model.borrow().target.clone()
    }

    pub fn default_bot(&self) -> Option<String> {
        self.model.borrow().default_bot.clone()
    }

    /// 画面から出た操作（前回の `take_actions` 以降）。
    pub fn actions(&self) -> Vec<UiAction> {
        self.actions.borrow().clone()
    }

    pub fn take_actions(&self) -> Vec<UiAction> {
        std::mem::take(&mut *self.actions.borrow_mut())
    }

    pub fn event(&self, event: Event) {
        self.model
            .borrow_mut()
            .on_event(event, SystemTime::UNIX_EPOCH, NOW);
    }

    // ── フレーム ─────────────────────────────────────────
    /// 数フレーム回して落ち着かせる（`request_repaint_after` を毎フレーム出すので
    /// `run()` ではなく回数を決めて回す）。
    pub fn refresh(&mut self) {
        self.harness.run_steps(3);
    }

    // ── 操作（AccessKit 経由）────────────────────────────
    /// パレットの入力欄（AccessKit の名前 = `app.input.aria`）に打つ。
    pub fn type_input(&mut self, text: &str) {
        let name = crate::i18n::t("app.input.aria");
        {
            let node = self.harness.get_by_label(name);
            node.focus();
            node.type_text(text);
        }
        self.refresh();
    }

    pub fn press(&mut self, key: egui::Key) {
        self.harness.key_press(key);
        self.refresh();
    }

    pub fn click(&mut self, label: &str) {
        {
            self.harness.get_by_label(label).click();
        }
        self.refresh();
    }

    /// スイッチ（チェックボックス）を名前で押す。
    pub fn click_checkbox(&mut self, label: &str) {
        {
            self.harness
                .get_by_role_and_label(egui::accesskit::Role::CheckBox, label)
                .click();
        }
        self.refresh();
    }

    pub fn click_contains(&mut self, text: &str) {
        {
            self.harness.get_by_label_contains(text).click();
        }
        self.refresh();
    }

    /// 一覧の行（`Row::widget_key`）を押す。
    pub fn click_row(&mut self, key: &str) {
        self.click_contains(&format!("[{key}]"));
    }

    /// 一覧に出ている行の識別子（並び順）。
    pub fn row_keys(&self) -> Vec<String> {
        self.labels()
            .into_iter()
            .filter_map(|label| {
                let start = label.find("[cmd-row:")?;
                let end = label.rfind(']')?;
                Some(label[start + 1..end].to_string())
            })
            .collect()
    }

    /// AccessKit に見えている全部のラベル（行・見出し・ボタン）。
    pub fn labels(&self) -> Vec<String> {
        self.harness
            .get_all_by(|_| true)
            .filter_map(|node| node.accesskit_node().label())
            .collect()
    }

    /// 入力欄の AccessKit の値（打った文字）。
    pub fn input_value(&self) -> String {
        let name = crate::i18n::t("app.input.aria");
        let node = self.harness.get_by_label(name);
        node.accesskit_node().value().unwrap_or_default().to_string()
    }

    /// 指定の役割のノードがあるか。
    pub fn has_role(&self, role: egui::accesskit::Role) -> bool {
        self.harness.query_all_by_role(role).next().is_some()
    }

    /// 画面にその文字が見えているか（ラベルの部分一致）。
    pub fn shows(&self, text: &str) -> bool {
        self.labels().iter().any(|label| label.contains(text))
    }
}
