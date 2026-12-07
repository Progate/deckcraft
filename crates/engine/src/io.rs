//! Reading and writing the files a command names by path.
//!
//! Every such read and write goes through [`read_file`] and [`write_file`], so the automation
//! roots ([`crate::file_access`]) are checked in one place. A command module that called
//! `std::fs` itself would bypass them; a test in `file_access` keeps that from happening.

/// The bytes of the file at `path`, inside the automation read root when there is one.
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
pub fn read_file(path: &str) -> Result<Vec<u8>, String> {
    crate::file_access::check_read(path)?;
    std::fs::read(path).map_err(|e| format!("{path}: {e}"))
}

#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
pub fn read_file(path: &str) -> Result<Vec<u8>, String> {
    Err(format!("{path}: files are opened through the browser on the web"))
}

/// Write `bytes` to the file at `path`, inside the automation write root when there is one.
///
/// The bytes go to a temporary sibling first and are renamed over `path`, so a failed save never
/// truncates the old file. The sibling is in the same folder, so it is inside the root whenever
/// `path` is.
///
/// A value that distinguishes one process's temp files from another's. WASI has no pids, so a
/// random per-process id (RandomState's seed is drawn per process) stands in for `std::process::id`.
pub(crate) fn process_tag() -> u32 {
    #[cfg(not(target_os = "wasi"))]
    {
        std::process::id()
    }
    #[cfg(target_os = "wasi")]
    {
        use std::hash::{BuildHasher, Hasher};
        static TAG: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
        *TAG.get_or_init(|| std::collections::hash_map::RandomState::new().build_hasher().finish() as u32)
    }
}

#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
pub fn write_file(path: &str, bytes: &[u8]) -> Result<(), String> {
    write_file_unless(path, bytes, || false).map(|_| ())
}

/// [`write_file`] の本体。一時ファイルを書き終えてから名前を付け替える直前に `superseded` を聞き、
/// `true` なら付け替えずに一時ファイルを消して `Ok(None)` を返す。書いたら、付け替えたファイルを開いたままの
/// 手元を `Ok(Some(_))` で返す（[`write_file_in_order`] が、そこから付け替えたファイルそのものの印を取る）
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
fn write_file_unless(path: &str, bytes: &[u8], superseded: impl FnOnce() -> bool) -> Result<Option<std::fs::File>, String> {
    use std::io::Write;
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    crate::file_access::check_write(path)?;
    let err = |e: std::io::Error| format!("{path}: {e}");
    // A uniquely named temporary sibling, created exclusively (never following or reusing an
    // existing file or symlink), is renamed over the destination: concurrent saves never share
    // temporary bytes.
    let mut attempts = 0;
    let (tmp, mut file) = loop {
        let tmp = format!("{path}.{}.{}.saving", process_tag(), COUNTER.fetch_add(1, Ordering::Relaxed));
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&tmp) {
            Ok(f) => break (tmp, f),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && attempts < 16 => attempts += 1,
            Err(e) => return Err(err(e)),
        }
    };
    let written = file.write_all(bytes).and_then(|()| file.sync_all());
    if written.is_ok() && superseded() {
        drop(file);
        let _ = std::fs::remove_file(&tmp);
        return Ok(None);
    }
    // 手元は付け替えるあいだも開いたままにする。付け替えてもファイルそのもの（inode）は同じなので、手元の印は
    // 置き換えたファイルの印になる。std の Windows 版は FILE_SHARE_DELETE で開くので、開いたままでも付け替えられる
    let result = written.and_then(|()| std::fs::rename(&tmp, path));
    if let Err(e) = result {
        drop(file);
        let _ = std::fs::remove_file(&tmp);
        return Err(err(e));
    }
    Ok(Some(file))
}

/// 文書のファイルへの保存の順番。パスごとに、最後に受け付けた保存の番号を持つ
fn save_order() -> &'static std::sync::Mutex<std::collections::HashMap<String, u64>> {
    static ORDER: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<String, u64>>> = std::sync::OnceLock::new();
    ORDER.get_or_init(Default::default)
}

/// `path` への文書の保存を受け付け、その番号を返す。中身を取り出したときに呼ぶ。
///
/// 自動保存は中身の取り出しを画面の側で、書き込みを別のスレッドで行う。そのあいだに Ctrl+S が新しい中身を
/// 書くと、遅れて書き終えた自動保存が古い中身で上書きしてしまう。番号を中身を取り出した順に振り、
/// [`write_file_in_order`] が自分より新しい番号の保存があれば書かないことで、ファイルには必ず最後に
/// 取り出した中身が残る。
pub fn save_ticket(path: &str) -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let ticket = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let mut order = save_order().lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    order.insert(path.to_string(), ticket);
    ticket
}

/// ファイルの印：更新時刻と大きさ。読み込んだ・書いたときの印を覚えておき、書く前に今の印と比べると、
/// ほかのプロセス（同じファイルを開いた別の窓など）が書き換えたかが分かる
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileStamp {
    pub modified: Option<std::time::SystemTime>,
    pub len: u64,
}

/// `path` の今の印。ファイルが無い・読めなければ `None`
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
pub fn file_stamp(path: &str) -> Option<FileStamp> {
    let m = std::fs::metadata(path).ok()?;
    Some(FileStamp { modified: m.modified().ok(), len: m.len() })
}

#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
pub fn file_stamp(_path: &str) -> Option<FileStamp> {
    None
}

/// [`write_file_in_order`] の結果
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Written {
    /// 書いた。書いたあとのファイルの印を添える
    Done(Option<FileStamp>),
    /// あとから受け付けた保存があるので書かなかった（そちらが新しい中身を書く）
    Superseded,
    /// ファイルの印が `expect` と違う（ほかのプロセスが書き換えた）ので書かなかった
    Changed,
}

/// `ticket`（[`save_ticket`]）の保存として `path` に書く。
///
/// `expect` を渡すと、名前を付け替える直前に今のファイルの印と比べ、違えば書かない（自動保存が、別の窓で
/// 保存された中身を古い中身で上書きしないため）。ファイルが無くなっていれば比べずに書く（上書きで失う中身が無い）。
/// 学習者が自分で保存する Ctrl+S は `None` を渡して、いつでも上書きする
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
pub fn write_file_in_order(path: &str, bytes: &[u8], ticket: u64, expect: Option<&FileStamp>) -> Result<Written, String> {
    // 番号を確かめてから名前を付け替え終え、付け替えたあとの印を取るまで順番の表を握る。確かめたあとに別の保存が
    // 先に付け替えて、そのあとにこちらが古い中身で付け替える、という入れ違いを起こさないため。
    //
    // 表が守るのはこのプロセスの中の保存の順番だけで、ほかのプロセス（同じファイルを開いた別の窓）とのあいだは
    // 印を比べて見分ける。比べるのは一時ファイルを書き終えたあと、付け替える直前なので（`write_file_unless` の
    // `superseded`）、見逃しうるのは「比べてから付け替えるまで」の一瞬に別の窓が付け替えたときだけで、pptx を
    // 組み立てて書く時間は含まない。この一瞬を塞ぐにはプロセスをまたぐファイルのロックが要るが、BrowserOS（WASI）
    // にはそれが無いので塞がない
    let mut guard = None;
    let mut outcome = Written::Done(None);
    let written = write_file_unless(path, bytes, || {
        let order = save_order().lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if order.get(path).is_some_and(|t| *t != ticket) {
            outcome = Written::Superseded;
        } else if let Some(expect) = expect
            && file_stamp(path).is_some_and(|now| now != *expect)
        {
            outcome = Written::Changed;
        }
        guard = Some(order);
        outcome != Written::Done(None)
    });
    // 印は、付け替えたファイルを開いたままの手元から取る。付け替えたあとに名前で取り直すと、そのあいだに別の窓が
    // 付け替えたファイルの印を自分の書き込みとして覚え、次に比べたときにその変更を見逃すため
    let result = written.map(|file| match file {
        Some(file) => {
            Written::Done(file.metadata().ok().map(|m| FileStamp { modified: m.modified().ok(), len: m.len() }).or_else(|| file_stamp(path)))
        }
        None => outcome,
    });
    drop(guard);
    result
}

#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
pub fn write_file_in_order(path: &str, _bytes: &[u8], _ticket: u64, _expect: Option<&FileStamp>) -> Result<Written, String> {
    Err(format!("{path}: saving to a path is not available in the browser"))
}

#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
pub fn write_file(path: &str, _bytes: &[u8]) -> Result<(), String> {
    Err(format!("{path}: saving to a path is not available in the browser"))
}

/// The size in bytes of the file at `path`; `None` when it can't be read (or is outside the
/// automation read root, so File › Info doesn't reveal files the agent may not read).
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
pub fn file_len(path: &str) -> Option<u64> {
    crate::file_access::check_read(path).ok()?;
    std::fs::metadata(path).ok().map(|m| m.len())
}

#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
pub fn file_len(_path: &str) -> Option<u64> {
    None
}
