//! Lithora's document engine, built on WordCraft's Rust crates
//! (MIT OR Apache-2.0, https://github.com/storytold/wordcraft).
//!
//! The engine opens Word, RTF and OpenDocument files, lays out their pages and draws
//! them as bitmaps. The React interface shows those bitmaps and sends typing, keys,
//! clicks and commands back here. Everything runs inside Lithora: nothing else needs
//! to be installed.
//!
//! Each open document (one per tab) has its own engine session, named by a number.

use serde::Serialize;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tauri::State;
use wordcraft_engine::doc::{Block, PartKind, Pos, StoryRef};
use wordcraft_engine::render::{RenderOptions, render_page};
use wordcraft_engine::{Region, Session};

mod extra;
pub mod guides;
pub mod multi;
pub use extra::*;

/// The open documents, by id.
#[derive(Default)]
pub struct EngineState(Mutex<Documents>);

#[derive(Default)]
pub struct Documents {
    next_id: u32,
    pub(crate) sessions: HashMap<u32, Session>,
    /// Where each document keeps its AutoRecover copy (the app's data folder), once known.
    pub(crate) recovery_dir: Option<PathBuf>,
    /// The custom dictionary file ("Add to dictionary"), once known.
    pub(crate) user_dict: Option<PathBuf>,
    /// What the window last got for each page of each document, by (document, page).
    painted: HashMap<(u32, usize), Painted>,
    /// The pieces of text selected when a Ctrl+drag began, by document.
    held: HashMap<u32, Vec<(Pos, Pos)>>,
}

/// One page as the window last drew it: a fingerprint of what was on it, and of each row
/// of pixels, so the next drawing sends only the rows that changed (or nothing).
struct Painted {
    key: u64,
    width: u32,
    height: u32,
    rows: Vec<u64>,
}

impl EngineState {
    pub(crate) fn lock(&self) -> Result<std::sync::MutexGuard<'_, Documents>, String> {
        self.0.lock().map_err(|_| "the engine stopped".to_string())
    }
}

/// A page's size in points (1/72 inch).
#[derive(Serialize)]
pub struct PageSize {
    pub width: f32,
    pub height: f32,
}

/// A rectangle on one page, in points from the page's top-left corner.
#[derive(Serialize)]
pub struct Mark {
    pub page: usize,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

/// What the interface needs to lay out the pages, draw the cursor and light up the ribbon.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DocState {
    pub id: u32,
    /// The file name shown on the tab.
    pub name: String,
    /// Where the document is saved, if it has been.
    pub path: Option<String>,
    pub pages: Vec<PageSize>,
    pub cursor: Option<Mark>,
    pub selection: Vec<Mark>,
    pub can_undo: bool,
    pub can_redo: bool,
    pub dirty: bool,
    /// Formatting at the cursor: font, size, bold, style and so on (WordCraft's format.state).
    pub format: Value,
    /// The paragraph's own alignment: left, center, right, justify, or null when it comes from its style.
    pub align: Option<String>,
    /// Where the cursor is: "body", "header", "footer", "textBox", "note" or "comment".
    pub story: &'static str,
    /// The cursor is in a table.
    pub in_table: bool,
    /// Vertical alignment where the cursor is: the table cell's in a table, otherwise the
    /// page's (top, center, justify or bottom).
    pub valign: &'static str,
    /// Track Changes is on.
    pub track_changes: bool,
    /// The selected picture, shape or text box's frame, when one is selected.
    pub object: Option<Mark>,
    /// What the selected object is: "picture", "shape" or "textBox".
    pub object_kind: Option<&'static str>,
    /// The frames of all the selected objects when there are several, the first picked first.
    pub objects: Vec<Mark>,
    /// The selected object is a group, which can be taken apart.
    pub object_group: bool,
    /// The selected object floats (it isn't in line with the text), so it can be nudged; of
    /// several, all of them do.
    pub object_floating: bool,
    /// The frame of the text box the cursor is typing in, so its border can be dragged.
    pub text_box: Option<Mark>,
    /// The line spacing of the cursor's paragraph, as a multiple (1, 1.15, 1.5, 2…), when it is one.
    pub line_spacing: Option<f32>,
    /// Format Painter is holding formatting to paint onto the next selection.
    pub painter: bool,
    /// Formatting marks (¶) are shown.
    pub marks: bool,
    /// The document is saved with a password.
    pub encrypted: bool,
}

/// What a command returns: the new state, and the command's own answer (Copy's text, for one).
#[derive(Serialize)]
pub struct CommandReply {
    pub state: DocState,
    pub result: Value,
}

/// The paper and units of the computer's region (A4 in most of the world, Letter in the US).
pub(crate) fn system_region() -> Region {
    Region::from_locale_vars(|name| std::env::var(name).ok(), sys_locale::get_locale)
}

pub(crate) fn lock<'a>(
    state: &'a State<EngineState>,
) -> Result<std::sync::MutexGuard<'a, Documents>, String> {
    state.0.lock().map_err(|_| "the engine stopped".to_string())
}

pub(crate) fn with_doc<T>(
    state: &State<EngineState>,
    doc: u32,
    f: impl FnOnce(&mut Session) -> Result<T, String>,
) -> Result<T, String> {
    let mut docs = lock(state)?;
    let session = docs
        .sessions
        .get_mut(&doc)
        .ok_or("that document is closed")?;
    f(session)
}

fn file_name(s: &Session) -> String {
    s.path
        .as_ref()
        .and_then(|p| p.file_name())
        .map(|n| n.to_string_lossy().into_owned())
        .or_else(|| s.file_name.clone())
        .unwrap_or_else(|| "Document.docx".into())
}

pub(crate) fn doc_state(id: u32, s: &mut Session) -> DocState {
    let layout = s.layout();
    let pages = layout
        .pages
        .iter()
        .map(|p| PageSize {
            width: p.w,
            height: p.h,
        })
        .collect();
    let sel = s.sel_ends().clone();
    let hint = s.page_hint;
    let mark = |page: usize, x: f32, y: f32, width: f32, height: f32| Mark {
        page,
        x,
        y,
        width,
        height,
    };
    // Whole table cells (a row, a column, cells dragged across) shade the cells, an empty one
    // too, as in Word; a column selection each row's piece; text running into a table the
    // whole cells of the rows it takes.
    let (cursor, selection) = if let Some(range) = s.cell_range() {
        let rects = wordcraft_engine::cmd::table_mouse::cell_rects(&layout, &s.doc, range);
        (None, rects.into_iter().map(|(page, r)| mark(page, r.x, r.y, r.w, r.h)).collect())
    } else if !sel.is_collapsed() && let Some(segs) = s.column_segments() {
        let rects = segs
            .iter()
            .flat_map(|(a, b)| layout.selection_rects(&s.doc, a, b, hint))
            .map(|(page, r)| mark(page, r.x, r.y, r.w, r.h))
            .collect();
        (None, rects)
    } else if sel.is_collapsed() {
        let cursor = layout.caret_on(&sel.focus, hint).map(|c| Mark {
            page: c.page,
            x: c.x,
            y: c.top,
            width: c.width.max(0.75),
            height: c.height,
        });
        (cursor, Vec::new())
    } else {
        let (a, b) = sel.ordered();
        let rects = wordcraft_engine::cmd::table_mouse::selection_rects(&layout, &s.doc, &a, &b, hint)
            .into_iter()
            .map(|(page, r)| mark(page, r.x, r.y, r.w, r.h))
            .collect();
        (None, rects)
    };
    let (object, object_kind, object_floating) = match selected_object(s, &layout) {
        Some((m, kind, floating)) => (Some(m), Some(kind), floating),
        None => (None, None, false),
    };
    let (objects, all_float) = multi::frames(s);
    let object_floating = if objects.is_empty() { object_floating } else { all_float };
    let text_box = editing_text_box(s, &layout);
    let format = s.run("format.state", &json!({})).unwrap_or(Value::Null);
    let align = s
        .doc
        .para_at(&s.sel.focus)
        .and_then(|p| p.props.align)
        .map(|a| format!("{a:?}").to_lowercase());
    DocState {
        id,
        name: file_name(s),
        path: s.path.as_ref().map(|p| p.to_string_lossy().into_owned()),
        pages,
        cursor,
        selection,
        can_undo: s.can_undo(),
        can_redo: s.can_redo(),
        dirty: s.dirty,
        format,
        align,
        story: story_kind(s),
        in_table: s.sel.focus.path.cell().is_some(),
        valign: vertical_align(s),
        track_changes: s.doc.settings.track_changes,
        object,
        object_kind,
        object_group: multi::is_group(s),
        objects,
        object_floating,
        text_box,
        line_spacing: s
            .doc
            .para_at(&s.sel.focus)
            .and_then(|p| p.props.line_spacing)
            .and_then(|ls| match ls {
                wordcraft_engine::doc::props::LineSpacing::Multiple(m) => Some(m),
                _ => None,
            }),
        painter: s.painter.is_some(),
        marks: s.view.marks,
        encrypted: s.password.is_some(),
    }
}

/// The vertical alignment of the cursor's table cell, or of its page outside tables.
fn vertical_align(s: &Session) -> &'static str {
    use wordcraft_engine::doc::props::VAlign;
    use wordcraft_engine::doc::section::PageVAlign;
    if let Some((table, r, c)) = s.sel.focus.path.cell() {
        let va = s
            .doc
            .table(s.sel.focus.story, &table)
            .and_then(|t| t.rows.get(r)?.cells.get(c))
            .and_then(|cell| cell.props.valign)
            .unwrap_or_default();
        return match va {
            VAlign::Top => "top",
            VAlign::Center => "center",
            VAlign::Bottom => "bottom",
        };
    }
    match wordcraft_engine::cmd::page::sect(s).valign {
        PageVAlign::Top => "top",
        PageVAlign::Center => "center",
        PageVAlign::Justify => "justify",
        PageVAlign::Bottom => "bottom",
    }
}

/// What kind of text the cursor is in.
fn story_kind(s: &Session) -> &'static str {
    match s.sel.focus.story {
        StoryRef::Body => "body",
        StoryRef::Part(id) => match s.doc.parts.get(&id).map(|p| p.kind) {
            Some(PartKind::Header) => "header",
            Some(PartKind::Footer) => "footer",
            Some(PartKind::TextBox) => "textBox",
            Some(PartKind::Comment) => "comment",
            _ => "note",
        },
    }
}

/// The frame of the picture, shape or text box the selection is exactly, if it is one, with
/// what kind of object it is and whether it floats.
fn selected_object(
    s: &Session,
    layout: &wordcraft_engine::layout::DocLayout,
) -> Option<(Mark, &'static str, bool)> {
    let (a, b) = s.sel.ordered();
    let len = wordcraft_engine::doc::para::OBJ.len_utf8();
    if a.story != b.story || a.path != b.path || b.off != a.off + len {
        return None;
    }
    let hit = layout.find_object(s.page_hint, |o| o.pos() == a)?;
    let kind = if hit.text_box.is_some() {
        "textBox"
    } else if matches!(
        s.doc.para_at(&a).and_then(|p| p.object_at(a.off)),
        Some(wordcraft_engine::doc::para::InlineObject::Image { .. })
    ) {
        "picture"
    } else {
        "shape"
    };
    let mark = Mark {
        page: hit.page,
        x: hit.rect.x,
        y: hit.rect.y,
        width: hit.rect.w,
        height: hit.rect.h,
    };
    Some((mark, kind, hit.floating()))
}

/// The frame of the text box the cursor is in, if it is in one.
fn editing_text_box(s: &Session, layout: &wordcraft_engine::layout::DocLayout) -> Option<Mark> {
    let StoryRef::Part(id) = s.sel.focus.story else {
        return None;
    };
    if s.doc.parts.get(&id).map(|p| p.kind) != Some(PartKind::TextBox) {
        return None;
    }
    let hit = layout.find_object(s.page_hint, |o| o.text_box == Some(id))?;
    Some(Mark {
        page: hit.page,
        x: hit.rect.x,
        y: hit.rect.y,
        width: hit.rect.w,
        height: hit.rect.h,
    })
}

pub(crate) fn run(s: &mut Session, id: &str, params: Value) -> Result<Value, String> {
    s.run(id, &params).map_err(|e| e.to_string())
}

pub(crate) fn add(state: &State<EngineState>, session: Session) -> Result<DocState, String> {
    let mut docs = lock(state)?;
    add_to(&mut docs, session)
}

/// Give a new session the app's folders (AutoRecover copies, the custom dictionary) and the
/// computer's user name for comments and tracked changes, and keep it under a new id.
pub(crate) fn add_to(docs: &mut Documents, mut session: Session) -> Result<DocState, String> {
    docs.next_id += 1;
    let id = docs.next_id;
    // The engine's default author is "WordCraft User"; never show that name in Lithora.
    session.author = user_name().unwrap_or_else(|| "Lithora User".to_string());
    session.user_dict_path = docs.user_dict.clone();
    if let Some(dir) = &docs.recovery_dir
        && let Err(e) = session.enable_recovery(dir.clone(), Arc::new(|| {}))
    {
        log::warn!("AutoRecover is off for this document: {e}");
    }
    let result = doc_state(id, &mut session);
    docs.sessions.insert(id, session);
    Ok(result)
}

/// The signed-in user's name, for comments and tracked changes.
pub(crate) fn user_name() -> Option<String> {
    ["USERNAME", "USER", "LOGNAME"]
        .iter()
        .find_map(|v| std::env::var(v).ok())
        .map(|n| n.trim().to_string())
        .filter(|n| !n.is_empty())
}

/// Open a document in a new tab.
#[tauri::command(async)]
pub fn engine_open(
    state: State<EngineState>,
    path: String,
    password: Option<String>,
) -> Result<DocState, String> {
    let path = PathBuf::from(path);
    let password = password.filter(|p| !p.is_empty());
    let (doc, encrypted) =
        wordcraft_engine::io::open_path_in(&path, password.as_deref(), &system_region()).map_err(
            |e| {
                // The interface asks for the password on these.
                if wordcraft_engine::io::needs_password(&e) {
                    "PASSWORD_REQUIRED".to_string()
                } else if wordcraft_engine::io::wrong_password(&e) {
                    "WRONG_PASSWORD".to_string()
                } else {
                    e
                }
            },
        )?;
    let mut session = Session::new(doc);
    if encrypted && let Some(pw) = &password {
        // Saved again with the same password, as Word does.
        session.password = Some(wordcraft_engine::io::Password::new(pw));
    }
    session.system_region = system_region();
    session.path = Some(path);
    add(&state, session)
}

/// A new blank document on the computer's paper size, in a new tab.
#[tauri::command(async)]
pub fn engine_new(state: State<EngineState>, name: String) -> Result<DocState, String> {
    let region = system_region();
    let mut session = Session::new(wordcraft_engine::blank_document(&region));
    session.system_region = region;
    session.file_name = Some(name);
    session.dirty = false;
    add(&state, session)
}

/// Close a document's tab. Unsaved changes are lost, so the interface asks first.
#[tauri::command(async)]
pub fn engine_close(state: State<EngineState>, doc: u32) -> Result<(), String> {
    let mut docs = lock(&state)?;
    docs.painted.retain(|(d, _), _| *d != doc);
    if let Some(mut s) = docs.sessions.remove(&doc) {
        // Closed on purpose: its AutoRecover copy goes too.
        s.dirty = false;
        s.recovery_tick();
    }
    Ok(())
}

/// A document's pages, cursor and selection.
#[tauri::command(async)]
pub fn engine_state(state: State<EngineState>, doc: u32) -> Result<DocState, String> {
    with_doc(&state, doc, |s| Ok(doc_state(doc, s)))
}

/// Draw one page (0-based) at `scale` pixels per point, sending only what changed since the
/// window last drew it. With `have` false (a new page, a new zoom) the whole page is sent.
///
/// The reply is four little-endian u32s, the page's width and height in pixels and the first
/// row and number of rows sent, followed by those rows' RGBA pixels. No rows: nothing changed.
/// Typing a letter usually changes a few lines of one page, so this is a few kilobytes
/// instead of the whole page's megabytes, and pages the edit didn't touch aren't drawn at all.
#[tauri::command(async)]
pub fn engine_render_page(
    state: State<EngineState>,
    doc: u32,
    page: usize,
    scale: f32,
    have: Option<bool>,
) -> Result<tauri::ipc::Response, String> {
    let mut docs = lock(&state)?;
    paint(&mut docs, doc, page, scale, have.unwrap_or(false)).map(tauri::ipc::Response::new)
}

/// [`engine_render_page`]'s reply.
pub(crate) fn paint(
    docs: &mut Documents,
    doc: u32,
    page: usize,
    scale: f32,
    have: bool,
) -> Result<Vec<u8>, String> {
    let s = docs
        .sessions
        .get_mut(&doc)
        .ok_or("that document is closed")?;
    let layout = s.layout();
    let p = layout.pages.get(page).ok_or("no such page")?;
    let mut opts = RenderOptions::default();
    opts.display.marks = s.view.marks;
    // Editing a header or footer dims the body, as in Word.
    if matches!(s.sel.focus.story, StoryRef::Part(_))
        && matches!(story_kind(s), "header" | "footer")
    {
        opts.display.dim_header = false;
        opts.display.dim_body = true;
    }
    let key = {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (
            page_content_key(p),
            p.number,
            layout.pages.len(),
            scale.to_bits(),
            opts.display.dim_body,
            opts.display.marks,
        )
            .hash(&mut h);
        // Drawn from the document's settings rather than the laid-out page.
        format!(
            "{:?}{:?}",
            s.doc.settings.page_color, s.doc.settings.watermark
        )
        .hash(&mut h);
        h.finish()
    };
    let slot = (doc, page);
    let prev = if have { docs.painted.get(&slot) } else { None };
    if let Some(prev) = prev
        && prev.key == key
    {
        return Ok(page_reply(prev.width, prev.height, 0, 0, &[]));
    }
    let r = render_page(&s.doc, p, scale, &opts);
    let pixels = r.to_straight();
    let row_len = (r.width as usize * 4).max(1);
    let rows: Vec<u64> = pixels.chunks(row_len).map(row_hash).collect();
    let (first, end) = match prev {
        Some(prev) if prev.width == r.width && prev.height == r.height => {
            let same = |i: &usize| prev.rows[*i] == rows[*i];
            let first = (0..rows.len()).find(|i| !same(i)).unwrap_or(rows.len());
            let end = (first..rows.len())
                .rev()
                .find(|i| !same(i))
                .map_or(first, |i| i + 1);
            (first, end)
        }
        _ => (0, rows.len()),
    };
    let reply = page_reply(
        r.width,
        r.height,
        first as u32,
        (end - first) as u32,
        &pixels[first * row_len..end * row_len],
    );
    docs.painted.insert(
        slot,
        Painted {
            key,
            width: r.width,
            height: r.height,
            rows,
        },
    );
    Ok(reply)
}

pub(crate) fn page_reply(
    width: u32,
    height: u32,
    first: u32,
    count: u32,
    pixels: &[u8],
) -> Vec<u8> {
    let mut out = Vec::with_capacity(16 + pixels.len());
    for n in [width, height, first, count] {
        out.extend_from_slice(&n.to_le_bytes());
    }
    out.extend_from_slice(pixels);
    out
}

/// A fingerprint of one row of pixels.
fn row_hash(row: &[u8]) -> u64 {
    let mut h: u64 = 0x9E37_79B9_7F4A_7C15 ^ row.len() as u64;
    let (words, rest) = row.as_chunks::<8>();
    for w in words {
        h = (h ^ u64::from_le_bytes(*w)).wrapping_mul(0xFF51_AFD7_ED55_8CCD);
        h ^= h >> 32;
    }
    for &b in rest {
        h = (h ^ b as u64).wrapping_mul(0xC4CE_B9FE_1A85_EC53);
    }
    h
}

/// A fingerprint of a page's laid-out content: what it shows changes only when this does.
/// From WordCraft's own window (crates/ui-egui/src/canvas.rs, page_content_key). Laid-out
/// paragraphs are shared between layouts until they change, so their addresses say whether
/// their lines did.
fn page_content_key(page: &wordcraft_engine::layout::Page) -> u64 {
    use std::hash::{Hash, Hasher};
    use wordcraft_engine::layout::Placed;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (page.w.to_bits(), page.h.to_bits()).hash(&mut h);
    for list in [&page.items, &page.header, &page.footer] {
        list.len().hash(&mut h);
        for it in list.iter() {
            match it {
                Placed::Lines {
                    para,
                    l0,
                    l1,
                    x,
                    y,
                    turn,
                    ..
                } => {
                    (
                        Arc::as_ptr(para) as usize,
                        l0,
                        l1,
                        x.to_bits(),
                        y.to_bits(),
                        turn,
                    )
                        .hash(&mut h);
                }
                Placed::Fill { rect, color } => format!("{rect:?}{color:?}").hash(&mut h),
                Placed::Rule {
                    x0,
                    y0,
                    x1,
                    y1,
                    border,
                } => format!("{x0}{y0}{x1}{y1}{border:?}").hash(&mut h),
                Placed::Image {
                    rect, media, spin, ..
                } => format!("{rect:?}{media}{spin:?}").hash(&mut h),
                Placed::Shape {
                    rect,
                    kind,
                    fill,
                    stroke,
                    stroke_width,
                    effects,
                    freeform,
                    spin,
                    extra,
                    ..
                } => {
                    format!("{rect:?}{kind:?}{fill:?}{stroke:?}{stroke_width}{effects:?}{spin:?}{extra:?}").hash(&mut h);
                    freeform
                        .as_ref()
                        .map(|f| Arc::as_ptr(f) as usize)
                        .hash(&mut h);
                }
                Placed::Graphic {
                    rect,
                    graphic,
                    spin,
                    ..
                } => {
                    (
                        Arc::as_ptr(graphic) as usize,
                        rect.x.to_bits(),
                        rect.y.to_bits(),
                        rect.w.to_bits(),
                        rect.h.to_bits(),
                    )
                        .hash(&mut h);
                    format!("{spin:?}").hash(&mut h)
                }
                Placed::Clip { rect, spin, items } => {
                    format!("{rect:?}{spin:?}{items:?}").hash(&mut h)
                }
                Placed::Cell { .. } | Placed::Object { .. } => {}
            }
        }
    }
    h.finish()
}

/// Type text at the cursor, replacing any selection.
#[tauri::command(async)]
pub fn engine_type(state: State<EngineState>, doc: u32, text: String) -> Result<DocState, String> {
    with_doc(&state, doc, |s| {
        run(s, "text.insert", json!({ "text": text }))?;
        Ok(doc_state(doc, s))
    })
}

/// Run the command bound to a key such as `Mod+B`, `Shift+Left` or `Backspace`, as
/// WordCraft's own window does. Returns `None` when no command is bound to the key.
#[tauri::command(async)]
pub fn engine_key(
    state: State<EngineState>,
    doc: u32,
    key: String,
) -> Result<Option<DocState>, String> {
    with_doc(&state, doc, |s| {
        let reg = s.registry.clone();
        if let Some(spec) = s.keymap.resolve(&reg, &key) {
            multi::run(s, spec.id, json!({}))?;
            return Ok(Some(doc_state(doc, s)));
        }
        // Shift extends caret movement when nothing is bound to the shifted key.
        if let Some(plain) = key.strip_prefix("Shift+").map(str::to_string).or_else(|| {
            key.contains("+Shift+")
                .then(|| key.replacen("+Shift+", "+", 1))
        }) && let Some(spec) = s.keymap.resolve(&reg, &plain)
        {
            let params = if spec.id.starts_with("caret.") {
                Some(json!({ "extend": true }))
            } else if spec.id == "text.backspace" {
                Some(json!({}))
            } else {
                None
            };
            if let Some(params) = params {
                multi::run(s, spec.id, params)?;
                return Ok(Some(doc_state(doc, s)));
            }
        }
        Ok(None)
    })
}

/// Put the cursor at a point on a page (0-based page, points from its top-left).
/// With `extend`, the selection grows to that point instead.
#[tauri::command(async)]
pub fn engine_click(
    state: State<EngineState>,
    doc: u32,
    page: usize,
    x: f32,
    y: f32,
    extend: bool,
) -> Result<DocState, String> {
    with_doc(&state, doc, |s| {
        click_at(s, page, x, y, extend)?;
        Ok(doc_state(doc, s))
    })
}

/// What a click (or, with `extend`, a drag) at a point on a page does to the cursor.
pub(crate) fn click_at(
    s: &mut Session,
    page: usize,
    x: f32,
    y: f32,
    extend: bool,
) -> Result<(), String> {
    if extend {
        let layout = s.layout();
        let story = s.sel.focus.story;
        if let Some(pos) = cell_hit(&layout, page, x, y, story).or_else(|| layout.hit(page, x, y, story)) {
            run(s, "caret.set", json!({ "pos": pos, "extend": true }))?;
        }
        return Ok(());
    }
    // A click on a picture or shape selects it, and so does one on a text box's border (inside
    // it, the click goes into its text).
    let story = s.sel.focus.story;
    let layout = s.layout();
    let hit = layout.object_at_in(page, x, y, 3.0, story).or_else(|| {
        // From a text box or a note, the main text's objects (the text box itself among them).
        (!matches!(story_kind(s), "body" | "header" | "footer"))
            .then(|| layout.object_at(page, x, y, 3.0))
            .flatten()
    });
    if let Some(hit) = hit {
        let a = hit.pos();
        let b = Pos {
            off: a.off + wordcraft_engine::doc::para::OBJ.len_utf8(),
            ..a.clone()
        };
        s.page_hint = page;
        // (The first of several is selected already, which select.range takes for no change.)
        s.also_selected.clear();
        run(s, "select.range", json!({ "anchor": a, "focus": b }))?;
        return Ok(());
    }
    // Like Word, one click moves between the body, footnotes and text boxes (headers and
    // footers need a double click). A click on blank page while in a note goes back to
    // the body.
    let target = match story_kind(s) {
        "header" | "footer" => story,
        _ => layout.story_at(page, x, y).unwrap_or(StoryRef::Body),
    };
    // Anywhere inside a table cell puts the cursor in that cell, like a spreadsheet: not in
    // whichever cell's text happens to be nearest.
    if let Some(pos) = cell_hit(&layout, page, x, y, target) {
        s.page_hint = page;
        run(s, "caret.set", json!({ "pos": pos }))?;
        return Ok(());
    }
    // A click beside the text (in a margin) is not an error: the cursor stays put.
    let _ = run(
        s,
        "caret.set",
        json!({ "page": page, "x": x, "y": y, "story": target }),
    );
    Ok(())
}

/// The position in the table cell under (x, y) on `page`, in `story`: the line of the cell
/// across that height (the first above its text, the last below it), at that x. Of nested
/// tables the innermost cell wins. None outside cells, or in a cell with no upright text here.
pub(crate) fn cell_hit(
    layout: &wordcraft_engine::layout::DocLayout,
    page: usize,
    x: f32,
    y: f32,
    story: StoryRef,
) -> Option<Pos> {
    use wordcraft_engine::layout::Placed;
    let p = layout.pages.get(page)?;
    let mut cell: Option<Vec<u32>> = None;
    for it in p.items.iter().chain(p.header.iter()).chain(p.footer.iter()) {
        if let Placed::Cell {
            rect,
            covered: false,
            table,
            row,
            cell: c,
            story: s,
            ..
        } = it
            && *s == story
            && x >= rect.x
            && x <= rect.x + rect.w
            && y >= rect.y
            && y <= rect.y + rect.h
        {
            let mut prefix = table.0.clone();
            prefix.push(*row as u32);
            prefix.push(*c as u32);
            if cell.as_ref().is_none_or(|b| prefix.len() > b.len()) {
                cell = Some(prefix);
            }
        }
    }
    let cell = cell?;
    let in_cell = |l: &&wordcraft_engine::layout::hit::LineHit| {
        l.path.0.len() > cell.len() && l.path.0.starts_with(&cell)
    };
    let lines = wordcraft_engine::layout::hit::page_lines(p, story);
    let gap = |v: f32, lo: f32, hi: f32| (lo - v).max(v - hi).max(0.0);
    if let Some(best) = lines.iter().filter(in_cell).min_by(|a, b| {
        gap(y, a.top, a.bottom)
            .total_cmp(&gap(y, b.top, b.bottom))
            .then(gap(x, a.left, a.right).total_cmp(&gap(x, b.left, b.right)))
    }) {
        return Some(Pos {
            story: best.story,
            path: best.path.clone(),
            off: best.para.off_at_x(best.li, x - best.x),
        });
    }
    // A row split across pages: this part of the cell is empty because its text is on another
    // page. The cursor goes to the end of the text before (or the start of the text after).
    let end_of = |l: &wordcraft_engine::layout::hit::LineHit| Pos {
        story: l.story,
        path: l.path.clone(),
        off: l.para.off_at_x(l.li, l.right - l.x + 1.0),
    };
    for q in (0..page).rev() {
        let lines = wordcraft_engine::layout::hit::page_lines(&layout.pages[q], story);
        if let Some(l) = lines.iter().rev().find(in_cell) {
            return Some(end_of(l));
        }
    }
    for q in page + 1..layout.pages.len() {
        let lines = wordcraft_engine::layout::hit::page_lines(&layout.pages[q], story);
        if let Some(l) = lines.iter().find(|l| in_cell(l)) {
            return Some(Pos {
                story: l.story,
                path: l.path.clone(),
                off: l.para.off_at_x(l.li, l.left - l.x - 1.0),
            });
        }
    }
    None
}

/// What a table has under the pointer, so the page can show the right mouse pointer and a
/// press can resize or select, as in Word and spreadsheets.
#[derive(Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TableSpot {
    /// "column" (a column border: drag left and right), "row" (a row's bottom border: drag up
    /// and down), "corner" (the resize handle), "selectColumn" (just above a column),
    /// "selectRow" (left of a row) or "selectTable" (the move handle).
    pub kind: &'static str,
    /// The border's line, page points: from (x0, y0) to (x1, y1).
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
    /// An insert button's centre ("insertRow", "insertColumn").
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cx: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cy: Option<f32>,
}

/// How near a border (points) the pointer has to be to grab it.
const BORDER_REACH: f32 = 3.0;

pub(crate) fn table_spot(s: &mut Session, page: usize, x: f32, y: f32) -> Option<TableSpot> {
    use wordcraft_engine::cmd::{table_mouse, table_resize};
    let layout = s.layout();
    let story = match story_kind(s) {
        "header" | "footer" => s.sel.focus.story,
        _ => StoryRef::Body,
    };
    if let Some(t) = table_resize::resize_target(&layout, &s.doc, page, x, y, BORDER_REACH)
        .filter(|t| t.story == story)
    {
        let (left, right, top, bottom) = (t.left(), t.right(), t.top(), t.bottom());
        return Some(match t.edge {
            table_resize::Edge::Column(line) => {
                let gx = t.cols.get(line).copied().unwrap_or(x);
                TableSpot { kind: "column", x0: gx, y0: top, x1: gx, y1: bottom, cx: None, cy: None }
            }
            table_resize::Edge::Row(row) => {
                let gy = t.rows.iter().find(|r| r.row == row).map_or(y, |r| r.bottom);
                TableSpot { kind: "row", x0: left, y0: gy, x1: right, y1: gy, cx: None, cy: None }
            }
            table_resize::Edge::Corner => TableSpot { kind: "corner", x0: right, y0: bottom, x1: right, y1: bottom, cx: None, cy: None },
        });
    }
    let t = table_mouse::target_at(&layout, &s.doc, story, page, x, y, BORDER_REACH)?;
    let kind = match t.spot {
        table_mouse::Spot::Column(_) => "selectColumn",
        table_mouse::Spot::Row(_) => "selectRow",
        // The move handle: a drag moves the table, a click selects it.
        table_mouse::Spot::Handle => {
            let g = &t.geom;
            let kind = if table_mouse::movable(g) { "moveTable" } else { "selectTable" };
            return Some(TableSpot { kind, x0: g.left(), y0: g.top(), x1: g.right(), y1: g.bottom(), cx: None, cy: None });
        }
        // Word's "+" beside a row border or above a column border: a click adds one there.
        table_mouse::Spot::InsertRow(_) | table_mouse::Spot::InsertColumn(_) => {
            let m = table_mouse::insert_mark(&t)?;
            let kind = if matches!(t.spot, table_mouse::Spot::InsertRow(_)) { "insertRow" } else { "insertColumn" };
            return Some(TableSpot {
                kind,
                x0: m.from.0,
                y0: m.from.1,
                x1: m.to.0,
                y1: m.to.1,
                cx: Some(m.center.0),
                cy: Some(m.center.1),
            });
        }
        // A click along a cell's left edge puts the cursor there, like anywhere else in it.
        _ => return None,
    };
    Some(TableSpot { kind, x0: x, y0: y, x1: x, y1: y, cx: None, cy: None })
}

/// What a table has under a point on a page (see [`TableSpot`]); null away from tables.
#[tauri::command(async)]
pub fn engine_table_spot(
    state: State<EngineState>,
    doc: u32,
    page: usize,
    x: f32,
    y: f32,
) -> Result<Option<TableSpot>, String> {
    with_doc(&state, doc, |s| Ok(table_spot(s, page, x, y)))
}

/// A double click: in the header or footer area it goes in to edit it (making one if the page
/// has none), in the body it comes back out; anywhere else it selects the word.
#[tauri::command(async)]
pub fn engine_double_click(
    state: State<EngineState>,
    doc: u32,
    page: usize,
    x: f32,
    y: f32,
) -> Result<DocState, String> {
    with_doc(&state, doc, |s| {
        let story = s.sel.focus.story;
        let layout = s.layout();
        let kind = story_kind(s);
        let in_hf = matches!(kind, "header" | "footer");
        if let Some((shown, header)) = layout.header_footer_zone(page, y)
            && (story == StoryRef::Body || (in_hf && shown != Some(story)))
        {
            let id = if header {
                "insert.editHeader"
            } else {
                "insert.editFooter"
            };
            run(s, id, json!({ "page": page }))?;
            let story = s.sel.focus.story;
            if let Some(pos) = s.layout().hit(page, x, y, story) {
                let _ = run(s, "caret.set", json!({ "pos": pos }));
            }
            return Ok(doc_state(doc, s));
        }
        if in_hf && layout.header_footer_zone(page, y).is_none() {
            let _ = run(s, "insert.closeHeader", json!({}));
            if let Some(pos) = s.layout().hit(page, x, y, StoryRef::Body) {
                let _ = run(s, "caret.set", json!({ "pos": pos }));
            }
            return Ok(doc_state(doc, s));
        }
        let _ = run(s, "caret.set", json!({ "page": page, "x": x, "y": y }));
        let _ = run(s, "select.word", json!({}));
        Ok(doc_state(doc, s))
    })
}

/// Run an engine command by id, such as `format.bold`, `edit.copy` or `insert.table`.
#[tauri::command(async)]
pub fn engine_command(
    state: State<EngineState>,
    doc: u32,
    command: String,
    params: Option<Value>,
) -> Result<CommandReply, String> {
    with_doc(&state, doc, |s| {
        let pasting = command.starts_with("edit.paste");
        let before = if pasting {
            s.doc.body.clone()
        } else {
            Vec::new()
        };
        let params = params.unwrap_or_else(|| json!({}));
        add_missing_builtin_style(s, &command, &params);
        equation_on_its_own_line(s, &command, &params)?;
        let result = multi::run(s, &command, params)?;
        if pasting {
            fit_pasted_tables(s, &before);
        }
        Ok(CommandReply {
            state: doc_state(doc, s),
            result,
        })
    })
}

/// Tables copied from another program (a web page, or Word with wider margins) can be wider
/// than this document's text column, and would run off the page. Shrink the tables a paste
/// added to the text width, keeping their column proportions. `before` is the body before
/// the paste: blocks it shares were already there.
fn fit_pasted_tables(s: &mut Session, before: &[Arc<Block>]) {
    let max_w = s
        .doc
        .sections()
        .iter()
        .map(|(_, sp)| sp.text_width())
        .fold(f32::INFINITY, f32::min);
    if !max_w.is_finite() || max_w <= 36.0 {
        return;
    }
    let mut changed = false;
    for block in s.doc.body.iter_mut() {
        if before.iter().any(|old| Arc::ptr_eq(old, block)) {
            continue;
        }
        let Block::Table(table) = &**block else {
            continue;
        };
        let indent = table.props.indent.unwrap_or(0.0).max(0.0);
        let total: f32 = table.grid.iter().sum::<f32>() + indent;
        // A point or two over is how Word lays out cell padding; leave those alone.
        if total <= max_w + 2.0 {
            continue;
        }
        let k = max_w / total;
        if let Block::Table(table) = Arc::make_mut(block) {
            for w in &mut table.grid {
                *w *= k;
            }
            if let Some(w) = &mut table.props.width {
                *w *= k;
            }
            if let Some(i) = &mut table.props.indent {
                *i *= k;
            }
            for row in &mut table.rows {
                for cell in &mut row.cells {
                    if let Some(w) = &mut cell.props.width {
                        *w *= k;
                    }
                }
            }
            changed = true;
        }
    }
    if changed {
        s.relayout();
    }
}

/// Save the document: to `path` when given (the format follows its extension: docx, doc,
/// rtf, odt, pdf, html, md, txt and more), else over the file it was opened from.
#[tauri::command(async)]
pub fn engine_save(
    state: State<EngineState>,
    doc: u32,
    path: Option<String>,
) -> Result<DocState, String> {
    with_doc(&state, doc, |s| {
        match path {
            Some(path) => run(s, "file.saveAs", json!({ "path": path }))?,
            None if s.path.is_some() => run(s, "file.save", json!({}))?,
            None => return Err("choose where to save the document".into()),
        };
        Ok(doc_state(doc, s))
    })
}

/// Font families the engine can draw, for the font menu.
#[tauri::command(async)]
pub fn engine_fonts(state: State<EngineState>, doc: u32) -> Result<Value, String> {
    with_doc(&state, doc, |s| {
        let r = run(s, "font.list", json!({ "all": true }))?;
        Ok(r.get("families").cloned().unwrap_or_else(|| json!([])))
    })
}

/// Documents passed on the command line (`lithora report.docx`).
#[tauri::command]
pub fn startup_files() -> Vec<String> {
    let cwd = std::env::current_dir().unwrap_or_default();
    files_from_args(std::env::args_os().skip(1), &cwd)
}

/// The existing files named on a command line, as absolute paths (relative ones are taken
/// from `cwd`, the folder the command was started in).
pub fn files_from_args<I, S>(args: I, cwd: &std::path::Path) -> Vec<String>
where
    I: IntoIterator<Item = S>,
    S: Into<std::ffi::OsString>,
{
    args.into_iter()
        .map(|a| PathBuf::from(a.into()))
        .map(|p| if p.is_absolute() { p } else { cwd.join(p) })
        .filter(|p| p.is_file())
        .map(|p| p.to_string_lossy().into_owned())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_line_files_become_absolute_paths() {
        let dir = std::env::temp_dir().join(format!("lithora-args-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.docx"), b"x").unwrap();
        let found = files_from_args(["a.docx", "--flag", "missing.docx"], &dir);
        assert_eq!(
            found,
            vec![dir.join("a.docx").to_string_lossy().into_owned()]
        );
    }

    fn text(s: &Session) -> String {
        let bytes = wordcraft_engine::io::save_bytes("out.txt", &s.doc).unwrap();
        String::from_utf8_lossy(&bytes).trim().to_string()
    }

    fn session_for(name: &str, body: &str) -> Session {
        let dir = std::env::temp_dir().join(format!("lithora-test-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(name);
        std::fs::write(&path, body).unwrap();
        let (doc, _) = wordcraft_engine::io::open_path_in(&path, None, &Region::default()).unwrap();
        Session::new(doc)
    }

    #[test]
    fn opens_rtf_with_armenian_and_russian_text() {
        let mut s = session_for(
            "a.rtf",
            r"{\rtf1\ansi\deff0{\fonttbl{\f0 Arial;}}\f0 \u1344?\u1377?\u1397? \u1055?\u1088?\u1080?\par}",
        );
        assert_eq!(text(&s), "Հայ При");
        let st = doc_state(1, &mut s);
        assert_eq!(st.pages.len(), 1);
        assert!(st.cursor.is_some());
    }

    #[test]
    fn typing_and_keys_edit_the_document() {
        let mut s = session_for("b.txt", "world");
        run(&mut s, "text.insert", json!({ "text": "Բարև " })).unwrap();
        assert_eq!(text(&s), "Բարև world");
        let reg = s.registry.clone();
        let spec = s.keymap.resolve(&reg, "Backspace").unwrap();
        assert_eq!(spec.id.to_string(), "text.backspace");
    }

    #[test]
    fn saves_docx_rtf_and_pdf_that_reopen() {
        let mut s = session_for("d.txt", "Բարև Привет");
        let dir = std::env::temp_dir().join(format!("lithora-test-{}-save", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for ext in ["docx", "rtf", "odt"] {
            let out = dir.join(format!("out.{ext}"));
            run(
                &mut s,
                "file.saveAs",
                json!({ "path": out.to_string_lossy() }),
            )
            .unwrap();
            let (doc, _) =
                wordcraft_engine::io::open_path_in(&out, None, &Region::default()).unwrap();
            assert_eq!(text(&Session::new(doc)), "Բարև Привет", "{ext} round trip");
        }
        let pdf = dir.join("out.pdf");
        run(
            &mut s,
            "file.saveAs",
            json!({ "path": pdf.to_string_lossy() }),
        )
        .unwrap();
        assert!(std::fs::read(&pdf).unwrap().starts_with(b"%PDF"));
    }

    #[test]
    fn renders_a_page_to_pixels() {
        let mut s = session_for("c.txt", "Lithora");
        let layout = s.layout();
        let r = render_page(&s.doc, &layout.pages[0], 0.5, &RenderOptions::default());
        assert_eq!(r.pixels.len(), (r.width * r.height * 4) as usize);
    }

    #[test]
    fn redraws_send_only_what_changed() {
        let header = |r: &[u8]| -> [u32; 4] {
            std::array::from_fn(|i| u32::from_le_bytes(r[i * 4..i * 4 + 4].try_into().unwrap()))
        };
        let mut docs = Documents::default();
        let body = "First paragraph.\n".repeat(80) + "Last line";
        docs.sessions.insert(1, session_for("d.txt", &body));
        let pages = docs.sessions.get_mut(&1).unwrap().layout().pages.len();
        assert!(pages >= 2, "two pages to test with");
        // The first drawing sends the whole page.
        let r = paint(&mut docs, 1, 0, 1.0, false).unwrap();
        let [w, h, first, count] = header(&r);
        assert_eq!((first, count), (0, h));
        assert_eq!(r.len(), 16 + (w * h * 4) as usize);
        // Nothing changed: nothing sent.
        let r = paint(&mut docs, 1, 0, 1.0, true).unwrap();
        assert_eq!(header(&r)[3], 0);
        assert_eq!(r.len(), 16);
        // Typing on the first page sends a band of it, and leaves the last page alone.
        paint(&mut docs, 1, pages - 1, 1.0, false).unwrap();
        let s = docs.sessions.get_mut(&1).unwrap();
        run(s, "caret.docStart", json!({})).unwrap();
        run(s, "text.insert", json!({ "text": "Typed " })).unwrap();
        let r = paint(&mut docs, 1, 0, 1.0, true).unwrap();
        let [_, h, first, count] = header(&r);
        assert!(
            count > 0 && count < h / 4,
            "a band of the page, not all of it: rows {first}+{count} of {h}"
        );
        assert_eq!(
            header(&paint(&mut docs, 1, pages - 1, 1.0, true).unwrap())[3],
            0
        );
        // Without what was drawn before (a new zoom), the whole page again.
        let r = paint(&mut docs, 1, 0, 1.0, false).unwrap();
        assert_eq!(header(&r)[3], header(&r)[1]);
    }

    /// Compare the screen and PDF export by eye: LITHORA_FILE=doc.docx LITHORA_OUT=dir
    /// cargo test --lib screen_and_pdf -- --ignored
    #[test]
    #[ignore]
    fn screen_and_pdf_of_a_file() {
        let (Ok(file), Ok(out)) = (std::env::var("LITHORA_FILE"), std::env::var("LITHORA_OUT")) else {
            return;
        };
        let (doc, _) =
            wordcraft_engine::io::open_path_in(std::path::Path::new(&file), None, &Region::default())
                .unwrap();
        let mut docs = Documents::default();
        docs.sessions.insert(1, Session::new(doc));
        let pages = docs.sessions.get_mut(&1).unwrap().layout().pages.len();
        for page in 0..pages {
            let r = paint(&mut docs, 1, page, 2.0, false).unwrap();
            let w = u32::from_le_bytes(r[0..4].try_into().unwrap());
            let h = u32::from_le_bytes(r[4..8].try_into().unwrap());
            std::fs::write(format!("{out}/screen-{page}.rgba-{w}x{h}"), &r[16..]).unwrap();
        }
        let s = docs.sessions.get_mut(&1).unwrap();
        run(s, "file.printPdf", json!({ "path": format!("{out}/export.pdf") })).unwrap();
    }

    /// Click the middle of every table cell of a file: LITHORA_FILE=doc cargo test --lib
    /// every_cell_of_a_file -- --ignored --nocapture
    #[test]
    #[ignore]
    fn every_cell_of_a_file_takes_a_click() {
        use wordcraft_engine::layout::Placed;
        let Ok(file) = std::env::var("LITHORA_FILE") else { return };
        let (doc, _) =
            wordcraft_engine::io::open_path_in(std::path::Path::new(&file), None, &Region::default())
                .unwrap();
        let mut s = Session::new(doc);
        let layout = s.layout();
        let (mut ok, mut bad) = (0, 0);
        for (pi, p) in layout.pages.iter().enumerate() {
            for it in &p.items {
                if let Placed::Cell { rect, covered: false, table, row, cell, .. } = it {
                    let mut want = table.0.clone();
                    want.push(*row as u32);
                    want.push(*cell as u32);
                    for (fx, fy) in [(0.5, 0.5), (0.9, 0.9), (0.1, 0.2)] {
                        let (x, y) = (rect.x + rect.w * fx, rect.y + rect.h * fy);
                        click_at(&mut s, pi, x, y, false).unwrap();
                        let got = &s.sel.focus.path.0;
                        if got.starts_with(&want) {
                            ok += 1;
                        } else {
                            bad += 1;
                            println!("page {pi} cell {want:?} at ({x:.0},{y:.0}) -> {got:?} story {:?}", s.sel.focus.story);
                        }
                    }
                }
            }
        }
        println!("{ok} ok, {bad} missed");
        assert_eq!(bad, 0);
    }

    #[test]
    fn a_click_on_the_part_of_a_row_carried_to_the_next_page_lands_in_its_cell() {
        use wordcraft_engine::layout::Placed;
        // A tall first cell that runs onto page 2, beside a short "P" and an empty cell.
        let long = "A line of the steps column. ".repeat(150);
        let rtf = format!(
            r"{{\rtf1\ansi\deff0{{\fonttbl{{\f0 Times New Roman;}}}}
\trowd\cellx3000\cellx6000\cellx9000 {long}\cell P\cell \cell\row
\pard\par}}"
        );
        let mut s = session_for("split.rtf", &rtf);
        let layout = s.layout();
        assert!(layout.pages.len() >= 2, "the row runs onto a second page");
        for want in [1usize, 2] {
            let r = layout.pages[1]
                .items
                .iter()
                .find_map(|it| match it {
                    Placed::Cell { rect, cell, .. } if *cell == want => Some(*rect),
                    _ => None,
                })
                .expect("the row's second part is on page 2");
            click_at(&mut s, 1, r.x + r.w / 2.0, r.y + r.h / 2.0, false).unwrap();
            assert_eq!(s.sel.focus.path.0.get(2).copied(), Some(want as u32), "cell {want}");
            // At the end of the cell's text, so typing adds to it.
            let len = s.doc.para(s.sel.focus.story, &s.sel.focus.path).map_or(0, |p| p.text.len());
            assert_eq!(s.sel.focus.off, len, "cell {want}");
        }
    }

    #[test]
    fn selected_table_columns_are_shaded() {
        use wordcraft_engine::layout::Placed;
        let rtf = r"{\rtf1\ansi\deff0{\fonttbl{\f0 Times New Roman;}}
\trowd\cellx3000\cellx6000 a\cell b\cell\row
\trowd\cellx3000\cellx6000 c\cell \cell\row
\pard\par}";
        let mut s = session_for("cols.rtf", rtf);
        let layout = s.layout();
        let r = layout.pages[0]
            .items
            .iter()
            .find_map(|it| match it {
                Placed::Cell { rect, row: 0, cell: 1, .. } => Some(*rect),
                _ => None,
            })
            .unwrap();
        let (x, y) = (r.x + r.w / 2.0, r.y - 2.0);
        assert_eq!(table_spot(&mut s, 0, x, y).map(|t| t.kind), Some("selectColumn"));
        run(&mut s, "table.selectAt", json!({ "page": 0, "x": x, "y": y })).unwrap();
        let state = doc_state(1, &mut s);
        assert_eq!(state.selection.len(), 2, "both cells of the column, the empty one too");
        // A column border is grabbed for resizing.
        assert_eq!(table_spot(&mut s, 0, r.x, r.y + r.h / 2.0).map(|t| t.kind), Some("column"));
    }

    #[test]
    fn a_click_anywhere_in_a_table_cell_lands_in_that_cell() {
        use wordcraft_engine::layout::Placed;
        // Three columns: long text that wraps, a short "P", and an empty cell, as in a test plan.
        let long = "Steps that wrap over several lines of this narrow column. ".repeat(4);
        let rtf = format!(
            r"{{\rtf1\ansi\deff0{{\fonttbl{{\f0 Times New Roman;}}}}
\trowd\cellx3000\cellx6000\cellx9000 {long}\cell P\cell \cell\row
\pard\par}}"
        );
        let mut s = session_for("cells.rtf", &rtf);
        let layout = s.layout();
        let rect = |want: usize| {
            layout.pages[0]
                .items
                .iter()
                .find_map(|it| match it {
                    Placed::Cell { rect, cell, .. } if *cell == want => Some(*rect),
                    _ => None,
                })
                .expect("the cell is laid out")
        };
        let cell_of = |s: &Session| s.sel.focus.path.0.get(2).copied();
        for want in [1usize, 2, 0] {
            let r = rect(want);
            // Low down and to the right in the cell, far from its text, and near its left edge.
            for (x, y) in [
                (r.x + r.w * 0.8, r.y + r.h * 0.85),
                (r.x + r.w * 0.5, r.y + r.h * 0.5),
                (r.x + 1.0, r.y + r.h * 0.9),
            ] {
                click_at(&mut s, 0, x, y, false).unwrap();
                assert_eq!(cell_of(&s), Some(want as u32), "click at ({x}, {y}) in cell {want}");
            }
        }
    }

    #[test]
    fn pasted_tables_wider_than_the_page_are_fitted() {
        let mut s = Session::new(wordcraft_engine::blank_document(&Region::default()));
        let text_width = s.doc.sections()[0].1.text_width();
        let html = "<table border=1 width=900 style='width:675pt'><tr><td width=300>a</td><td width=600>b</td></tr></table>";
        let before = s.doc.body.clone();
        run(
            &mut s,
            "edit.paste",
            json!({ "html": html, "text": "a\tb" }),
        )
        .unwrap();
        fit_pasted_tables(&mut s, &before);
        let table = s
            .doc
            .body
            .iter()
            .find_map(|b| match &**b {
                Block::Table(t) => Some(t.clone()),
                _ => None,
            })
            .expect("the paste added a table");
        let total: f32 = table.grid.iter().sum();
        assert!(
            total <= text_width + 2.0,
            "table {total}pt, text {text_width}pt"
        );
    }

    #[test]
    fn rtf_row_heights_are_kept_and_saved() {
        use wordcraft_engine::doc::props::HeightRule;
        let rtf = r"{\rtf1\ansi\deff0{\fonttbl{\f0 Times New Roman;}}
\trowd\trrh1440\trkeep\cellx3000\cellx9000 a\cell b\cell\row
\trowd\trrh-400\cellx3000\cellx9000 c\cell d\cell\row
\pard\par}";
        let rows = |s: &Session| {
            s.doc
                .body
                .iter()
                .find_map(|b| match &**b {
                    Block::Table(t) => Some(
                        t.rows
                            .iter()
                            .map(|r| (r.props.height, r.props.height_rule, r.props.cant_split))
                            .collect::<Vec<_>>(),
                    ),
                    _ => None,
                })
                .expect("a table")
        };
        let expected = vec![
            (Some(72.0), HeightRule::AtLeast, true),
            (Some(20.0), HeightRule::Exact, false),
        ];
        let mut s = session_for("rows.rtf", rtf);
        assert_eq!(rows(&s), expected);
        let dir = std::env::temp_dir().join(format!("lithora-test-{}-rows", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let out = dir.join("rows.rtf");
        run(
            &mut s,
            "file.saveAs",
            json!({ "path": out.to_string_lossy() }),
        )
        .unwrap();
        let (doc, _) = wordcraft_engine::io::open_path_in(&out, None, &Region::default()).unwrap();
        assert_eq!(rows(&Session::new(doc)), expected, "RTF round trip");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Times keystrokes: the edit, the cursor state and the page's drawing, and how much of the
    /// page goes to the window (cargo test --release -- --ignored --nocapture typing_timing).
    #[test]
    #[ignore]
    fn typing_timing() {
        let para = "Lorem ipsum dolor sit amet, consectetur adipiscing elit, sed do eiusmod tempor incididunt ut labore et dolore magna aliqua. Հայերեն տեքստ և русский текст здесь.\n";
        let mut docs = Documents::default();
        docs.sessions
            .insert(1, session_for("long.txt", &para.repeat(300)));
        let s = docs.sessions.get_mut(&1).unwrap();
        println!("pages: {}", s.layout().pages.len());
        run(s, "caret.docEnd", json!({})).unwrap();
        let page = doc_state(1, s).cursor.unwrap().page;
        paint(&mut docs, 1, page, 2.0, false).unwrap();
        paint(&mut docs, 1, page - 1, 2.0, false).unwrap();
        for round in 0..5 {
            let t = std::time::Instant::now();
            let s = docs.sessions.get_mut(&1).unwrap();
            run(s, "text.insert", json!({ "text": "x" })).unwrap();
            doc_state(1, s);
            let t1 = t.elapsed();
            let sent = paint(&mut docs, 1, page, 2.0, true).unwrap().len();
            let t2 = t.elapsed();
            let other = paint(&mut docs, 1, page - 1, 2.0, true).unwrap().len();
            let t3 = t.elapsed();
            println!(
                "key {round}: edit+state {t1:?}, its page {:?} ({sent} bytes), page above {:?} ({other} bytes)",
                t2 - t1,
                t3 - t2
            );
        }
    }

    /// Renders every page of $LITHORA_RENDER_FILE to PPM images in $LITHORA_RENDER_OUT.
    #[test]
    #[ignore]
    fn render_file_to_images() {
        let file = std::env::var("LITHORA_RENDER_FILE").unwrap();
        let out = std::env::var("LITHORA_RENDER_OUT").unwrap();
        let mut s = if file.ends_with(".html") {
            // Paste the HTML into a blank document, as copying from Word does.
            let mut s = Session::new(wordcraft_engine::blank_document(&system_region()));
            let html = std::fs::read_to_string(&file).unwrap();
            let before = s.doc.body.clone();
            run(&mut s, "edit.paste", json!({ "html": html, "text": "x" })).unwrap();
            fit_pasted_tables(&mut s, &before);
            s
        } else {
            let (doc, _) = wordcraft_engine::io::open_path_in(
                std::path::Path::new(&file),
                None,
                &system_region(),
            )
            .unwrap();
            Session::new(doc)
        };
        let layout = s.layout();
        for (i, page) in layout.pages.iter().enumerate() {
            let r = render_page(&s.doc, page, 1.5, &RenderOptions::default());
            let (w, h) = (r.width, r.height);
            let pixels = r.to_straight();
            let mut ppm = format!("P6 {w} {h} 255\n").into_bytes();
            for px in pixels.chunks(4) {
                let a = px[3] as u32;
                for c in &px[..3] {
                    ppm.push(((*c as u32 * a + 255 * (255 - a)) / 255) as u8);
                }
            }
            std::fs::write(format!("{out}/page{i}.ppm"), ppm).unwrap();
        }
    }
}

#[cfg(test)]
mod spelling_tests {
    use wordcraft_engine::proof::{
        ProofLang, by_script, is_correct_in, set_dictionaries_folder, suggest_in,
    };

    #[test]
    fn russian_and_armenian_spelling_use_the_bundled_dictionaries() {
        set_dictionaries_folder(Some(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("dictionaries"),
        ));
        assert!(wordcraft_engine::proof::hy::has_dictionary());
        for w in [
            "աշխարհ",
            "Բարև",
            "Ի՞նչ",
            "անում",
            "տունը",
            "Հայերեն",
            "տեքստ",
            "հայերեն",
        ] {
            assert!(is_correct_in(w, ProofLang::Hy), "{w}");
        }
        assert!(!is_correct_in("աշխարհհ", ProofLang::Hy));
        assert!(suggest_in("աշխարհհ", 5, ProofLang::Hy).contains(&"աշխարհ".to_string()));
        assert!(is_correct_in("привет", ProofLang::Ru));
        assert!(!is_correct_in("приввет", ProofLang::Ru));
        // Words in another script than the text's language are checked in their own language.
        assert_eq!(by_script("мир", ProofLang::En), ProofLang::Ru);
        assert_eq!(by_script("տուն", ProofLang::En), ProofLang::Hy);
        assert_eq!(by_script("house", ProofLang::En), ProofLang::En);
    }
}
