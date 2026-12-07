//! 画面・エラー・状態欄・保存したファイルの作成アプリの名前に出す、アプリの名前。
//!
//! 既定は上流の名前（`DeckCraft`）で、デスクトップ版と上流のテストはそのまま。BrowserOS の Office 演習では、
//! 包む側（Progate/packages の `packages/browser-deck/native/src/main.rs`）が起動の最初に
//! [`set_app_name`] で「スライド」などを入れ、学習者の目に上流の名前が入らないようにする。
//! 画面の文・エラーの文・pptx の `docProps/app.xml` の Application・PDF の作成アプリなど、名前を出すところは
//! すべてここから引く（エンジンより下の pptx・pdf・format の crate からも引けるよう、いちばん下の model に置く）

use std::sync::RwLock;

/// 上流の名前。[`set_app_name`] を呼ばなければこれが出る
pub const UPSTREAM_APP_NAME: &str = "DeckCraft";

static NAME: RwLock<&'static str> = RwLock::new(UPSTREAM_APP_NAME);

/// 画面・エラー・状態欄・ファイルの作成アプリの名前に出すアプリの名前。既定は上流の名前
pub fn app_name() -> &'static str {
    *NAME.read().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// 包む側（BrowserOS では Progate/packages の native/src/main.rs）が、起動の最初に 1 度だけ入れる
pub fn set_app_name(name: &'static str) {
    *NAME.write().unwrap_or_else(std::sync::PoisonError::into_inner) = name;
}
