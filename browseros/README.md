# DeckCraft on BrowserOS

This branch builds DeckCraft for [BrowserOS](https://github.com/Progate/packages/tree/main/packages/browser-os)
(`wasm32-wasip1-threads`). The window, input, CPU painting and the file dialogs live in `@progate/browser-deck`
(on top of `packages/browser-egui`); this fork only holds what the DeckCraft crates need to build and run there.

## Changes

- **`cfg(target_arch = "wasm32")` means the web build.** Every such `cfg` in `crates/` and `apps/` became
  `cfg(all(target_arch = "wasm32", target_os = "unknown"))`. The web build (wasm-bindgen, `js-sys`, `web-sys`) stays
  as it was; on WASI the crates take the native path (`std::fs`, `std::time`, threads), as they do on Linux. The
  `system_font_dirs` `cfg!` arm that meant "the browser has no fonts" is narrowed the same way, so WASI reads
  `/usr/share/fonts` like Linux does.
- **WASI dropped-file read** (`crates/ui-egui/src/lib.rs`): egui's wasm `DroppedFile` exposes no `bytes()`, so the
  non-web arm that used it split in two — WASI reads the path with `std::fs::read`, native keeps `bytes()`, the
  browser keeps the inbox path.
- **Slides render on the calling thread on any wasm** (`crates/ui-egui/src/textures.rs`, `crates/ui-egui/src/show.rs`):
  the render thread count is 0 for `target_arch = "wasm32"`, not only for the web. On BrowserOS
  (`wasm32-browseros-linux-musl`) `available_parallelism` reports the host's cores, and every render would start a new
  `vello_cpu` pool of that many threads, each a Web Worker that takes tens of milliseconds to start.
- **`RenderSettings` without `Default`** (`crates/render/src/lib.rs`, `crates/render/src/metafile.rs`): vello_cpu's
  `RenderSettings::default()` asks `available_parallelism` for a thread count on every call, which on Linux reads cgroup
  files. The renderer builds its settings itself (`render_settings`), so a frame no longer pays for that only to override it.
- **`parking_lot_core` waits with std's park / unpark on WASI** (`browseros/crates/parking_lot_core`, patched in
  through `[patch.crates-io]`). Upstream's wasm thread parker panics as soon as a lock is contended unless the
  nightly feature is on; the std of `wasm32-wasip1-threads` implements park / unpark with
  `memory.atomic.wait32` / `notify`, so `thread_parker/wasi.rs` waits on that. The rest is crates.io's 0.9.12.

## For the Progate PowerPoint course (`nakedtatsuya/office-course`)

- **Japanese interface** (`crates/ui-egui/src/i18n`, WordCraft's catalog system): `DECKCRAFT_LANGUAGE`, then
  `LC_ALL` / `LC_MESSAGES` / `LANG` pick the language; English stays the default. Labels use Microsoft PowerPoint
  (Microsoft 365) Japanese feature and menu names so MOS-style instructions match the screen. The catalog is
  `crates/ui-egui/src/i18n/ja.tsv`, the terminology table `docs/localization-ja.md`. Empty placeholders show their
  prompt in the interface language through `deckcraft_render::set_prompt_text` (never written to files).
- **Chart Design › Add Chart Element / Quick Layout** (`chart.options` gains `minorGridlines`, `xAxisTitle`,
  `yAxisTitle`; new `chart.quickLayout`).
- **Media playback options are saved**: `p:timing` gets `p:video`/`p:audio` > `p:cMediaNode` (`vol`, `mute`,
  `numSld`, `showWhenStopped`) > `p:cTn` (`repeatCount="indefinite"`, `fill="remove"`), `fullScrn` on `p:video`,
  and "Start: Automatically" as a `mediacall` Play effect before the first click; all read back.
- **File › Info › Check for Issues › Inspect Document** (`file.inspect`, `file.inspectRemove`): comments, document
  properties and personal information, hidden slides, off-slide content, presentation notes.
- **Mark as Final** (`_MarkAsFinal` in `docProps/custom.xml`, `file.markFinal` / `file.editAnyway`) and the
  **password to modify** (`p:modifyVerifier`, SHA-512 with salt and 100000 spins, `file.setModifyPassword` /
  `file.unlock`). Opening such a file locks editing (`DocState::lock`) until Edit Anyway, the password, or Read Only.
- **AutoSave, as in Microsoft 365 with a OneDrive file** (`crates/ui-egui/src/autosave.rs`): on by default, with the
  AutoSave switch at the left of the title bar (「自動保存」, the learner's choice kept in `ui.json` as `autosave`).
  Two seconds after editing stops, the presentation is written over its own path in that path's format (a `.potx`
  stays a template, a `.ppsx` a slide show), at most every five seconds; the PPTX is built and written on a
  background thread, so a large deck with photos doesn't freeze the window. AutoSave writes only the files handed
  over at start-up (`SlideApp::open_from_system`) and the targets of Save As (`DocState::autosave`), never a file
  opened with Open, an untitled presentation, one opened Read Only or one still Marked as Final (the mark itself is
  written first). Nothing is written during a slide show or rehearsal, a dialog, a file being opened, an IME
  composition or a drag; text typed into a text box is in the presentation already, so it is saved while the caret
  stays there. Save As writes the pending change to the old file before switching. Ctrl+S works with AutoSave on or
  off. For the host: `SlideApp::flush_autosave` (write what is pending now, before the exercise is judged; an `Err`
  in Japanese during a slide show or a dialog) and `SlideApp::set_autosave_default`. App command `app.autosave {on?}`.
- **AutoSave never overwrites a change made in another window** (`deckcraft_engine::io::FileStamp`,
  `DocState::file_stamp`, `DocState::file_changed`): the same `.pptx` opened in two windows (two processes) is a
  start-up file of each, and one window's AutoSave used to write its older presentation over the other's edits. The
  file's modified time and size are remembered when it is read and after every save of this window, and AutoSave
  compares them with the file just before it renames its bytes into place (on the background thread too). When
  another process has written the file, AutoSave leaves it, stops for that presentation and says so in the status
  bar ("This file was changed in another window, so AutoSave stopped. Save (Ctrl+S) to overwrite it", as Microsoft 365
  does); `SlideApp::flush_autosave` returns that reason as its `Err`. Ctrl+S still overwrites, takes the new stamp and
  turns AutoSave back on. `flush_autosave` also retries a presentation whose AutoSave failed and returns an `Err`, not
  `Ok`, while its changes stay unsaved. Its other reasons are English in the code and translated through the catalog.
  The stamp taken after a save is the replaced file's own (`fstat` of the temporary file, still open across the
  rename), not a second look-up by name, which could pick up another window's file renamed in between and so miss
  its change next time. What is left is the instant between the comparison and the rename: closing it needs a
  cross-process file lock, which BrowserOS (WASI) doesn't have.
- **Saves are written in order** (`deckcraft_engine::io::save_ticket`, `write_file_in_order`): a background AutoSave
  that finishes after a later Ctrl+S no longer puts the older presentation back.
- **Save As PDF, a picture or an outline is a copy** (`file.save` / `file.saveAs` with such a path run `file.export`):
  the open presentation keeps its own file and its unsaved state, as in PowerPoint. Before, it moved to the `.pdf`
  (and a `.png` got DeckCraft's own bytes), so Ctrl+S and AutoSave kept writing there.
- **The app's name comes from one place** (`deckcraft_engine::set_app_name` / `app_name`, kept in
  `deckcraft_model::app_name` so the pptx, pdf and format crates see it too). It stays `DeckCraft` unless the host
  sets another; on BrowserOS `packages/browser-deck` sets 「スライド」 so learners never see the upstream name. Interface
  strings and the catalogs write `{app}` (`i18n::with_app`, `i18n::fmt`), and the built-in theme, colour scheme and
  effects named `DeckCraft` show as the app's name. The window and Presenter View titles, About, the File tab,
  printing and find messages, engine and file errors, `docProps/app.xml`'s Application, table style names written
  to the PPTX and the PDF creator all use it. With another name, the upstream site, community and authors' links
  and the `.deckcraft` format (its extension is the upstream name) are left out of the interface, and Save As
  suggests `.pptx`. Tests scan the catalogs and the interface's strings for upstream names.
- **A narrow Picture Format ribbon keeps Crop and Size** (`widgets::ribbon_gallery`): as in PowerPoint, the
  Picture Styles gallery shrinks first (the tiles that don't fit move to its More list) and folds into one Quick
  Styles button when fewer than three fit, so the groups to its right stay in the window. The room for the gallery
  is what the groups after it measured on the previous frame.
- **The notes pane takes a click anywhere in it**: its text field fills the pane's height. Only the first two rows
  took the focus before, so a click lower down left it on the slide and Ctrl+V pasted the cut text back there.
- **Effect Options offers By Paragraph for effects without directions** (Fade, Appear…) on a shape with text, and
  **Presenter View no longer freezes the show on BrowserOS**: a click on the embedded presenter window or the tool bar
  isn't also a click on the slide, and no wasm build renders the next slide on a thread the UI then waits for in
  `recv`. (Both were on the reverted upstream-sync branch, 1c9748d5 and b3be1391.)
- **By Paragraph with several objects selected**: Effect Options offers the Sequence options when any selected
  animated object has text, not only the first one (a picture selected first hid them), and `animation.options`
  `{textBuild}` sets By Paragraph only on animations of shapes with text; the others stay As One Object. The
  directions still come from the first selected animation, each target taking them in its own effect's terms.
- **Slides from Outline reads Word documents** (`deckcraft_pptx::docx_outline`, `slide.fromOutline {text | path | data+name}`):
  the dialog has a button that picks a `.docx`, `.txt` or `.md`. In a Word document the paragraphs with an outline
  level (Heading 1, Heading 2… or a style based on them) become titles and bullets and body text is left out; without
  headings every paragraph is a title. File › Open takes a `.docx` the same way, as a new unsaved presentation.
  Without a Title and Content layout the slides use another one with a title and a text placeholder; with none, the
  command says so.
- **Unchecked check boxes and radio buttons have an outline** (`widgets::checkbox`, `widgets::radio`): they were white on
  the white ribbon and dialogs. **View › Guides in the ribbon adds the two centre guides** to a presentation without any,
  as the `view.guides` command and the canvas menu do; it only set the flag, so nothing appeared.
- **Picture Format has a Picture Effects menu** (shadow, reflection, glow, soft edges, bevel), the same menu as Shape
  Effects.

## License

As the rest of DeckCraft (MIT OR Apache-2.0). `browseros/crates/parking_lot_core` keeps its own license
(MIT OR Apache-2.0, see its `LICENSE-*`).
