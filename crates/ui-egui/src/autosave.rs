//! 自動保存（Microsoft 365 で OneDrive の文書を開いたときと同じ動き）。
//!
//! 既定はオンで、タイトルバーの［自動保存］スイッチで切り替える（学習者の選んだ値は `ui.json` に残る）。
//! 編集が [`QUIET_SECS`] 止まったら、開いている文書を今のパスへ、そのパスの拡張子の形式（.potx はテンプレート、
//! .ppsx はスライド ショーのまま）で上書きする。Ctrl+S と［名前を付けて保存］はこれまでどおり。
//!
//! 書くのは、起こしたときに受け取った文書（[`SlideApp::open_from_system`]）と、名前を付けて保存した先だけ
//! （`DocState::autosave`）。［開く］で開いたほかのファイル、名前の無い新しい文書、読み取り専用で開いた文書、
//! 最終版のままの文書には書かない（[`block`]）。
//!
//! 写真の入った pptx は数 MB あり、組み立てに時間がかかる。中身（`Arc<Presentation>`）だけを画面の側で
//! 取り出し、組み立てと書き込みは別のスレッドで行うので、保存で画面は固まらない。書き込みの順番は
//! `deckcraft_engine::io::save_ticket` が守る（遅れて終わった自動保存が、あとの Ctrl+S を古い中身で
//! 上書きしない）。

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError};

use deckcraft_engine::cmd::file::{format_for_path, is_document_format, save_bytes, writable_format_for_path};
use deckcraft_engine::io::{FileStamp, Written};
use deckcraft_engine::{DocLock, DocState};
use deckcraft_model::Presentation;
use egui::{Sense, Stroke, Ui, pos2, vec2};
use serde_json::json;

use crate::SlideApp;
use crate::theme::{self, Tokens};

/// 最後の変更からこれだけ（秒）止まったら書く。打っている途中の文字を 1 文字ずつ書かないため
pub const QUIET_SECS: f64 = 2.0;
/// 続けて書くときに空ける間（秒）。数 MB の pptx を編集のたびに組み立て直して、CPU とメモリを取り続けないため
pub const GAP_SECS: f64 = 5.0;

/// 自動保存の状態（[`SlideApp::autosave`]）
pub struct AutoSave {
    /// 学習者がスイッチで選んでいないときの値（[`SlideApp::set_autosave_default`]）
    pub default_on: bool,
    /// 文書（uid）ごとの、最後に見た中身（`Arc` の番地）とそれが変わった時刻（秒）
    changes: HashMap<u64, (usize, f64)>,
    /// 最後に書き始めた時刻（秒）
    last_started: Option<f64>,
    /// 別のスレッドで書いている途中の保存
    job: Option<Job>,
    /// 書けなかった文書（uid）。同じ失敗を数秒おきに繰り返さないよう、保存し直すまで自動では書かない
    failed: HashSet<u64>,
}

impl Default for AutoSave {
    fn default() -> Self {
        AutoSave { default_on: true, changes: HashMap::new(), last_started: None, job: None, failed: HashSet::new() }
    }
}

/// 別のスレッドで書いている保存。`doc` は書いている中身で、書き終えたら文書の「保存した中身」になる
struct Job {
    uid: u64,
    path: String,
    doc: Arc<Presentation>,
    /// 書き始めたときの「保存した中身」
    base: Arc<Presentation>,
    rx: Receiver<Result<Written, String>>,
}

/// 自動保存がその文書に書かない理由
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Block {
    /// ファイルにまだ保存していない（名前の無い新しい文書）
    NoFile,
    /// 起こしたときに受け取った文書でも、名前を付けて保存した先でもない（［開く］で開いたファイル）
    NotTarget,
    /// 今のパスの拡張子が、プレゼンテーションとして書く形式（.pptx・.potx・.ppsx・.deckcraft）ではない
    Format,
    /// 読み取り専用で開いた（書き込みパスワードの確認で［読み取り専用］を選んだ、またはパスワードがまだ）
    ReadOnly,
    /// 最終版のまま（［編集する］を押していない）
    Final,
    /// ほかのプロセス（同じファイルを開いた別の窓など）がファイルを書き換えた。上書きすると向こうの編集が
    /// 消えるので、学習者が自分で保存（Ctrl+S）するまで書かない（Microsoft 365 の「別の場所で変更された」）
    Changed,
    /// ブラウザー版：手元のファイルへ書けない
    Browser,
}

impl Block {
    /// スイッチのツールチップとステータスバーに出す理由（英語で書き、カタログで訳す）
    pub fn reason(self) -> &'static str {
        match self {
            Block::NoFile => "Save the presentation to turn on AutoSave",
            Block::NotTarget => "AutoSave is off for this file. Save it with Save As to turn AutoSave on",
            Block::Format => "AutoSave works with PowerPoint and DeckCraft presentations",
            Block::ReadOnly => "AutoSave is off because this presentation is read-only",
            Block::Final => "AutoSave is off because this presentation is marked as final",
            Block::Changed => "This file was changed in another window, so AutoSave stopped. Save (Ctrl+S) to overwrite it",
            Block::Browser => "AutoSave isn't available in the browser",
        }
    }
}

/// 自動保存が `st` に書かない理由。書いてよければ `None`
pub fn block(st: &DocState) -> Option<Block> {
    let Some(path) = st.path.as_deref() else { return Some(Block::NoFile) };
    if !st.autosave {
        return Some(Block::NotTarget);
    }
    // .odp など拡張子が形式を表さないパスは、format_for_path が .deckcraft の中身を返す。
    // そのまま書くと別の形式の名前に DeckCraft の中身が入るので、書く形式が分かるパスだけにする
    if !writable_format_for_path(path).is_some_and(is_document_format) {
        return Some(Block::Format);
    }
    if st.file_changed {
        return Some(Block::Changed);
    }
    match st.lock {
        Some(DocLock::ReadOnly | DocLock::Password) => Some(Block::ReadOnly),
        // 最終版にした直後は、その印をまだファイルに書いていない。書かないと、再読み込みや判定で最終版の印が
        // 消えるので、保存した中身が最終版になるまでは書く（R6：最終版の印は読み取り専用になる前に書く）
        Some(DocLock::Final) if st.saved_doc.props.mark_as_final => Some(Block::Final),
        _ => None,
    }
}

/// `path` へ `doc` を、パスの拡張子の形式で書く。あとから受け付けた保存があるとき、ファイルの印が `expect` と
/// 違う（ほかのプロセスが書き換えた）ときは書かない（[`Written`]）
fn write(doc: &Presentation, path: &str, ticket: u64, expect: Option<&FileStamp>) -> Result<Written, String> {
    let bytes = save_bytes(doc, format_for_path(path)).map_err(|e| e.to_string())?;
    deckcraft_engine::io::write_file_in_order(path, &bytes, ticket, expect)
}

impl SlideApp {
    /// 自動保存がオンか（学習者がスイッチで選んだ値、なければ既定値）
    pub fn autosave_on(&self) -> bool {
        self.ui.autosave.unwrap_or(self.autosave.default_on)
    }

    /// BrowserOS での既定値（オン）を入れる。学習者がスイッチで選んだ値が `ui.json` に保存されていれば、
    /// そちらを優先する
    pub fn set_autosave_default(&mut self, on: bool) {
        self.autosave.default_on = on;
    }

    /// 自動保存を切り替える（タイトルバーのスイッチ、`app.autosave`）。選んだ値は `ui.json` に残る
    pub fn set_autosave(&mut self, on: bool) {
        self.ui.autosave = Some(on);
        if !on {
            self.autosave.failed.clear();
        }
    }

    /// 自動保存が `st` に書かない理由（文書の側の [`block`] に、アプリの側の理由を足したもの）
    pub fn autosave_block(&self, st: &DocState) -> Option<Block> {
        if cfg!(all(target_arch = "wasm32", target_os = "unknown")) || self.services.download.is_some() {
            return Some(Block::Browser);
        }
        block(st)
    }

    /// 保存してはいけない最中（R7）なら、学習者に見せる理由（表示の言語に訳したもの）。
    /// [`Self::flush_autosave`] の `Err` として演習画面に出る
    fn autosave_busy(&self) -> Option<&'static str> {
        let reason = if let Some(show) = &self.show {
            if show.rehearse { "End the rehearsal, then press Done again" } else { "End the slide show, then press Done again" }
        } else if self.dialog.is_some() {
            "Close the dialog, then press Done again"
        } else if self.opening.is_some() {
            "Wait for the file to open, then press Done again"
        } else {
            return None;
        };
        Some(tl!(reason))
    }

    /// 文書（uid）の位置
    fn autosave_index(&self, uid: u64) -> Option<usize> {
        self.session.documents().iter().position(|d| d.uid == uid)
    }

    /// 書き終えた保存を文書に記す：パスが書いた先のままで、書き始めてから Ctrl+S などがほかの中身を保存して
    /// いなければ（「保存した中身」が書き始めたときの `base` のまま）、書いた中身を「保存した中身」にする。
    /// 書いているあいだに編集が続いていれば、文書は未保存のまま残り、次の自動保存がそれを書く
    fn finish_autosave(
        &mut self,
        uid: u64,
        path: &str,
        doc: Arc<Presentation>,
        base: &Arc<Presentation>,
        written: Result<Written, String>,
    ) -> Result<(), String> {
        match written {
            Ok(Written::Done(stamp)) => {
                let Some(i) = self.autosave_index(uid) else { return Ok(()) };
                let active = self.session.active_index();
                self.session.set_active(i);
                let mut clean = false;
                if let Some(st) = self.session.active_mut()
                    && st.path.as_deref() == Some(path)
                    && Arc::ptr_eq(&st.saved_doc, base)
                {
                    st.saved_doc = doc;
                    // 自分の書き込みで変わった印は、ほかのプロセスの変更として数えない
                    st.file_stamp = stamp;
                    clean = !st.is_dirty();
                }
                if let Some(a) = active {
                    self.session.set_active(a);
                }
                self.autosave.failed.remove(&uid);
                if clean && let Some(dir) = &self.session.recovery_dir {
                    deckcraft_engine::recovery::discard(dir, uid);
                }
                Ok(())
            }
            // あとから受け付けた保存（Ctrl+S など）が新しい中身を書いた
            Ok(Written::Superseded) => Ok(()),
            Ok(Written::Changed) => {
                if let Some(i) = self.autosave_index(uid) {
                    let active = self.session.active_index();
                    self.session.set_active(i);
                    if let Some(st) = self.session.active_mut()
                        && st.path.as_deref() == Some(path)
                    {
                        st.file_changed = true;
                    }
                    if let Some(a) = active {
                        self.session.set_active(a);
                    }
                }
                log::warn!("AutoSave stopped: {path} was changed by another process");
                let message = tl!(Block::Changed.reason()).to_string();
                self.set_status(message.clone());
                Err(message)
            }
            Err(e) => {
                log::warn!("AutoSave failed: {e}");
                self.autosave.failed.insert(uid);
                let message = format!("{}: {e}", tl!("AutoSave couldn't save the presentation"));
                self.set_status(message.clone());
                Err(message)
            }
        }
    }

    /// 書いている途中の保存が終わっていれば受け取る。`wait` なら終わるまで待つ
    fn poll_autosave(&mut self, wait: bool) -> Result<(), String> {
        let Some(job) = &self.autosave.job else { return Ok(()) };
        let written = if wait {
            job.rx.recv().unwrap_or_else(|_| Err("AutoSave stopped unexpectedly".into()))
        } else {
            match job.rx.try_recv() {
                Ok(r) => r,
                Err(TryRecvError::Empty) => return Ok(()),
                Err(TryRecvError::Disconnected) => Err("AutoSave stopped unexpectedly".into()),
            }
        };
        let Some(job) = self.autosave.job.take() else { return Ok(()) };
        self.finish_autosave(job.uid, &job.path, job.doc, &job.base, written)
    }

    /// 文書（uid）の今の中身を、この場で書く（[`Self::flush_autosave`]、名前を付けて保存の前、閉じる前）
    fn write_autosave_now(&mut self, uid: u64) -> Result<(), String> {
        let Some(st) = self.autosave_index(uid).and_then(|i| self.session.documents().get(i)) else { return Ok(()) };
        let (Some(path), doc, base, stamp) = (st.path.clone(), st.doc.clone(), st.saved_doc.clone(), st.file_stamp) else { return Ok(()) };
        let ticket = deckcraft_engine::io::save_ticket(&path);
        let written = write(&doc, &path, ticket, stamp.as_ref());
        self.finish_autosave(uid, &path, doc, &base, written)
    }

    /// 文書（uid）の今の中身を、別のスレッドで書き始める。スレッドを作れなければこの場で書く
    fn start_autosave(&mut self, uid: u64, now: f64) {
        let Some(st) = self.autosave_index(uid).and_then(|i| self.session.documents().get(i)) else { return };
        let (Some(path), doc, base, stamp) = (st.path.clone(), st.doc.clone(), st.saved_doc.clone(), st.file_stamp) else { return };
        self.autosave.last_started = Some(now);
        let ticket = deckcraft_engine::io::save_ticket(&path);
        #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
        {
            let (tx, rx) = std::sync::mpsc::channel();
            // 書いてよい場所の決まり（file_access）はスレッドごとなので、画面のスレッドのものを持っていく。
            // ファイルの印は、組み立てに時間がかかるあいだの書き換えにも気づけるよう、書く直前に比べる（write_file_in_order）
            let roots = deckcraft_engine::file_access::current();
            let (p, d) = (path.clone(), doc.clone());
            let spawned = std::thread::Builder::new().name("deckcraft-autosave".into()).spawn(move || {
                let r = deckcraft_engine::file_access::confine(roots.as_ref(), || write(&d, &p, ticket, stamp.as_ref()));
                let _ = tx.send(r);
            });
            if spawned.is_ok() {
                self.autosave.job = Some(Job { uid, path, doc, base, rx });
                return;
            }
        }
        let written = write(&doc, &path, ticket, stamp.as_ref());
        let _ = self.finish_autosave(uid, &path, doc, &base, written);
    }

    /// 毎コマの自動保存：変わった時刻を覚え、止まって [`QUIET_SECS`] たった文書を書き始める。
    /// まだ書くものが残っていれば `true`（次のコマを頼む）。
    ///
    /// 文字の編集中（テキスト ボックスにカーソルがある間）も書く。DeckCraft は打った文字をそのつどプレゼン
    /// テーションに入れる（表計算のセルのように確定を待つ下書きが無い）ので、書くのは画面に見えているとおりの
    /// 中身である。テキスト ボックスを出るまで待つと、出ないまま［できた！］や再読み込みをしたときに失われる。
    /// 確定していない中身を持つ IME の変換中（`composition`）と、図形のドラッグ中（`interaction`）だけは待つ
    pub(crate) fn autosave_tick(&mut self, now: f64) -> bool {
        let _ = self.poll_autosave(false);
        let on = self.autosave_on();
        let browser = cfg!(all(target_arch = "wasm32", target_os = "unknown")) || self.services.download.is_some();
        let docs = self.session.documents();
        self.autosave.changes.retain(|uid, _| docs.iter().any(|d| d.uid == *uid));
        let mut pending = false;
        let mut due = None;
        for d in docs {
            let ptr = Arc::as_ptr(&d.doc) as usize;
            let seen = self.autosave.changes.entry(d.uid).or_insert((ptr, now));
            if seen.0 != ptr {
                *seen = (ptr, now);
            }
            if !d.is_dirty() {
                // Ctrl+S などで保存し直せたら、また自動で書く
                self.autosave.failed.remove(&d.uid);
                continue;
            }
            if !on || browser || block(d).is_some() || self.autosave.failed.contains(&d.uid) {
                continue;
            }
            pending = true;
            let settled = d.composition.is_none() && d.interaction.is_none();
            if due.is_none() && settled && now - seen.1 >= QUIET_SECS {
                due = Some(d.uid);
            }
        }
        let rested = self.autosave.last_started.is_none_or(|t| now - t >= GAP_SECS || now < t);
        if let Some(uid) = due
            && self.autosave.job.is_none()
            && rested
            && self.autosave_busy().is_none()
        {
            self.start_autosave(uid, now);
        }
        pending || self.autosave.job.is_some()
    }

    /// 待っている自動保存を、今すぐ書く（R1：［できた！］の判定の前に、演習画面が windowserver を通して頼む）。
    /// 書き終えてから戻る。待っているものが無ければ何もせず Ok。自動保存がオフのときも Ok（何も書かない）。
    ///
    /// スライド ショー・リハーサル・モーダルのダイアログ・ファイルを開いている途中・図形のドラッグ中は、書かずに
    /// `Err`（学習者に見せる理由。表示の言語に訳す）を返す（R7）。別の窓でファイルが書き換えられて自動保存を
    /// 止めた文書（[`Block::Changed`]）と、書けなかった文書に未保存の編集が残るときも `Err` を返す。IME の変換中の文字とノートの下書きは、ほかへ移ったときと
    /// 同じく確定してから書く（Microsoft 365 も確定した内容を保存する。［できた！］のたびに確定を頼むより、
    /// 押したままの状態で判定できるほうが演習の操作として自然なため）
    pub fn flush_autosave(&mut self) -> Result<(), String> {
        // 書いている途中のものを書き終えてから戻る（判定が書きかけのファイルを読まないように）。
        // その結果の成否は問わない：書けなかった文書は未保存のまま残り、下で書き直すか Err にする
        let _ = self.poll_autosave(true);
        if !self.autosave_on() {
            return Ok(());
        }
        // 別の窓でファイルが書き換えられて自動保存を止めた文書に、未保存の編集が残っている：判定はこの窓の
        // 編集を読めないので、理由を返す
        if self.session.documents().iter().any(|d| d.is_dirty() && self.autosave_block(d) == Some(Block::Changed)) {
            return Err(tl!(Block::Changed.reason()).into());
        }
        let targets: Vec<u64> = self.session.documents().iter().filter(|d| self.autosave_block(d).is_none()).map(|d| d.uid).collect();
        if targets.is_empty() {
            return Ok(());
        }
        if let Some(reason) = self.autosave_busy() {
            return Err(reason.into());
        }
        self.commit_pending_text();
        let mut error = None;
        for uid in targets {
            let Some(st) = self.autosave_index(uid).and_then(|i| self.session.documents().get(i)) else { continue };
            if !st.is_dirty() {
                continue;
            }
            if st.interaction.is_some() {
                return Err(tl!("Finish moving the shape, then press Done again").into());
            }
            // 前に書けなかった文書（`failed`）もここで書き直す。書けなければ Err で、未保存のまま Ok を返さない
            if let Err(e) = self.write_autosave_now(uid) {
                error = Some(e);
            }
        }
        match error {
            Some(e) => Err(e),
            None => Ok(()),
        }
    }

    /// IME の変換中の文字と、ノートの欄の下書きを、プレゼンテーションに確定する
    fn commit_pending_text(&mut self) {
        self.session.end_composition();
        let uid = self.session.active().map(|d| d.uid);
        if self.notes_buf.2.edited && Some(self.notes_buf.0) == uid {
            self.notes_buf.2.edited = false;
            let _ = self.run("slide.notes", json!({"body": self.notes_buf.2.body, "index": self.notes_buf.1}));
        }
    }

    /// 名前を付けて保存でパスを `new_path` に切り替える前に、待っている変更を元のファイルへ書く（R4）。
    ///
    /// 切り替えたあとの自動保存は、そのときの文書のパスへ書くので、元のパスへの予約は残らない。書いている途中の
    /// 保存は切り替える前の中身を元のパスへ書くだけで、書き終えても新しいパスの文書を保存済みにはしない
    /// （[`Self::finish_autosave`] がパスを確かめる）
    pub(crate) fn autosave_before_save_as(&mut self, new_path: &str) {
        let Some(st) = self.session.active() else { return };
        if !self.autosave_on() || st.path.as_deref().is_none_or(|p| p == new_path) || !st.is_dirty() || self.autosave_block(st).is_some() {
            return;
        }
        let uid = st.uid;
        self.session.end_composition();
        let _ = self.write_autosave_now(uid);
    }

    /// 文書を閉じる前に、待っている変更を書く（Microsoft 365 と同じく、自動保存の文書は閉じるときに聞かない）
    pub(crate) fn autosave_before_close(&mut self, uid: u64) {
        let Some(st) = self.autosave_index(uid).and_then(|i| self.session.documents().get(i)) else { return };
        if !self.autosave_on() || !st.is_dirty() || self.autosave_block(st).is_some() || st.interaction.is_some() {
            return;
        }
        let _ = self.poll_autosave(true);
        self.commit_pending_text();
        let _ = self.write_autosave_now(uid);
    }
}

/// タイトルバーの左端の［自動保存］スイッチ（PowerPoint と同じ位置）。
///
/// 書けない文書では灰色にし、ツールチップに理由を出す。名前の無い文書で押すと［名前を付けて保存］を開く
pub(crate) fn switch(app: &mut SlideApp, ui: &mut Ui) {
    let Some(st) = app.session.active() else { return };
    let block = app.autosave_block(st);
    let format = st.path.as_deref().map(format_for_path).filter(|f| is_document_format(f)).unwrap_or("pptx");
    let on = app.autosave_on() && block.is_none();
    let t = Tokens::get(ui.ctx());
    let dim = if block.is_some() { t.text_faint } else { t.text_dim };
    ui.label(egui::RichText::new(tl!("AutoSave")).font(theme::font(11.5)).color(dim));
    ui.add_space(2.0);
    let (r, resp) = ui.allocate_exact_size(vec2(30.0, 16.0), Sense::click());
    let (fill, stroke, knob) = match (block.is_some(), on) {
        (true, _) => (t.chrome, t.border, t.text_faint),
        (false, true) => (t.accent, t.accent, egui::Color32::WHITE),
        (false, false) => (t.card, t.text_dim, t.text_dim),
    };
    ui.painter().rect(r, 8.0, fill, Stroke::new(1.0, stroke), egui::StrokeKind::Inside);
    let x = if on { r.max.x - 8.0 } else { r.min.x + 8.0 };
    ui.painter().circle_filled(pos2(x, r.center().y), 5.0, knob);
    ui.label(egui::RichText::new(if on { tl!("On") } else { tl!("Off") }).font(theme::font(11.5)).color(dim));
    let tip = block.map_or(tl!("AutoSave saves your changes to the file as you work"), |b| tl!(b.reason()));
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, block.is_none(), on, tl!("AutoSave")));
    if resp.on_hover_text(tip).clicked() {
        match block {
            None => app.set_autosave(!on),
            Some(Block::NoFile) => app.save_as_dialog(format),
            Some(b) => app.set_status(tl!(b.reason())),
        }
    }
    ui.add_space(8.0);
}

#[cfg(test)]
#[path = "autosave_tests.rs"]
mod tests;
