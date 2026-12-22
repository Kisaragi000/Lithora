//! Working with several things at once: pictures, shapes and text boxes selected together
//! (Shift or Ctrl+click, or a box dragged around them), several pieces of text (Ctrl+drag), and
//! selected text dragged to another place. Whatever is done to them is one Undo step.
//!
//! The engine keeps the extra objects in `Session::also_selected`, and pieces of text as a block
//! selection (`Session::column`), whose copying, deleting and character formatting it does
//! itself. This adds what it doesn't do: moving, deleting and copying the objects together, and
//! paragraph formatting for each piece.

use super::{CommandReply, DocState, EngineState, Mark, doc_state, lock, story_kind, with_doc};
use serde::Deserialize;
use serde_json::{Value, json};
use tauri::State;
use wordcraft_engine::cmd::objects::{object_selection, picked_objects};
use wordcraft_engine::doc::para::{InlineObject, OBJ};
use wordcraft_engine::doc::{Block, Pos, StoryRef};
use wordcraft_engine::layout::{Placed, hit::ObjectHit};
use wordcraft_engine::{ColumnBlock, Selection, Session};

type Piece = (Pos, Pos);

/// How far (points) either side of a text box's border a click takes the box, as in `click_at`.
const EDGE: f32 = 3.0;

/// Most passes over objects moved together, while the text they push about settles.
const MOVE_PASSES: usize = 4;

/// How far (points) from the ones selected pasted objects go.
const BESIDE: f32 = 12.0;

/// Marks the place text is dropped at while it is taken from where it was (a private-use letter).
const DROP: char = '\u{F8D7}';

fn after(p: &Pos) -> Pos {
    Pos { off: p.off + OBJ.len_utf8(), ..p.clone() }
}

fn frame(s: &mut Session, p: &Pos) -> Option<ObjectHit> {
    let hint = s.page_hint;
    s.layout().object(p, hint)
}

/// The frames of the selected objects, when there is more than one, the first picked first, and
/// whether they all float.
pub(crate) fn frames(s: &mut Session) -> (Vec<Mark>, bool) {
    if s.also_selected.is_empty() {
        return (Vec::new(), false);
    }
    let picks = picked_objects(s);
    if picks.len() < 2 {
        return (Vec::new(), false);
    }
    let mut floating = true;
    let mut marks = Vec::new();
    for p in &picks {
        let Some(h) = frame(s, p) else { return (Vec::new(), false) };
        floating &= h.floating();
        marks.push(Mark { page: h.page, x: h.rect.x, y: h.rect.y, width: h.rect.w, height: h.rect.h });
    }
    (marks, floating)
}

/// Is the selection a group of objects, which can be taken apart?
pub(crate) fn is_group(s: &Session) -> bool {
    matches!(object_selection(s), Some((_, InlineObject::Group { canvas: None, .. })))
}

fn select_objects(s: &mut Session, picks: &[Pos]) {
    let Some((first, rest)) = picks.split_first() else {
        s.also_selected.clear();
        return;
    };
    s.sel = Selection { anchor: first.clone(), focus: after(first) };
    s.column = None;
    s.also_selected = rest.to_vec();
}

/// Take the object at a point into the selection, or out of it again. False: none is there.
pub(crate) fn pick_at(s: &mut Session, page: usize, x: f32, y: f32) -> bool {
    let layout = s.layout();
    let story = match story_kind(s) {
        "header" | "footer" => s.sel.focus.story,
        _ => StoryRef::Body,
    };
    let Some(hit) = layout.object_at_in(page, x, y, EDGE, story) else { return false };
    let pos = hit.pos();
    let mut picks = picked_objects(s);
    // Objects in the header and in the main text aren't selected together.
    picks.retain(|p| p.story == pos.story);
    match picks.iter().position(|p| *p == pos) {
        // The last one stays: a click elsewhere lets go of it.
        Some(_) if picks.len() == 1 => {}
        Some(i) => {
            picks.remove(i);
        }
        None => picks.push(pos),
    }
    s.page_hint = page;
    select_objects(s, &picks);
    true
}

/// Select the objects a box on a page touches (`add`: with those already selected). False: it
/// touches none, and the selection is as it was.
pub(crate) fn pick_in(s: &mut Session, page: usize, [x, y, w, h]: [f32; 4], add: bool) -> bool {
    let layout = s.layout();
    let Some(p) = layout.pages.get(page) else { return false };
    let mut picks = if add { picked_objects(s) } else { Vec::new() };
    let mut any = false;
    for it in &p.items {
        if let Placed::Object { rect: r, story: StoryRef::Body, path, off, .. } = it
            && r.x <= x + w
            && r.right() >= x
            && r.y <= y + h
            && r.bottom() >= y
        {
            let pos = Pos { story: StoryRef::Body, path: path.clone(), off: *off };
            if !s.doc.para_at(&pos).and_then(|p| p.object_at(pos.off)).is_some_and(InlineObject::is_drawing) {
                continue;
            }
            any = true;
            if !picks.contains(&pos) {
                picks.push(pos);
            }
        }
    }
    if any {
        s.page_hint = page;
        select_objects(s, &picks);
    }
    any
}

/// Where a selected object goes: a page, and its top-left corner there.
#[derive(Deserialize, Clone, Copy)]
pub struct Place {
    pub page: usize,
    pub x: f32,
    pub y: f32,
}

/// Do several things as one Undo step; if one fails, none of it happened.
fn together<T>(s: &mut Session, f: impl FnOnce(&mut Session) -> Result<T, String>) -> Result<T, String> {
    let before = s.edit_snapshot();
    let column = s.column.clone();
    let also = s.also_selected.clone();
    f(s).inspect_err(|_| {
        s.restore(before);
        s.column = column;
        s.also_selected = also;
    })
}

/// A command that joins the Undo step before it, unless it is the first of its kind.
fn step(s: &mut Session, first: &mut bool, id: &str, params: Value) -> Result<Value, String> {
    if !std::mem::take(first) {
        s.join_next_undo();
    }
    super::run(s, id, params)
}

/// Put the selected objects where `to` says, in the order they were picked.
pub(crate) fn move_objects(s: &mut Session, to: &[Place]) -> Result<(), String> {
    let mut picks = picked_objects(s);
    if picks.len() != to.len() {
        return Err("the selection has changed".into());
    }
    let len = OBJ.len_utf8();
    together(s, |s| {
        let mut first = true;
        // An object pushes the text around it, and what is anchored to that text: go over them
        // until they are all where they belong.
        for _ in 0..MOVE_PASSES {
            let mut moved = false;
            for i in 0..picks.len() {
                let at = to[i];
                let here = frame(s, &picks[i]).ok_or("an object isn't on a page")?;
                if here.page == at.page && here.floating() && (here.rect.x - at.x).abs() < 0.05 && (here.rect.y - at.y).abs() < 0.05 {
                    continue;
                }
                moved = true;
                let from = picks[i].clone();
                s.also_selected.clear();
                s.sel = Selection { anchor: from.clone(), focus: after(&from) };
                step(s, &mut first, "arrange.bounds", json!({ "page": at.page, "x": at.x, "y": at.y }))?;
                let now = s.sel.ordered().0;
                if now != from {
                    // Its letter moved to another paragraph: the others' places shift with it.
                    for (k, p) in picks.iter_mut().enumerate() {
                        if k == i {
                            continue;
                        }
                        if p.story == from.story && p.path == from.path && p.off > from.off {
                            p.off -= len;
                        }
                        if p.story == now.story && p.path == now.path && p.off >= now.off {
                            p.off += len;
                        }
                    }
                }
                picks[i] = now;
            }
            if !moved {
                break;
            }
        }
        select_objects(s, &picks);
        Ok(())
    })
}

/// The selected pieces of text (or objects), each inside one paragraph, in order.
fn block(s: &mut Session, mut pieces: Vec<Piece>) {
    pieces.sort();
    let mut merged: Vec<Piece> = Vec::new();
    for (a, b) in pieces {
        match merged.last_mut() {
            Some((_, e)) if e.story == a.story && e.path == a.path && a.off <= e.off => {
                if b.off > e.off {
                    *e = b;
                }
            }
            _ => merged.push((a, b)),
        }
    }
    let Some((a, b)) = merged.last().cloned() else { return };
    s.sel = Selection { anchor: a, focus: b };
    s.also_selected.clear();
    s.pending = None;
    // One piece is an ordinary selection.
    s.column = (merged.len() > 1).then(|| ColumnBlock { sel: s.sel.clone(), anchor_x: 0.0, focus_x: 0.0, segments: merged, cells: None });
}

/// What is selected now, as pieces that each stay inside one paragraph.
fn pieces(s: &Session) -> Vec<Piece> {
    if object_selection(s).is_some() || s.cell_range().is_some() {
        return Vec::new();
    }
    if let Some(segs) = s.column_segments() {
        return segs.iter().filter(|(a, b)| a != b).cloned().collect();
    }
    let (a, b) = s.sel.ordered();
    split(s, &a, &b)
}

fn split(s: &Session, a: &Pos, b: &Pos) -> Vec<Piece> {
    let mut out = Vec::new();
    for path in s.doc.paths_between(a, b) {
        let Some(p) = s.doc.para(a.story, &path) else { continue };
        let at = |off| Pos { story: a.story, path: path.clone(), off };
        let from = if path == a.path { a.off } else { 0 };
        let to = if path == b.path { b.off } else { p.text.len() };
        if from < to {
            out.push((at(from), at(to)));
        }
    }
    out
}

fn text_hit(s: &mut Session, page: usize, x: f32, y: f32) -> Option<Pos> {
    let story = s.sel.focus.story;
    let layout = s.layout();
    super::cell_hit(&layout, page, x, y, story).or_else(|| layout.hit(page, x, y, story))
}

fn inside(pieces: &[Piece], p: &Pos) -> bool {
    pieces.iter().any(|(a, b)| a.story == p.story && a.path == p.path && a.off < p.off && p.off < b.off)
}

/// Ctrl+drag from one point to another: that text with the pieces in `held`. A Ctrl+click on a
/// piece lets go of it.
fn add_text(s: &mut Session, held: &[Piece], from: Place, to: Place) {
    let (Some(a), Some(b)) = (text_hit(s, from.page, from.x, from.y), text_hit(s, to.page, to.x, to.y)) else { return };
    let mut all = held.to_vec();
    let end = b.clone();
    if a == b {
        if inside(held, &a) && held.len() > 1 {
            all.retain(|p| !inside(std::slice::from_ref(p), &a));
        }
    } else {
        let (a, b) = if a <= b { (a, b) } else { (b, a) };
        all.extend(split(s, &a, &b));
    }
    s.page_hint = to.page;
    if all.is_empty() {
        // Nothing is selected yet: the cursor goes there.
        let _ = super::run(s, "caret.set", json!({ "pos": end }));
        return;
    }
    block(s, all);
}

/// Take the word at a point into the selection (Ctrl+double-click).
fn add_word(s: &mut Session, held: &[Piece], at: Place) {
    let Some(p) = text_hit(s, at.page, at.x, at.y) else { return };
    let Some(para) = s.doc.para_at(&p) else { return };
    let (a, b) = para.word_at(p.off);
    let end = para.text.get(a..b).map_or(b, |w| a + w.trim_end().len());
    let mut all = held.to_vec();
    if a < end {
        all.push((Pos { off: a, ..p.clone() }, Pos { off: end, ..p }));
    }
    block(s, all);
}

/// Where text dropped at a point would go; none on the text being dragged.
fn drop_place(s: &mut Session, page: usize, x: f32, y: f32) -> Option<Pos> {
    let at = text_hit(s, page, x, y)?;
    let held = pieces(s);
    (!held.is_empty() && !inside(&held, &at)).then_some(at)
}

fn find_drop(s: &Session, story: StoryRef) -> Option<Pos> {
    s.doc.para_paths(story).into_iter().find_map(|path| {
        let off = s.doc.para(story, &path)?.text.find(DROP)?;
        Some(Pos { story, path, off })
    })
}

/// Move the selected text (all its pieces) to a point, or put a copy of it there. False: it was
/// dropped on itself.
pub(crate) fn drop_text(s: &mut Session, at: Place, copy: bool) -> Result<bool, String> {
    let Some(to) = drop_place(s, at.page, at.x, at.y) else { return Ok(false) };
    let several = s.column_segments().map(<[Piece]>::to_vec);
    let (a, b) = s.sel.ordered();
    // Dropped at its own edge, it is already there.
    if several.is_none() && !copy && (to == a || to == b) {
        return Ok(false);
    }
    // The clipboard keeps what the user last copied.
    let clipboard = (s.clipboard.clone(), s.clipboard_text.clone(), s.clipboard_html.clone(), s.clip_history.clone());
    let done = together(s, |s| {
        run(s, "edit.copy", json!({}))?;
        s.checkpoint(if copy { "Copy Text" } else { "Move Text" });
        let props = s.typing_props();
        s.doc.insert_text(&to, &DROP.to_string(), &props).map_err(|e| e.to_string())?;
        s.touch();
        let shift = |p: &Pos| {
            let along = p.story == to.story && p.path == to.path && p.off >= to.off;
            Pos { off: p.off + if along { DROP.len_utf8() } else { 0 }, ..p.clone() }
        };
        if !copy {
            match &several {
                Some(segs) => {
                    // A piece ending where it is dropped ends before the mark.
                    let segs = segs.iter().map(|(a, b)| (shift(a), if b == &to { b.clone() } else { shift(b) })).collect();
                    block(s, segs);
                }
                None => s.sel = Selection { anchor: shift(&a), focus: shift(&b) },
            }
            s.join_next_undo();
            super::run(s, "text.delete", json!({}))?;
        }
        let start = find_drop(s, to.story).ok_or("the place it was dropped at is gone")?;
        s.doc
            .delete_range(&start, &Pos { off: start.off + DROP.len_utf8(), ..start.clone() })
            .map_err(|e| e.to_string())?;
        s.touch();
        s.column = None;
        s.sel = Selection::caret(start.clone());
        s.join_next_undo();
        super::run(s, "edit.paste", json!({}))?;
        // What was moved stays selected.
        let end = s.sel.focus.clone();
        super::run(s, "select.range", json!({ "anchor": start, "focus": end }))?;
        Ok(true)
    });
    (s.clipboard, s.clipboard_text, s.clipboard_html, s.clip_history) = clipboard;
    done
}

/// The objects as pieces of text (each is one letter in its paragraph).
fn object_pieces(picks: &[Pos]) -> Vec<Piece> {
    picks.iter().map(|p| (p.clone(), after(p))).collect()
}

/// What stands for a copy of objects alone on the system clipboard. Their text is empty, and an
/// empty clipboard can't be told from one that something else has emptied.
const OBJECTS_ALONE: &str = "\u{FFFC}";

/// Run a command on everything selected, see [`run_on_all`]. A copied shape or picture with no text
/// around it is marked, so that Paste knows it for the app's own copy.
pub(crate) fn run(s: &mut Session, id: &str, mut params: Value) -> Result<Value, String> {
    if id.starts_with("edit.paste") && params["text"] == OBJECTS_ALONE {
        if s.clipboard.as_ref().is_some_and(|f| f.clipboard_text().is_empty()) {
            params["text"] = json!("");
            return paste_objects(s, id, params);
        } else if let Some(p) = params.as_object_mut() {
            // Copied in another document: the HTML beside it may hold the picture.
            p.remove("text");
        }
    }
    let mut answer = run_on_all(s, id, params);
    if matches!(id, "edit.copy" | "edit.cut")
        && let Ok(v) = &mut answer
        && v["text"] == ""
        && v.get("html").is_some()
    {
        v["text"] = json!(OBJECTS_ALONE);
    }
    answer
}

/// Paste copied objects and select them. With objects selected, as right after copying them, the
/// new ones go beside those, a little down and to the right, rather than in their place.
fn paste_objects(s: &mut Session, id: &str, params: Value) -> Result<Value, String> {
    together(s, |s| {
        let mut beside = picked_objects(s);
        beside.sort();
        let at: Vec<Option<ObjectHit>> = beside.iter().map(|p| frame(s, p)).collect();
        if let Some(p) = beside.last() {
            s.also_selected.clear();
            s.column = None;
            s.sel = Selection::caret(after(p));
        }
        let start = s.sel.ordered().0;
        let answer = super::run(s, id, params)?;
        let end = s.sel.focus.clone();
        if end.story != start.story || end.path != start.path {
            return Ok(answer);
        }
        let new: Vec<Pos> = (start.off..end.off)
            .step_by(OBJ.len_utf8())
            .map(|off| Pos { off, ..start.clone() })
            .filter(|p| s.doc.para_at(p).and_then(|para| para.object_at(p.off)).is_some_and(InlineObject::is_drawing))
            .collect();
        select_objects(s, &new);
        if !beside.is_empty() {
            // As many as were selected are those; a paste keeps places by
            // the text they were in, which may be another paragraph here.
            let same = new.len() == at.len();
            let places: Option<Vec<Place>> = new
                .iter()
                .enumerate()
                .map(|(i, p)| {
                    let h = frame(s, p).filter(ObjectHit::floating)?;
                    let from = if same { at[i].as_ref().unwrap_or(&h) } else { &h };
                    Some(Place { page: from.page, x: from.rect.x + BESIDE, y: from.rect.y + BESIDE })
                })
                .collect();
            if let Some(places) = places.filter(|p| !p.is_empty()) {
                s.join_next_undo();
                move_objects(s, &places)?;
            }
        }
        Ok(answer)
    })
}

/// The engine does most commands for pieces of text; this does the rest, and those for several
/// objects.
fn run_on_all(s: &mut Session, id: &str, params: Value) -> Result<Value, String> {
    if !s.also_selected.is_empty() {
        let picks = picked_objects(s);
        if picks.len() > 1 {
            match id {
                "edit.copy" => return copy_objects(s, &picks),
                "edit.cut" => {
                    let copied = copy_objects(s, &picks)?;
                    delete_objects(s, &picks)?;
                    return Ok(copied);
                }
                "text.delete" | "text.backspace" => return delete_objects(s, &picks),
                "arrange.wrap" | "arrange.bringForward" | "arrange.sendBackward" | "arrange.rotate" | "shape.outline" => {
                    return each_object(s, &picks, id, &params);
                }
                _ => {}
            }
        }
    }
    let paragraphs = id.starts_with("para.") || id == "edit.pasteFormat";
    if paragraphs
        && s.cell_range().is_none()
        && let Some(segs) = s.column_segments().map(<[Piece]>::to_vec)
    {
        return each_piece(s, segs, id, &params);
    }
    super::run(s, id, params)
}

fn copy_objects(s: &mut Session, picks: &[Pos]) -> Result<Value, String> {
    let (sel, also) = (s.sel.clone(), s.also_selected.clone());
    block(s, object_pieces(picks));
    let mut answer = super::run(s, "edit.copy", json!({}));
    s.sel = sel;
    s.also_selected = also;
    s.column = None;
    // The engine copies each piece as a paragraph; objects belong in one, so that pasting them
    // adds no empty lines.
    if let Some(f) = &mut s.clipboard {
        let mut paras = std::mem::take(&mut f.blocks).into_iter().filter_map(|b| match b {
            Block::Para(p) => Some(p),
            Block::Table(_) => None,
        });
        if let Some(mut one) = paras.next() {
            for p in paras {
                one.append(p);
            }
            f.blocks = vec![Block::Para(one)];
        }
        s.clipboard_text = f.clipboard_text();
        if let Ok(v) = &mut answer {
            v["text"] = json!(s.clipboard_text);
        }
    }
    answer
}

fn delete_objects(s: &mut Session, picks: &[Pos]) -> Result<Value, String> {
    block(s, object_pieces(picks));
    super::run(s, "text.delete", json!({}))
}

fn each_object(s: &mut Session, picks: &[Pos], id: &str, params: &Value) -> Result<Value, String> {
    together(s, |s| {
        let mut first = true;
        let mut answer = Value::Null;
        for p in picks {
            // One it doesn't suit (an outline for a picture) is left as it is.
            if id == "shape.outline" && !matches!(s.doc.para_at(p).and_then(|q| q.object_at(p.off)), Some(InlineObject::Shape { .. })) {
                continue;
            }
            s.also_selected.clear();
            s.sel = Selection { anchor: p.clone(), focus: after(p) };
            answer = step(s, &mut first, id, params.clone())?;
        }
        select_objects(s, picks);
        Ok(answer)
    })
}

/// Paragraph formatting for each piece of text, those in paragraphs next to each other at once.
fn each_piece(s: &mut Session, segs: Vec<Piece>, id: &str, params: &Value) -> Result<Value, String> {
    let paths = segs.first().map(|(a, _)| s.doc.para_paths(a.story)).unwrap_or_default();
    let place = |p: &Pos| paths.iter().position(|q| *q == p.path).unwrap_or(0);
    let mut runs: Vec<Piece> = Vec::new();
    for (a, b) in &segs {
        match runs.last_mut() {
            Some((_, e)) if place(a) <= place(e) + 1 => *e = b.clone(),
            _ => runs.push((a.clone(), b.clone())),
        }
    }
    together(s, |s| {
        let mut first = true;
        let mut answer = Value::Null;
        for (a, b) in &runs {
            s.column = None;
            s.sel = Selection { anchor: a.clone(), focus: b.clone() };
            answer = step(s, &mut first, id, params.clone())?;
        }
        block(s, segs);
        Ok(answer)
    })
}

/// Shift or Ctrl+click on an object: into the selection, or out of it. Null when none is there.
#[tauri::command(async)]
pub fn engine_pick_object(state: State<EngineState>, doc: u32, page: usize, x: f32, y: f32) -> Result<Option<DocState>, String> {
    with_doc(&state, doc, |s| Ok(pick_at(s, page, x, y).then(|| doc_state(doc, s))))
}

/// Select the objects inside a box (x, y, width, height). Null when there are none.
#[tauri::command(async)]
pub fn engine_pick_in_box(state: State<EngineState>, doc: u32, page: usize, area: [f32; 4], add: bool) -> Result<Option<DocState>, String> {
    with_doc(&state, doc, |s| Ok(pick_in(s, page, area, add).then(|| doc_state(doc, s))))
}

/// Move the selected objects, in the order `DocState::objects` gives them.
#[tauri::command(async)]
pub fn engine_move_objects(state: State<EngineState>, doc: u32, places: Vec<Place>) -> Result<DocState, String> {
    with_doc(&state, doc, |s| {
        move_objects(s, &places)?;
        Ok(doc_state(doc, s))
    })
}

/// Ctrl+drag on text (`start` with the press): one more piece. `word`: the word at `to` instead.
#[tauri::command(async)]
pub fn engine_add_text(state: State<EngineState>, doc: u32, from: Place, to: Place, start: bool, word: bool) -> Result<DocState, String> {
    let mut docs = lock(&state)?;
    let docs = &mut *docs;
    let s = docs.sessions.get_mut(&doc).ok_or("that document is closed")?;
    let held = docs.held.entry(doc).or_default();
    if start {
        *held = pieces(s);
    }
    if word {
        add_word(s, held, to);
    } else {
        add_text(s, held, from, to);
    }
    Ok(doc_state(doc, s))
}

/// The cursor to show where dragged text would be dropped.
#[tauri::command(async)]
pub fn engine_drop_mark(state: State<EngineState>, doc: u32, page: usize, x: f32, y: f32) -> Result<Option<Mark>, String> {
    with_doc(&state, doc, |s| {
        let Some(p) = drop_place(s, page, x, y) else { return Ok(None) };
        Ok(s.layout().caret_on(&p, page).map(|c| Mark { page: c.page, x: c.x, y: c.top, width: 0.75, height: c.height }))
    })
}

/// Drop the dragged text at a point; its answer is false when it was dropped on itself.
#[tauri::command(async)]
pub fn engine_drop_text(state: State<EngineState>, doc: u32, at: Place, copy: bool) -> Result<CommandReply, String> {
    with_doc(&state, doc, |s| {
        let moved = drop_text(s, at, copy)?;
        Ok(CommandReply { state: doc_state(doc, s), result: json!(moved) })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use wordcraft_engine::doc::Document;

    fn text(s: &Session) -> String {
        s.doc
            .para_paths(StoryRef::Body)
            .iter()
            .filter_map(|p| s.doc.para(StoryRef::Body, p))
            .map(|p| p.text.replace(OBJ, ""))
            .collect::<Vec<_>>()
            .join("|")
    }

    fn typed(t: &str) -> Session {
        let mut s = Session::new(Document::new());
        for (i, line) in t.split('|').enumerate() {
            if i > 0 {
                run(&mut s, "text.newParagraph", json!({})).unwrap();
            }
            run(&mut s, "text.insert", json!({ "text": line })).unwrap();
        }
        s
    }

    fn range(s: &Session, words: &str) -> Piece {
        for path in s.doc.para_paths(StoryRef::Body) {
            if let Some(off) = s.doc.para(StoryRef::Body, &path).and_then(|p| p.text.find(words)) {
                let at = |off| Pos { story: StoryRef::Body, path: path.clone(), off };
                return (at(off), at(off + words.len()));
            }
        }
        panic!("no {words}");
    }

    /// The point on the page just before a letter.
    fn point(s: &mut Session, p: &Pos) -> Place {
        let c = s.layout().caret_on(p, 0).unwrap();
        Place { page: c.page, x: c.x + 0.2, y: c.top + c.height / 2.0 }
    }

    /// Three shapes on a page of text.
    fn shapes() -> Session {
        let mut s = typed("One line of text.|Another line of text.|And one more.");
        for i in 0..3 {
            run(&mut s, "caret.set", json!({ "pos": Pos::body(i, 0) })).unwrap();
            run(&mut s, "insert.shape", json!({ "kind": "rectangle", "width": 60, "height": 40 })).unwrap();
            run(&mut s, "arrange.bounds", json!({ "page": 0, "x": 100 + i * 100, "y": 300 + i * 30, "width": 60, "height": 40 })).unwrap();
        }
        s
    }

    fn picked(s: &mut Session) -> Vec<(f32, f32)> {
        doc_state(1, s).objects.iter().map(|m| (m.x.round(), m.y.round())).collect()
    }

    #[test]
    fn clicks_and_a_box_select_objects_together() {
        let mut s = shapes();
        crate::engine::click_at(&mut s, 0, 130.0, 320.0, false).unwrap();
        assert!(pick_at(&mut s, 0, 230.0, 350.0));
        assert_eq!(picked(&mut s), [(100.0, 300.0), (200.0, 330.0)]);
        // The first one let go of: the other is selected alone.
        assert!(pick_at(&mut s, 0, 130.0, 320.0));
        let st = doc_state(1, &mut s);
        assert!(st.objects.is_empty());
        assert_eq!(st.object.unwrap().x.round(), 200.0);
        assert!(!pick_at(&mut s, 0, 450.0, 600.0), "nothing is there");
        assert!(pick_in(&mut s, 0, [80.0, 280.0, 400.0, 200.0], false));
        assert_eq!(picked(&mut s).len(), 3);
        assert!(!pick_in(&mut s, 0, [80.0, 600.0, 400.0, 50.0], false));
        assert_eq!(picked(&mut s).len(), 3, "an empty box changes nothing");
        // A click on the first of them selects it alone.
        crate::engine::click_at(&mut s, 0, 130.0, 320.0, false).unwrap();
        assert!(picked(&mut s).is_empty() && doc_state(1, &mut s).object.is_some());
    }

    #[test]
    fn objects_move_together_as_one_undo_step() {
        let mut s = shapes();
        pick_in(&mut s, 0, [80.0, 280.0, 400.0, 200.0], false);
        let before = picked(&mut s);
        // Up among the text, where they push it about and get new anchors.
        let to: Vec<Place> = before.iter().map(|(x, y)| Place { page: 0, x: x + 50.0, y: y - 220.0 }).collect();
        move_objects(&mut s, &to).unwrap();
        let want: Vec<_> = before.iter().map(|(x, y)| (x + 50.0, y - 220.0)).collect();
        assert_eq!(picked(&mut s), want);
        assert_eq!(text(&s), "One line of text.|Another line of text.|And one more.");
        run(&mut s, "edit.undo", json!({})).unwrap();
        pick_in(&mut s, 0, [0.0, 0.0, 600.0, 800.0], false);
        let (mut now, mut was) = (picked(&mut s), before);
        now.sort_by(|a, b| a.partial_cmp(b).unwrap());
        was.sort_by(|a, b| a.partial_cmp(b).unwrap());
        assert_eq!(now, was, "one Undo puts them all back");
    }

    #[test]
    fn objects_are_copied_wrapped_and_deleted_together() {
        let mut s = shapes();
        let count = |s: &Session| s.doc.para_paths(StoryRef::Body).iter().filter_map(|p| s.doc.para(StoryRef::Body, p)).map(|p| p.object_offsets().len()).sum::<usize>();
        pick_in(&mut s, 0, [80.0, 280.0, 250.0, 200.0], false);
        assert_eq!(picked(&mut s).len(), 3);
        run(&mut s, "arrange.wrap", json!({ "wrap": "inFrontOfText" })).unwrap();
        assert_eq!(picked(&mut s).len(), 3, "still selected");
        let r = run(&mut s, "edit.copy", json!({})).unwrap();
        assert_eq!(picked(&mut s).len(), 3);
        run(&mut s, "text.delete", json!({})).unwrap();
        assert_eq!(count(&s), 0);
        run(&mut s, "edit.paste", json!({ "text": r["text"] })).unwrap();
        assert_eq!(count(&s), 3);
        assert_eq!(text(&s), "One line of text.|Another line of text.|And one more.", "no lines added");
        run(&mut s, "edit.undo", json!({})).unwrap();
        run(&mut s, "edit.undo", json!({})).unwrap();
        assert_eq!(count(&s), 3);
        // One alone, through the system clipboard: it can't hold a text of nothing.
        crate::engine::click_at(&mut s, 0, 130.0, 320.0, false).unwrap();
        let r = run(&mut s, "edit.copy", json!({})).unwrap();
        assert_eq!(r["text"], OBJECTS_ALONE);
        run(&mut s, "edit.paste", json!({ "text": r["text"], "html": r["html"] })).unwrap();
        assert_eq!(count(&s), 4);
        let new = doc_state(1, &mut s).object.unwrap();
        assert_eq!((new.x.round(), new.y.round()), (112.0, 312.0), "beside the one copied, and selected");
        assert_eq!(text(&s), "One line of text.|Another line of text.|And one more.");
        run(&mut s, "edit.undo", json!({})).unwrap();
        assert_eq!(count(&s), 3, "one step");
    }

    #[test]
    fn pieces_of_text_are_formatted_and_deleted_together() {
        let mut s = typed("red green blue|white black|grey");
        let (r, b, g) = (range(&s, "red"), range(&s, "blue"), range(&s, "grey"));
        let held = vec![r.clone(), b.clone()];
        let (from, to) = (point(&mut s, &g.0), point(&mut s, &g.1));
        add_text(&mut s, &held, from, to);
        assert_eq!(s.column_segments().unwrap().len(), 3);
        assert_eq!(doc_state(1, &mut s).selection.len(), 3);
        run(&mut s, "format.bold", json!({})).unwrap();
        run(&mut s, "para.alignRight", json!({})).unwrap();
        assert_eq!(s.column_segments().unwrap().len(), 3, "still selected");
        let bold = |s: &Session, p: &Pos| s.doc.para_at(p).unwrap().props_of_char(p.off).bold == Some(true);
        assert!(bold(&s, &r.0) && bold(&s, &b.0) && bold(&s, &g.0) && !bold(&s, &range(&s, "green").0));
        let right = |s: &Session, i| format!("{:?}", s.doc.para_at(&Pos::body(i, 0)).unwrap().props.align);
        assert!(right(&s, 0).contains("Right") && !right(&s, 1).contains("Right") && right(&s, 2).contains("Right"));
        run(&mut s, "text.delete", json!({})).unwrap();
        assert_eq!(text(&s), " green |white black|");
        // Ctrl+click on a piece lets go of it.
        let mut s = typed("red green blue");
        let held = vec![range(&s, "red"), range(&s, "green"), range(&s, "blue")];
        let p = Pos { off: 7, ..held[1].0.clone() };
        let at = point(&mut s, &p);
        add_text(&mut s, &held, at, at);
        assert_eq!(s.column_segments().unwrap().len(), 2);
    }

    #[test]
    fn dragged_text_lands_where_it_is_dropped() {
        let mut s = typed("one two three|four five");
        s.clipboard_text = "kept".into();
        let (a, b) = range(&s, "two ");
        s.sel = Selection { anchor: a, focus: b };
        let end = range(&s, "five").0;
        let at = point(&mut s, &end);
        assert!(drop_text(&mut s, at, false).unwrap());
        assert_eq!(text(&s), "one three|four two five");
        assert_eq!(s.clipboard_text, "kept");
        let (a, b) = s.sel.ordered();
        assert_eq!(s.doc.para_at(&a).unwrap().text.get(a.off..b.off), Some("two "), "it stays selected");
        run(&mut s, "edit.undo", json!({})).unwrap();
        assert_eq!(text(&s), "one two three|four five");
        // Later to earlier in the same line, and a copy.
        let (a, b) = range(&s, "three");
        s.sel = Selection { anchor: a, focus: b };
        let first = range(&s, "one").0;
        let at = point(&mut s, &first);
        assert!(drop_text(&mut s, at, true).unwrap());
        assert_eq!(text(&s), "threeone two three|four five");
        // On itself: nothing.
        let (a, b) = range(&s, "four");
        let mid = Pos { off: 2, ..a.clone() };
        s.sel = Selection { anchor: a, focus: b };
        let at = point(&mut s, &mid);
        assert!(!drop_text(&mut s, at, false).unwrap());
    }

    #[test]
    fn several_pieces_and_whole_lines_can_be_dragged() {
        let mut s = typed("red green blue|White|Grey");
        let segs = vec![range(&s, "red"), range(&s, "blue")];
        block(&mut s, segs);
        let end = range(&s, "Grey").1;
        let at = point(&mut s, &end);
        assert!(drop_text(&mut s, at, false).unwrap());
        assert_eq!(text(&s), " green |White|Greyred|blue");
        run(&mut s, "edit.undo", json!({})).unwrap();
        assert_eq!(text(&s), "red green blue|White|Grey");
        // Two whole lines to the start.
        let mut s = typed("a1|b2|c3|d4");
        s.sel = Selection { anchor: Pos::body(1, 0), focus: Pos::body(3, 0) };
        let at = point(&mut s, &Pos::body(0, 0));
        assert!(drop_text(&mut s, at, false).unwrap());
        assert_eq!(text(&s), "b2|c3|a1|d4");
    }
}
