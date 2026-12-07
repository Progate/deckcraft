#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;

fn env<'a>(vars: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
    move |name| vars.iter().find(|(k, _)| *k == name).map(|(_, v)| v.to_string())
}

#[test]
fn locale_variables_pick_the_language() {
    assert_eq!(lang_from_env(env(&[("LANG", "ja_JP.UTF-8")])).code(), "ja");
    assert_eq!(lang_from_env(env(&[])).code(), "en");
    assert_eq!(lang_from_env(env(&[("LANG", "fr_FR.UTF-8")])).code(), "en", "no catalog: English");
    assert_eq!(lang_from_env(env(&[("LANG", "C")])).code(), "en");
    // POSIX precedence: LC_ALL, then LC_MESSAGES, then LANG.
    assert_eq!(lang_from_env(env(&[("LC_ALL", "C"), ("LANG", "ja_JP.UTF-8")])).code(), "en");
    assert_eq!(lang_from_env(env(&[("LC_MESSAGES", "ja_JP"), ("LANG", "en_US.UTF-8")])).code(), "ja");
    assert_eq!(lang_from_env(env(&[("LC_ALL", ""), ("LANG", "ja")])).code(), "ja", "empty variables are skipped");
    // DECKCRAFT_LANGUAGE wins over the locale.
    assert_eq!(lang_from_env(env(&[("DECKCRAFT_LANGUAGE", "en"), ("LANG", "ja_JP.UTF-8")])).code(), "en");
    assert_eq!(lang_from_env(env(&[("DECKCRAFT_LANGUAGE", "ja"), ("LANG", "en_US.UTF-8")])).code(), "ja");
}

#[test]
fn the_japanese_catalog_has_no_errors() {
    let ja = Lang::from_code("ja").unwrap();
    let (_, errors) = catalog::Catalog::parse(ja.catalog_text());
    assert!(errors.is_empty(), "{errors:#?}");
}

#[test]
fn japanese_uses_powerpoint_terms() {
    let ja = Lang::from_code("ja").unwrap();
    for (en, want) in [
        ("Home", "ホーム"),
        ("Insert", "挿入"),
        ("Draw", "描画"),
        ("Design", "デザイン"),
        ("Transitions", "画面切り替え"),
        ("Animations", "アニメーション"),
        ("Slide Show", "スライド ショー"),
        ("Review", "校閲"),
        ("View", "表示"),
        ("New\nSlide", "新しい\nスライド"),
        ("Click to add title", "タイトルを入力"),
        ("Click to add text", "テキストを入力"),
        ("Title Slide", "タイトル スライド"),
        ("Title and Content", "タイトルとコンテンツ"),
        ("Fade", "フェード"),
    ] {
        assert_eq!(tr(ja, en), want, "{en:?}");
    }
}

#[test]
fn untranslated_strings_and_english_stay_as_written() {
    assert_eq!(tr(Lang::EN, "Home"), "Home");
    let ja = Lang::from_code("ja").unwrap();
    assert_eq!(tr(ja, "no such string 12345"), "no such string 12345");
}

#[test]
fn placeholders_fill_in_any_order() {
    assert_eq!(fmt("{a} of {b}", &[("b", "2"), ("a", "1")]), "1 of 2");
    assert_eq!(fmt("{a} {missing}", &[("a", "x")]), "x {missing}");
}

/// Shape Format › Merge Shapes lists PowerPoint's operations in PowerPoint's order and names:
/// Combine keeps what only one shape covers (型抜き/合成), Subtract cuts the later shapes out of
/// the first (単純型抜き).
#[test]
fn merge_shapes_menu_names_the_operations_as_powerpoint_does() {
    let ja = Lang::from_code("ja").unwrap();
    let menu: Vec<(&str, &str)> = deckcraft_engine::cmd::merge::OPS.iter().map(|(op, label)| (*op, tr(ja, label))).collect();
    assert_eq!(
        menu,
        [("union", "接合"), ("combine", "型抜き/合成"), ("fragment", "切り出し"), ("intersect", "重なり抽出"), ("subtract", "単純型抜き")]
    );
}

/// 上流の名前。BrowserOS ではアプリの名前を「スライド」と見せるので、画面に出る文にこれらを直接書かない
const UPSTREAM_NAMES: &[&str] = &["DeckCraft", "ArtCraft", "artcraft", "Storyteller", "StoryTeller", "storyteller"];

/// 上流の名前で動くとき（`crate::upstream_branding`）だけ出す文と、組み込みのテーマ・配色・効果の名前
/// （`tr` が画面ではアプリの名前に替える）。ほかの文に上流の名前があれば、走査のテストが落ちる
const UPSTREAM_ONLY: &[&str] = &[
    "DeckCraft",
    "MIT OR Apache-2.0 · © 2026 ArtCraft Team and the DeckCraft contributors",
    "Join the ArtCraft community on Discord",
    "getartcraft.com/apps/deckcraft",
];

fn upstream_name_in(s: &str) -> Option<&'static str> {
    UPSTREAM_NAMES.iter().copied().find(|n| s.contains(n))
}

/// 訳の表（全言語）の元の文と訳に上流の名前が無く、アプリの名前は `{app}` の差し込みで入る
#[test]
fn catalogs_name_the_app_only_through_the_placeholder() {
    for lang in Lang::all() {
        for line in lang.catalog_text().lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()) {
            let filled = fill_app(line, "テスト名");
            assert_eq!(upstream_name_in(&filled), None, "{}: {line}", lang.code());
        }
    }
    let ja = Lang::from_code("ja").unwrap();
    assert_eq!(fill_app(ja.catalog().plain("About {app}").unwrap(), "テスト名"), "テスト名 について");
    assert_eq!(fill_app("Presenter View — {app}", "テスト名"), "Presenter View — テスト名");
}

/// 既定（上流の名前）では、差し込みは上流の名前になる。デスクトップ版の画面は変わらない
#[test]
fn the_placeholder_is_the_upstream_name_by_default() {
    assert_eq!(deckcraft_engine::app_name(), deckcraft_engine::UPSTREAM_APP_NAME);
    assert_eq!(t("About {app}"), "About DeckCraft");
    assert_eq!(fmt("{app} can't find “{text}”.", &[("text", "x")]), "DeckCraft can't find “x”.");
    // 組み込みのテーマの名前は、画面ではアプリの名前
    assert_eq!(t("DeckCraft"), deckcraft_engine::app_name());
}

/// 1 行の中の文字列リテラル（`"…"`）。`'"'` の文字リテラルは飛ばす
fn string_literals(line: &str) -> Vec<String> {
    let mut out = vec![];
    let mut chars = line.chars().peekable();
    let mut cur: Option<String> = None;
    let mut prev_quote_char = false;
    while let Some(c) = chars.next() {
        match (&mut cur, c) {
            (None, '/') if chars.peek() == Some(&'/') => break,
            (None, '\'') => {
                prev_quote_char = true;
                continue;
            }
            (None, '"') if prev_quote_char && chars.peek() == Some(&'\'') => {}
            (None, '"') => cur = Some(String::new()),
            (Some(s), '\\') => {
                if let Some(n) = chars.next() {
                    s.push(n);
                }
            }
            (Some(_), '"') => out.extend(cur.take()),
            (Some(s), c) => s.push(c),
            _ => {}
        }
        prev_quote_char = false;
    }
    out
}

/// 画面の文（ui の .rs の文字列）に、上流の名前を直接書いていない。名前は `{app}`（[`with_app`]・[`fmt`]）か
/// `deckcraft_engine::app_name()` から引く。テストのファイルと、ファイルの終わりのテストの mod は見ない
#[test]
fn interface_strings_take_the_app_name_from_app_name() {
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = vec![];
    let mut dirs = vec![src];
    while let Some(dir) = dirs.pop() {
        for e in std::fs::read_dir(&dir).unwrap() {
            let path = e.unwrap().path();
            if path.is_dir() {
                dirs.push(path);
            } else if path.extension().is_some_and(|x| x == "rs") {
                files.push(path);
            }
        }
    }
    let mut found = vec![];
    for path in files {
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        if name.ends_with("_tests.rs") || name == "tests.rs" {
            continue;
        }
        let text = std::fs::read_to_string(&path).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        for (i, line) in lines.iter().enumerate() {
            let trimmed = line.trim_start();
            if trimmed == "#[cfg(test)]" && lines.get(i + 1).is_some_and(|n| n.trim_start().starts_with("mod ")) {
                break;
            }
            if trimmed.starts_with("//") {
                continue;
            }
            for lit in string_literals(line) {
                if upstream_name_in(&lit).is_some() && !UPSTREAM_ONLY.contains(&lit.as_str()) {
                    found.push(format!("{name}:{}: {lit}", i + 1));
                }
            }
        }
    }
    assert!(found.is_empty(), "upstream names in interface strings:\n{}", found.join("\n"));
}
