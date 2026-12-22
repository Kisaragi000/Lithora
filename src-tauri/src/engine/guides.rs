//! What the page needs for snapping and quick table edits: the lines things snap to while they
//! are dragged (the page, its margins, other pictures, shapes and text boxes, and tables), the
//! "+" buttons along a table's right and bottom edges, and Find's highlights of every match.

use super::{EngineState, Mark, with_doc};
use serde::Serialize;
use tauri::State;
use wordcraft_engine::Session;
use wordcraft_engine::cmd::table_mouse::{self, Spot};
use wordcraft_engine::doc::{Path, StoryRef};
use wordcraft_engine::layout::{DocLayout, Placed};

/// A rectangle on the page, in points.
#[derive(Serialize, Debug, Clone, Copy, PartialEq)]
pub struct Area {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

/// One table as drawn on a page.
#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TableGuide {
    pub left: f32,
    pub right: f32,
    pub top: f32,
    pub bottom: f32,
    /// Its column borders, left to right (the table's left and right edges among them).
    pub cols: Vec<f32>,
    /// Its row borders on this page, top to bottom (the top and bottom edges among them).
    pub rows: Vec<f32>,
    /// The table starts on this page (its move handle is here).
    pub starts_here: bool,
    /// Dragging the move handle moves the table (a table in the main text, not inside another).
    pub movable: bool,
    /// Where `table.insertAt` adds a column after the last one, when it can.
    pub add_column: Option<[f32; 2]>,
    /// Where `table.insertAt` adds a row after the last one; only on the page the table ends.
    pub add_row: Option<[f32; 2]>,
}

/// Everything on a page that a dragged object or table border lines up with.
#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct PageGuides {
    pub width: f32,
    pub height: f32,
    /// The text area inside the margins.
    pub body: Area,
    /// The frames of the pictures, shapes and text boxes on the page.
    pub objects: Vec<Area>,
    pub tables: Vec<TableGuide>,
}

/// A table cell's box on the page.
#[derive(Clone, Copy)]
struct Cell {
    x: f32,
    y: f32,
    right: f32,
    bottom: f32,
}

/// Lines closer than this (points) count as one.
const SAME: f32 = 0.5;

fn push_line(lines: &mut Vec<f32>, v: f32) {
    if v.is_finite() && !lines.iter().any(|l| (l - v).abs() < SAME) {
        lines.push(v);
    }
}

/// The story whose tables the pointer works with: the header's or footer's while editing it,
/// the main text's otherwise (as `table_spot`).
fn table_story(s: &Session) -> StoryRef {
    match super::story_kind(s) {
        "header" | "footer" => s.sel.focus.story,
        _ => StoryRef::Body,
    }
}

pub(crate) fn page_guides(s: &mut Session, page: usize) -> Option<PageGuides> {
    let layout = s.layout();
    let story = table_story(s);
    let p = layout.pages.get(page)?;
    let objects = p
        .items
        .iter()
        .filter_map(|it| match it {
            Placed::Object { rect, .. } => Some(Area { x: rect.x, y: rect.y, width: rect.w, height: rect.h }),
            _ => None,
        })
        .collect();
    let items = match story {
        StoryRef::Body => &p.items,
        _ if p.header.iter().any(|it| matches!(it, Placed::Cell { story: st, .. } if *st == story)) => &p.header,
        _ => &p.footer,
    };
    let mut tables: Vec<(Path, Vec<(usize, Cell)>)> = Vec::new();
    for it in items {
        if let Placed::Cell { rect, table, row, story: st, .. } = it
            && *st == story
        {
            let cell = Cell { x: rect.x, y: rect.y, right: rect.right(), bottom: rect.bottom() };
            match tables.iter_mut().find(|(t, _)| t == table) {
                Some((_, cells)) => cells.push((*row, cell)),
                None => tables.push((table.clone(), vec![(*row, cell)])),
            }
        }
    }
    let tables = tables
        .into_iter()
        .filter_map(|(path, cells)| table_guide(&layout, s, story, page, &path, &cells))
        .collect();
    Some(PageGuides {
        width: p.w,
        height: p.h,
        body: Area { x: p.body.x, y: p.body.y, width: p.body.w, height: p.body.h },
        objects,
        tables,
    })
}

fn table_guide(
    layout: &DocLayout,
    s: &Session,
    story: StoryRef,
    page: usize,
    path: &Path,
    cells: &[(usize, Cell)],
) -> Option<TableGuide> {
    let table = s.doc.table(story, path)?;
    let mut cols = Vec::new();
    let mut rows = Vec::new();
    for (_, r) in cells {
        push_line(&mut cols, r.x);
        push_line(&mut cols, r.right);
        push_line(&mut rows, r.y);
    }
    cols.sort_by(f32::total_cmp);
    let last_row = cells.iter().map(|(row, _)| *row).max()?;
    let first_row = cells.iter().map(|(row, _)| *row).min()?;
    // The last row on the page ends at its shortest cell (a merged cell reaches further).
    let bottom = cells
        .iter()
        .filter(|(row, _)| *row == last_row)
        .map(|(_, r)| r.bottom)
        .fold(f32::INFINITY, f32::min);
    push_line(&mut rows, bottom);
    rows.sort_by(f32::total_cmp);
    rows.retain(|y| *y <= bottom + SAME);
    let (left, right) = (*cols.first()?, *cols.last()?);
    let top = *rows.first()?;
    // The "+" buttons are the engine's own insert buttons at the last border: checked here, so
    // the page offers only what a click there really does.
    let insert = |x: f32, y: f32, want: Spot| {
        table_mouse::target_at(layout, &s.doc, story, page, x, y, super::BORDER_REACH)
            .filter(|t| t.geom.table == *path && t.spot == want)
            .map(|_| [x, y])
    };
    let add_column = insert(right, top - 4.0, Spot::InsertColumn(table.cols()));
    let add_row = (last_row + 1 == table.rows.len())
        .then(|| insert(left - 6.0, bottom, Spot::InsertRow(table.rows.len())))
        .flatten();
    Some(TableGuide {
        left,
        right,
        top,
        bottom,
        cols,
        rows,
        starts_here: first_row == 0,
        movable: story == StoryRef::Body && path.0.len() == 1,
        add_column,
        add_row,
    })
}

/// The lines a dragged object or table border on `page` snaps to (see [`PageGuides`]).
#[tauri::command(async)]
pub fn engine_page_guides(state: State<EngineState>, doc: u32, page: usize) -> Result<Option<PageGuides>, String> {
    with_doc(&state, doc, |s| Ok(page_guides(s, page)))
}

/// One match of the last Find, where it is drawn.
#[derive(Serialize)]
pub struct FindMark {
    #[serde(flatten)]
    pub at: Mark,
    /// It is the selected match.
    pub current: bool,
}

/// The most matches the page highlights at once.
const MAX_MARKS: usize = 5000;

pub(crate) fn find_marks(s: &mut Session, text: &str, match_case: bool, whole_word: bool) -> Vec<FindMark> {
    if text.is_empty() {
        return Vec::new();
    }
    // Word's Reading Highlight finds every match in the main text; the search settings are put
    // back afterwards, so this changes neither the selection nor what the page itself draws.
    let was = s.find.clone();
    s.find.query = text.to_string();
    s.find.match_case = match_case;
    s.find.whole_word = whole_word;
    s.find.literal = true;
    s.find.highlight = true;
    s.find.highlights = None;
    let found: Vec<_> = s.find_highlights().iter().take(MAX_MARKS).cloned().collect();
    s.find = was;
    let layout = s.layout();
    let selected = s.sel.ordered();
    let mut marks = Vec::new();
    for (a, b) in found {
        let current = a == selected.0 && b == selected.1;
        marks.extend(
            table_mouse::selection_rects(&layout, &s.doc, &a, &b, s.page_hint).into_iter().map(|(page, r)| FindMark {
                at: Mark { page, x: r.x, y: r.y, width: r.w, height: r.h },
                current,
            }),
        );
    }
    marks
}

/// Every match of what the Find bar looks for, for highlighting them all on the page.
#[tauri::command(async)]
pub fn engine_find_marks(
    state: State<EngineState>,
    doc: u32,
    text: String,
    match_case: bool,
    whole_word: bool,
) -> Result<Vec<FindMark>, String> {
    with_doc(&state, doc, |s| Ok(find_marks(s, &text, match_case, whole_word)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::run;
    use serde_json::json;

    fn session_with_table() -> Session {
        let mut s = Session::new(wordcraft_engine::doc::Document::new());
        run(&mut s, "insert.table", json!({ "rows": 2, "cols": 3 })).unwrap();
        s
    }

    #[test]
    fn plus_buttons_add_a_column_and_a_row_at_the_end() {
        let mut s = session_with_table();
        let g = page_guides(&mut s, 0).unwrap();
        assert_eq!(g.tables.len(), 1);
        let t = g.tables[0].clone();
        assert_eq!(t.cols.len(), 4, "{t:?}");
        assert_eq!(t.rows.len(), 3, "{t:?}");
        assert!(t.starts_here && t.movable);
        let [x, y] = t.add_column.expect("a column button");
        run(&mut s, "table.insertAt", json!({ "page": 0, "x": x, "y": y })).unwrap();
        let t2 = page_guides(&mut s, 0).unwrap().tables[0].clone();
        assert_eq!(t2.cols.len(), 5);
        let [x, y] = t2.add_row.expect("a row button");
        run(&mut s, "table.insertAt", json!({ "page": 0, "x": x, "y": y })).unwrap();
        let t3 = page_guides(&mut s, 0).unwrap().tables[0].clone();
        assert_eq!(t3.rows.len(), 4);
        // The new row is the last one: the cursor's cell is in row 2 (the third).
        let (table, row, _) = s.sel.focus.path.cell().unwrap();
        assert_eq!(s.doc.table(StoryRef::Body, &table).unwrap().rows.len(), 3);
        assert_eq!(row, 2);
    }

    #[test]
    fn a_border_dragged_to_a_line_lands_on_it() {
        let mut s = session_with_table();
        let t = page_guides(&mut s, 0).unwrap().tables[0].clone();
        let y = (t.rows[0] + t.rows[1]) / 2.0;
        let to = t.cols[1] + 33.3;
        run(&mut s, "table.resizeDrag", json!({ "page": 0, "x": t.cols[1], "y": y, "toX": to, "toY": y })).unwrap();
        let after = page_guides(&mut s, 0).unwrap().tables[0].clone();
        assert!((after.cols[1] - to).abs() < 0.1, "{} instead of {to}", after.cols[1]);
        assert!((after.right - t.right).abs() < 0.1, "the table keeps its width");
    }

    #[test]
    fn find_marks_every_match() {
        let mut s = Session::new(wordcraft_engine::doc::Document::new());
        run(&mut s, "text.insert", json!({ "text": "cat dog Cat bird cat" })).unwrap();
        assert!(find_marks(&mut s, "", false, false).is_empty());
        run(&mut s, "edit.find", json!({ "text": "cat" })).unwrap();
        let sel = s.sel.clone();
        let marks = find_marks(&mut s, "cat", false, false);
        assert_eq!(marks.len(), 3);
        assert_eq!(marks.iter().filter(|m| m.current).count(), 1);
        assert_eq!(find_marks(&mut s, "cat", true, false).len(), 2);
        assert_eq!(s.sel.ordered(), sel.ordered(), "looking changes no selection");
    }

    #[test]
    fn a_text_box_is_moved_by_its_border_and_typed_in_inside_it() {
        let mut s = Session::new(wordcraft_engine::doc::Document::new());
        run(&mut s, "insert.textBox", json!({ "width": 180, "height": 72 })).unwrap();
        let st = crate::engine::doc_state(1, &mut s);
        let b = st.text_box.expect("the cursor is in the new text box");
        crate::engine::click_at(&mut s, 0, b.x + b.width / 2.0, b.y, false).unwrap();
        let st = crate::engine::doc_state(1, &mut s);
        assert_eq!(st.object_kind, Some("textBox"));
        run(&mut s, "arrange.bounds", json!({ "page": 0, "x": 200, "y": 300 })).unwrap();
        let st = crate::engine::doc_state(1, &mut s);
        let o = st.object.expect("still selected");
        assert!((o.x - 200.0).abs() < 0.5 && (o.y - 300.0).abs() < 0.5, "{} {}", o.x, o.y);
        assert!(st.object_floating);
        // The page's guides know it, for others to line up with.
        assert_eq!(page_guides(&mut s, 0).unwrap().objects.len(), 1);
        crate::engine::click_at(&mut s, 0, 290.0, 330.0, false).unwrap();
        assert_eq!(crate::engine::doc_state(1, &mut s).story, "textBox");
    }

    #[test]
    fn the_pointer_finds_the_insert_buttons_and_the_move_handle() {
        let mut s = session_with_table();
        let t = page_guides(&mut s, 0).unwrap().tables[0].clone();
        let spot = crate::engine::table_spot(&mut s, 0, t.cols[1], t.top - 8.0).unwrap();
        assert_eq!(spot.kind, "insertColumn");
        assert!((spot.cx.unwrap() - t.cols[1]).abs() < 0.1);
        let spot = crate::engine::table_spot(&mut s, 0, t.left - 8.0, t.rows[1]).unwrap();
        assert_eq!(spot.kind, "insertRow");
        let spot = crate::engine::table_spot(&mut s, 0, t.left - 6.0, t.top - 6.0).unwrap();
        assert_eq!(spot.kind, "moveTable");
    }

    /// A picture in line with the text is still a picture (it keeps its proportions).
    #[test]
    fn a_picture_in_line_is_a_picture() {
        let mut s = Session::new(wordcraft_engine::doc::Document::new());
        let png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";
        run(&mut s, "insert.picture", json!({ "data": png, "width": 100, "height": 60 })).unwrap();
        let g = page_guides(&mut s, 0).unwrap().objects[0];
        crate::engine::click_at(&mut s, 0, g.x + g.width / 2.0, g.y + g.height / 2.0, false).unwrap();
        let st = crate::engine::doc_state(1, &mut s);
        assert_eq!((st.object_kind, st.object_floating), (Some("picture"), false));
    }
}
