/**
 * The pages of one document, laid out and drawn by Lithora's engine.
 *
 * The engine returns each page as a bitmap; this view shows them, draws the cursor and
 * selection on top, and sends typing, keys, clicks and clipboard actions back. A hidden text
 * box at the cursor takes the keyboard, so input methods, dead keys and paste work as they do
 * in any text field.
 */
import React, { forwardRef, useCallback, useEffect, useImperativeHandle, useLayoutEffect, useRef, useState } from 'react';
import { flushSync } from 'react-dom';
import { writeHtml, writeText } from '@tauri-apps/plugin-clipboard-manager';
import { DocState, FindMark, Mark, PageGuides, Place, TableGuide, TableSpot, engine } from './engine';
import { ColumnWidths, FindMarks, GuideLines, InsertMark, LengthUnit, ObjectFrame, ObjectFrames, PickBox, Pill, STRIP, STRIP_GAP, TableTools, lengthText } from './PageOverlays';
import { GuideLine, Handle, Rect, SNAP_PIXELS, SnapLine, SnapTargets, addRect, noTargets, resizeRect, snapLine, snapMove, snapResize } from './snap';
import type { Strings } from './strings';
import { Arrange, around, arranged, between } from './arrange';

const POINTS_PER_INCH = 72;
const CSS_DPI = 96;

// Browser key names that differ from the engine's (see WordCraft's keymap).
const KEY_NAMES: Record<string, string> = {
  ArrowLeft: 'Left',
  ArrowRight: 'Right',
  ArrowUp: 'Up',
  ArrowDown: 'Down',
  ' ': 'Space',
};
const NAMED_KEYS = new Set(['Left', 'Right', 'Up', 'Down', 'Home', 'End', 'PageUp', 'PageDown', 'Enter', 'Tab', 'Backspace', 'Delete', 'Escape', 'Space', 'Insert']);

/** The engine's name for a key press, such as `Mod+B` or `Shift+Left`, or null for plain typing. */
export function keyCombo(e: React.KeyboardEvent): string | null {
  const mod = e.ctrlKey || e.metaKey;
  // AltGr (Ctrl+Alt on Windows) types characters on many keyboard layouts.
  // A plain letter (the key's own Latin letter, or a Russian or Armenian one, which those
  // layouts never type with AltGr) means Ctrl+Alt was meant as a shortcut, such as Ctrl+Alt+M.
  const plainLetter =
    (/^Key[A-Z]$/.test(e.code) && e.key.toUpperCase() === e.code.slice(3)) || /^[\u0400-\u04FF\u0531-\u0587]$/.test(e.key);
  const altGr = e.ctrlKey && e.altKey && e.key.length === 1 && !plainLetter;
  let name = KEY_NAMES[e.key] ?? e.key;
  const named = NAMED_KEYS.has(name) || /^F([1-9]|1[0-9]|2[0-4])$/.test(name);
  if (!named) {
    if (!mod && !e.altKey) return null;
    if (altGr) return null;
    // With modifiers, use the physical key so Shift doesn't turn "1" into "!", and
    // shortcuts work the same with a Russian or Armenian keyboard layout.
    if (/^Key[A-Z]$/.test(e.code)) name = e.code.slice(3);
    else if (/^Digit[0-9]$/.test(e.code)) name = e.code.slice(5);
    // Ctrl+= is subscript and Ctrl+Shift+= superscript, as in Word.
    else if (e.code === 'Equal') name = '=';
    else if (e.code === 'Minus') name = '-';
    else if (name.length === 1) name = name.toUpperCase();
    else return null;
  }
  if (name === 'Space' && !mod && !e.altKey) return null;
  return `${mod ? 'Mod+' : ''}${e.altKey ? 'Alt+' : ''}${e.shiftKey ? 'Shift+' : ''}${name}`;
}

export interface PageViewHandle {
  /**
   * Run an engine command on this document; resolves to the command's own answer. The keyboard
   * goes back to the page afterwards unless `keepFocus` (a search box is typing, say).
   */
  command(name: string, params?: Record<string, unknown>, keepFocus?: boolean): Promise<unknown>;
  /** Run several commands as one batch, in order (each still its own undo step). */
  commands(list: [string, Record<string, unknown>?][]): Promise<void>;
  /** Make an edit with the engine directly, in turn with typing (Proofread's fixes). */
  edit(action: () => Promise<DocState | null>): Promise<void>;
  copy(): Promise<void>;
  cut(): Promise<void>;
  focus(): void;
  /** The size of the area the pages are shown in, in CSS pixels. */
  viewport(): { width: number; height: number };
  /** Put pictures (files) on the page at a point in the window, as dropped there. */
  dropPictures(paths: string[], clientX: number, clientY: number): Promise<void>;
  /** Line up the selected objects with each other. */
  arrange(how: Arrange): Promise<void>;
  /** Scroll the selection to the middle of the screen and make it flash (a found mistake). */
  reveal(): void;
}

interface PageViewProps {
  t: Strings;
  doc: DocState;
  zoom: number;
  /** Every change to the document or cursor. */
  onState(state: DocState): void;
  onError(message: string): void;
  /** App shortcuts such as Ctrl+S; return true when handled. */
  onShortcut(combo: string): boolean;
  onCurrentPage(page: number): void;
  /** A right click on a page, at a point in the window. */
  onContextMenu(x: number, y: number): void;
  /** Read mode: the keyboard moves around and copies, but doesn't change the document. */
  readOnly?: boolean;
  /** What is dragged sticks to margins, other objects and table borders (Alt lets go of them). */
  snap: boolean;
  /** Lengths shown while dragging. */
  unit: LengthUnit;
  /** The Find bar's matches, to highlight; null while it is closed. */
  findMarks: FindMark[] | null;
}

/** Keys that change nothing, allowed in Read mode. */
const READ_KEYS = /^(Shift\+)?(Left|Right|Up|Down|Home|End|PageUp|PageDown)$|^Mod\+(Shift\+)?(Left|Right|Up|Down|Home|End|A)$/;

/** A file's bytes as base64. */
function fileBase64(file: Blob): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result).replace(/^data:[^,]*,/, ''));
    reader.onerror = () => reject(reader.error);
    reader.readAsDataURL(file);
  });
}

/** Mouse pointers for a table's selection areas: an arrow down over a column, right over a row. */
const arrowCursor = (path: string, hx: number, hy: number) =>
  `url("data:image/svg+xml,${encodeURIComponent(
    `<svg xmlns='http://www.w3.org/2000/svg' width='16' height='16'><path d='${path}' fill='black' stroke='white' stroke-width='1'/></svg>`,
  )}") ${hx} ${hy}, pointer`;
const TABLE_CURSORS: Record<TableSpot['kind'], string> = {
  column: 'col-resize',
  row: 'row-resize',
  corner: 'nwse-resize',
  selectColumn: arrowCursor('M5 1h6v8h4l-7 6.5L1 9h4z', 8, 15),
  selectRow: arrowCursor('M1 5v6h8v4l6.5-7L9 1v4z', 15, 8),
  selectTable: 'move',
  moveTable: 'move',
  insertRow: 'pointer',
  insertColumn: 'pointer',
};

/** A drag on a table border (resizing), its move handle, or a selection area (selecting rows or columns). */
interface TableDrag {
  spot: TableSpot;
  page: number;
  x: number;
  y: number;
  /** Where the pointer is, and where the drag goes once it has snapped. */
  toX: number;
  toY: number;
  guides: GuideLine[];
}

/** A selected object being moved or resized. */
interface ObjectDrag {
  kind: 'move' | Handle;
  /** The object as it was. */
  frame: Mark;
  startX: number;
  startY: number;
  /** Where it goes: a page and a rectangle on it. */
  page: number;
  rect: Rect;
  guides: GuideLine[];
  /** A picture of the object, to drag along. */
  ghost: string | null;
  /** Several objects dragged together (`frame` is the box around them), and their pictures. */
  group: Mark[] | null;
  ghosts: (string | null)[];
  moved: boolean;
}

/** Selected text being dragged to another place. */
interface TextDrag {
  from: Place;
  startX: number;
  startY: number;
  moved: boolean;
  /** Where it would go. */
  mark: Mark | null;
  /** Pressed with Ctrl: a click takes the piece out of the selection. */
  letGo: boolean;
}

/** A box being dragged around objects, to select them. */
interface BoxDrag {
  page: number;
  from: [number, number];
  to: [number, number];
  add: boolean;
}

/** How far (points) outside the text area a press starts a box instead of selecting text. */
const BOX_MARGIN = 14;

/** A press has to move this far (pixels) before it drags an object. */
const DRAG_START = 3;

const near = (a: number, b: number) => Math.abs(a - b) < 0.6;
const markOf = (page: number, [x, y, width, height]: Rect): Mark => ({ page, x, y, width, height });
const markRect = (m: Mark): Rect => [m.x, m.y, m.width, m.height];
const sameMark = (a: Mark | null, b: Mark) =>
  !!a && a.page === b.page && near(a.x, b.x) && near(a.y, b.y) && near(a.width, b.width) && near(a.height, b.height);

/** The page itself: its edges, margins and middle. */
function pageTargets(g: PageGuides): SnapTargets {
  const t = noTargets();
  addRect(t, [0, 0, g.width, g.height]);
  addRect(t, [g.body.x, g.body.y, g.body.width, g.body.height]);
  return t;
}

/** Everything on a page that a dragged object or table lines up with, but itself. */
function objectTargets(g: PageGuides, self: Rect[], selfTable?: TableGuide, middles = true): SnapTargets {
  const t = pageTargets(g);
  for (const o of g.objects) {
    if (self.some((r) => near(o.x, r[0]) && near(o.y, r[1]) && near(o.width, r[2]) && near(o.height, r[3]))) continue;
    addRect(t, [o.x, o.y, o.width, o.height], middles);
  }
  for (const table of g.tables) {
    if (table === selfTable) continue;
    for (const at of table.cols) t.x.push({ at, from: table.top, to: table.bottom });
    for (const at of table.rows) t.y.push({ at, from: table.left, to: table.right });
  }
  return t;
}

/** The table a border belongs to, and which of its borders it is. */
function borderOf(g: PageGuides | null, spot: TableSpot): { table: TableGuide; line: number } | null {
  for (const table of g?.tables ?? []) {
    if (spot.kind === 'column' && near(table.top, spot.y0) && near(table.bottom, spot.y1)) {
      const line = table.cols.findIndex((c) => near(c, spot.x0));
      if (line >= 0) return { table, line };
    }
    if (spot.kind === 'row' && near(table.left, spot.x0) && near(table.right, spot.x1)) {
      const line = table.rows.findIndex((r) => near(r, spot.y0));
      if (line > 0) return { table, line };
    }
    if (spot.kind === 'corner' && near(table.right, spot.x0) && near(table.bottom, spot.y0)) return { table, line: table.cols.length - 1 };
    if (spot.kind === 'moveTable' && near(table.left, spot.x0) && near(table.top, spot.y0)) return { table, line: 0 };
  }
  return null;
}

/**
 * What a column border snaps to: the margins, the borders of other tables, other objects, and
 * the places where a column beside it gets as wide as another one.
 */
function columnTargets(g: PageGuides, table: TableGuide, line: number, only: boolean): SnapLine[] {
  const lines = objectTargets(g, [], table, false).x;
  const across = { from: table.top, to: table.bottom };
  const [prev, next] = [table.cols[line - 1], table.cols[line + 1]];
  // The column to the right gives way, unless only the one to the left changes.
  const shared = next !== undefined && !only;
  if (prev !== undefined && shared) lines.push({ at: (prev + next) / 2, ...across });
  table.cols.slice(1).forEach((c, i) => {
    const width = c - table.cols[i];
    if (i === line - 1 || i === line) return;
    if (prev !== undefined) lines.push({ at: prev + width, ...across });
    if (shared) lines.push({ at: next - width, ...across });
  });
  return lines;
}

/** A row's bottom border snaps to where the row is as tall as another. */
function rowTargets(table: TableGuide, line: number): SnapLine[] {
  const heights = table.rows.slice(1).map((r, i) => r - table.rows[i]);
  return heights.filter((_, i) => i !== line - 1).map((h) => ({ at: table.rows[line - 1] + h, from: table.left, to: table.right }));
}

/** Where each open document was scrolled to, so switching tabs comes back to the same place. */
const savedScroll = new Map<number, { top: number; left: number }>();

/** Forget a closed document's scroll position. */
export function forgetScroll(id: number) {
  savedScroll.delete(id);
}

export const PageView = forwardRef<PageViewHandle, PageViewProps>(function PageView(
  { t, doc, zoom, onState, onError, onShortcut, onCurrentPage, onContextMenu, readOnly, snap, unit, findMarks },
  ref,
) {
  const id = doc.id;
  const pxPerPt = (CSS_DPI * zoom) / POINTS_PER_INCH;
  const renderScale = pxPerPt * (window.devicePixelRatio || 1);

  const scroller = useRef<HTMLDivElement>(null);
  const input = useRef<HTMLTextAreaElement>(null);
  const column = useRef<HTMLDivElement>(null);
  const cursorEl = useRef<HTMLDivElement>(null);
  const canvases = useRef<(HTMLCanvasElement | null)[]>([]);
  const queue = useRef<Promise<unknown>>(Promise.resolve());
  const pending = useRef(0);
  /** Edits sent to the queue so far, to tell whether typing is still the last one waiting. */
  const queued = useRef(0);
  /** Typed text not yet sent, while its edit is still the last one waiting. */
  const typing = useRef<{ text: string; at: number } | null>(null);
  /** An edit's new state hasn't been shown yet (it comes with the page it changed). */
  const unshown = useRef(false);
  const latest = useRef(doc);
  // While an edit's state waits for its page, an older one coming back from the app must not replace it.
  if (!unshown.current) latest.current = doc;
  const dragging = useRef(false);
  const composing = useRef(false);
  const followCursor = useRef(false);
  // reveal(): the selection scrolls to the middle of the screen and flashes.
  const [revealTick, setRevealTick] = useState(0);
  const [flash, setFlash] = useState(0);
  useEffect(() => {
    if (revealTick === 0) return;
    const frame = requestAnimationFrame(() => {
      const mark = scroller.current?.querySelector('[data-sel-mark]') ?? cursorEl.current;
      mark?.scrollIntoView({ block: 'center', inline: 'nearest' });
      setFlash((n) => n + 1);
    });
    return () => cancelAnimationFrame(frame);
  }, [revealTick]);
  useEffect(() => {
    if (flash === 0) return;
    const timer = setTimeout(() => setFlash(0), 1600);
    return () => clearTimeout(timer);
  }, [flash]);

  // Which pages are on screen, which bitmaps are out of date, and the scale each canvas holds
  // the engine's last drawing of its page at (so the engine can send only what changed).
  const visible = useRef(new Set<number>());
  const stale = useRef(new Set<number>());
  const drawn = useRef(new Map<number, number>());
  const painting = useRef(false);
  const scaleRef = useRef(renderScale);
  scaleRef.current = renderScale;
  const [, setPaintTick] = useState(0);

  // Edits reach the engine one at a time, in the order they were made.
  const enqueue = useCallback(<T,>(task: () => Promise<T>): Promise<T> => {
    const next = queue.current.then(task, task);
    queue.current = next.catch(() => undefined);
    return next;
  }, []);

  /** Bring one page's canvas up to date. Call it from the queue, between edits. */
  const paintPage = useCallback(
    async (page: number) => {
      const scale = scaleRef.current;
      if (!canvases.current[page]) return;
      const image = await engine.renderPage(id, page, scale, drawn.current.get(page) === scale);
      const canvas = canvases.current[page];
      if (!canvas) return;
      if (canvas.width !== image.width || canvas.height !== image.height) {
        // A new size clears the canvas: it needs the whole page.
        canvas.width = image.width;
        canvas.height = image.height;
        if (!image.band || image.top !== 0 || image.band.height !== image.height) {
          drawn.current.delete(page);
          stale.current.add(page);
          return;
        }
      }
      if (image.band) canvas.getContext('2d')?.putImageData(image.band, 0, image.top);
      drawn.current.set(page, scale);
    },
    [id],
  );

  /** Draw the visible pages that are out of date, the cursor's page first. */
  const paintVisible = useCallback(() => {
    if (painting.current) return;
    painting.current = true;
    const loop = async () => {
      try {
        for (;;) {
          // Typing is ahead of drawing: the last edit draws its own page, then this goes on.
          if (pending.current > 0) break;
          const cursorPage = latest.current.cursor?.page ?? -1;
          const todo = [...stale.current].filter((p) => visible.current.has(p));
          if (todo.length === 0) break;
          todo.sort((a, b) => (a === cursorPage ? -1 : b === cursorPage ? 1 : a - b));
          const page = todo[0];
          stale.current.delete(page);
          await enqueue(() => paintPage(page));
        }
      } catch (e) {
        onError(String(e));
      } finally {
        painting.current = false;
      }
    };
    void loop();
  }, [enqueue, onError, paintPage]);

  const markAllStale = useCallback(() => {
    stale.current = new Set(latest.current.pages.map((_, i) => i));
    paintVisible();
  }, [paintVisible]);

  // Pages that are gone take their canvases with them.
  useLayoutEffect(() => {
    canvases.current.length = Math.min(canvases.current.length, doc.pages.length);
  }, [doc.pages.length]);

  // Watch which pages are on screen (with a margin, so scrolling finds them drawn).
  useEffect(() => {
    const root = scroller.current;
    if (!root) return;
    const observer = new IntersectionObserver(
      (entries) => {
        for (const entry of entries) {
          const page = Number((entry.target as HTMLElement).dataset.page);
          if (entry.isIntersecting) visible.current.add(page);
          else visible.current.delete(page);
        }
        paintVisible();
      },
      { root, rootMargin: '600px 0px' },
    );
    // Pages far from the screen give their bitmap back, so a long document doesn't fill the
    // memory; they are drawn again when they come near.
    const keeper = new IntersectionObserver(
      (entries) => {
        for (const entry of entries) {
          if (entry.isIntersecting) continue;
          const page = Number((entry.target as HTMLElement).dataset.page);
          const canvas = canvases.current[page];
          if (!canvas || canvas.width === 0) continue;
          canvas.width = 0;
          canvas.height = 0;
          drawn.current.delete(page);
          stale.current.add(page);
        }
      },
      { root, rootMargin: '3000px 0px' },
    );
    root.querySelectorAll('[data-page]').forEach((el) => {
      observer.observe(el);
      keeper.observe(el);
    });
    return () => {
      observer.disconnect();
      keeper.disconnect();
    };
  }, [doc.pages.length, paintVisible, zoom]);

  // Redraw everything when the zoom changes or another document is shown.
  useEffect(() => {
    markAllStale();
  }, [renderScale, id, markAllStale]);

  /**
   * Show the edits made so far: the cursor's page is drawn first, then the new cursor and the
   * new text go on screen in the same frame. Other pages follow as they come into view.
   */
  const settle = useCallback(async () => {
    // Every edit can reflow any page; the engine sends nothing for a page that didn't change.
    stale.current = new Set(latest.current.pages.map((_, i) => i));
    const at = latest.current.cursor ?? latest.current.selection[latest.current.selection.length - 1];
    let failed: unknown = null;
    if (at && visible.current.has(at.page)) {
      stale.current.delete(at.page);
      try {
        await paintPage(at.page);
      } catch (e) {
        stale.current.add(at.page);
        failed = e;
      }
    }
    if (unshown.current) {
      unshown.current = false;
      flushSync(() => onState(latest.current));
    }
    paintVisible();
    if (failed) throw failed;
  }, [onState, paintPage, paintVisible]);

  /** Send one edit. While more are waiting, the screen catches up after the last one. */
  const run = useCallback(
    (action: () => Promise<DocState | null>, follow = true) => {
      pending.current += 1;
      queued.current += 1;
      return enqueue(async () => {
        try {
          const next = await action();
          if (next) {
            latest.current = next;
            unshown.current = true;
            if (follow) followCursor.current = true;
          }
        } finally {
          pending.current -= 1;
          if (pending.current === 0) await settle();
        }
      }).catch((e) => onError(String(e)));
    },
    [enqueue, onError, settle],
  );

  // Keep the cursor (or, with no cursor, the selection) on screen after typing and moving.
  useEffect(() => {
    if (followCursor.current) {
      const mark = cursorEl.current ?? scroller.current?.querySelector('[data-sel-mark]');
      mark?.scrollIntoView({ block: 'nearest', inline: 'nearest' });
      followCursor.current = false;
    }
    setPaintTick((t) => t + 1);
  }, [doc]);

  // The cursor stays solid while it moves, and starts blinking again once it rests.
  useLayoutEffect(() => {
    const el = cursorEl.current;
    if (!el) return;
    el.style.animation = 'none';
    void el.offsetWidth;
    el.style.animation = '';
  }, [doc.cursor?.page, doc.cursor?.x, doc.cursor?.y]);

  // Move the hidden text box to the cursor.
  useLayoutEffect(() => {
    const at = doc.cursor ?? doc.selection[doc.selection.length - 1];
    const box = input.current;
    const pageEl = at && (column.current?.querySelector(`[data-page="${at.page}"]`) as HTMLElement | null);
    if (!box || !pageEl || !at) return;
    box.style.left = `${pageEl.offsetLeft + at.x * pxPerPt}px`;
    box.style.top = `${pageEl.offsetTop + at.y * pxPerPt}px`;
  }, [doc, pxPerPt]);

  const focus = useCallback(() => input.current?.focus({ preventScroll: true }), []);

  const command = useCallback(
    async (name: string, params?: Record<string, unknown>, keepFocus?: boolean) => {
      let answer: unknown = null;
      let failed: unknown = null;
      await run(async () => {
        try {
          const reply = await engine.command(id, name, params);
          answer = reply.result;
          return reply.state;
        } catch (e) {
          failed = e;
          return null;
        }
      });
      if (!keepFocus) focus();
      if (failed) throw failed;
      return answer;
    },
    [focus, id, run],
  );

  const commands = useCallback(
    async (list: [string, Record<string, unknown>?][]) => {
      await run(async () => {
        let last: DocState | null = null;
        for (const [name, params] of list) {
          last = (await engine.command(id, name, params)).state;
        }
        return last;
      });
      focus();
    },
    [focus, id, run],
  );

  const copy = useCallback(async () => {
    const answer = (await command('edit.copy')) as { text?: string; html?: string } | null;
    if (answer?.html) await writeHtml(answer.html, answer.text ?? '');
    else if (answer?.text) await writeText(answer.text);
  }, [command]);

  const cut = useCallback(async () => {
    const answer = (await command('edit.cut')) as { text?: string; html?: string } | null;
    if (answer?.html) await writeHtml(answer.html, answer.text ?? '');
    else if (answer?.text) await writeText(answer.text);
  }, [command]);

  const edit = useCallback(async (action: () => Promise<DocState | null>) => {
    await run(action);
  }, [run]);

  const viewport = useCallback(() => {
    const el = scroller.current;
    return { width: el?.clientWidth ?? window.innerWidth, height: el?.clientHeight ?? window.innerHeight };
  }, []);

  const dropPictures = useCallback(
    async (paths: string[], clientX: number, clientY: number) => {
      const target = document.elementFromPoint(clientX, clientY)?.closest('[data-page]') as HTMLElement | null;
      if (target) {
        const box = target.getBoundingClientRect();
        const page = Number(target.dataset.page);
        const x = (clientX - box.left) / pxPerPt;
        const y = (clientY - box.top) / pxPerPt;
        await run(() => engine.click(id, page, x, y, false), false);
      }
      await run(async () => {
        let last: DocState | null = null;
        for (const path of paths) last = (await engine.command(id, 'insert.picture', { path })).state;
        return last;
      });
      focus();
    },
    [focus, id, pxPerPt, run],
  );

  /** Move the selected objects to these rectangles' corners, all in one Undo step. */
  const placeObjects = useCallback(
    (was: Mark[], places: Place[]) =>
      run(async () => {
        const now = latest.current.objects;
        if (now.length !== was.length || !now.every((m, i) => sameMark(m, was[i]))) return null;
        return engine.moveObjects(id, places);
      }, false),
    [id, run],
  );

  const arrange = useCallback(
    async (how: Arrange) => {
      const was = latest.current.objects;
      if (was.length < 2) return;
      // Those on the first one's page line up with it.
      const here = was.filter((m) => m.page === was[0].page);
      const to = arranged(here.map(markRect), how);
      await placeObjects(
        was,
        was.map((m) => {
          const i = here.indexOf(m);
          return i < 0 ? m : { page: m.page, x: to[i][0], y: to[i][1] };
        }),
      );
      focus();
    },
    [focus, placeObjects],
  );

  const reveal = useCallback(() => setRevealTick((t) => t + 1), []);

  useImperativeHandle(ref, () => ({ command, commands, edit, copy, cut, focus, viewport, dropPictures, arrange, reveal }), [
    command,
    commands,
    edit,
    copy,
    cut,
    focus,
    viewport,
    dropPictures,
    arrange,
    reveal,
  ]);

  // Start typing straight away in a newly shown document.
  useEffect(() => {
    focus();
  }, [id, focus]);

  /** Type text. Keys pressed while the engine is busy go to it together, as one edit. */
  const typeText = (text: string) => {
    if (!text) return;
    const open = typing.current;
    if (open && open.at === queued.current) {
      open.text += text;
      return;
    }
    const box = { text, at: 0 };
    typing.current = box;
    void run(() => {
      if (typing.current === box) typing.current = null;
      return engine.type(id, box.text);
    });
    box.at = queued.current;
  };

  const onKeyDown = (e: React.KeyboardEvent<HTMLTextAreaElement>) => {
    if (e.nativeEvent.isComposing || composing.current) return;
    const combo = keyCombo(e);
    if (!combo) return; // plain typing arrives as input
    if (onShortcut(combo)) {
      e.preventDefault();
      return;
    }
    if (readOnly && !READ_KEYS.test(combo) && combo !== 'Mod+C' && combo !== 'Mod+Insert') {
      e.preventDefault();
      return;
    }
    if (combo === 'Mod+C' || combo === 'Mod+Insert') {
      e.preventDefault();
      void copy();
      return;
    }
    if (combo === 'Mod+X' || combo === 'Shift+Delete') {
      e.preventDefault();
      void cut();
      return;
    }
    // Paste arrives as a paste event, with the copied formatting.
    if (combo === 'Mod+V' || combo === 'Shift+Insert') return;
    // Leave Alt+F4 and other plain Alt keys to the system.
    if (/^Alt\+F\d+$/.test(combo)) return;
    e.preventDefault();
    // Arrow keys nudge a selected picture, shape or text box that floats on the page.
    const nudge = /^(Shift\+)?(Left|Right|Up|Down)$/.exec(combo);
    if (nudge && latest.current.object && latest.current.objectFloating) {
      const step = nudge[1] ? 10 : 1;
      const dx = nudge[2] === 'Left' ? -step : nudge[2] === 'Right' ? step : 0;
      const dy = nudge[2] === 'Up' ? -step : nudge[2] === 'Down' ? step : 0;
      if (latest.current.objects.length > 1) {
        run(() => engine.moveObjects(id, latest.current.objects.map((m) => ({ page: m.page, x: m.x + dx, y: m.y + dy }))));
        return;
      }
      run(async () => (await engine.command(id, 'arrange.nudge', { dx, dy })).state);
      return;
    }
    run(async () => (await engine.key(id, combo)) ?? null);
  };

  const onInput = (e: React.FormEvent<HTMLTextAreaElement>) => {
    if (composing.current) return;
    const box = e.currentTarget;
    const text = box.value;
    box.value = '';
    if (readOnly) return;
    typeText(text);
  };

  const onPaste = (e: React.ClipboardEvent<HTMLTextAreaElement>) => {
    e.preventDefault();
    if (readOnly) return;
    const data = e.clipboardData;
    // A copied picture (a screenshot, an image from a web page) goes in as a picture.
    const picture = [...data.items].find((item) => item.kind === 'file' && item.type.startsWith('image/'))?.getAsFile();
    if (picture && !data.getData('text/plain')) {
      run(async () => (await engine.command(id, 'insert.picture', { data: await fileBase64(picture) })).state);
      return;
    }
    const params: Record<string, string> = {};
    const text = data.getData('text/plain');
    const html = data.getData('text/html');
    const rtf = data.getData('text/rtf');
    if (text) params.text = text;
    if (html) params.html = html;
    if (rtf) params.rtf = rtf;
    if (Object.keys(params).length === 0) return;
    run(async () => (await engine.command(id, 'edit.paste', params)).state);
  };

  const pointOnPage = (e: React.MouseEvent<HTMLElement>) => {
    const box = e.currentTarget.getBoundingClientRect();
    return { x: (e.clientX - box.left) / pxPerPt, y: (e.clientY - box.top) / pxPerPt };
  };

  const pageEl = useCallback((page: number) => (column.current?.querySelector(`[data-page="${page}"]`) ?? null) as HTMLElement | null, []);

  // What is on each page to line up with, asked for once per page until the document changes.
  const guideCache = useRef<{ doc: DocState | null; pages: Map<number, Promise<PageGuides | null>> }>({ doc: null, pages: new Map() });
  /** Those that have come back. */
  const readyGuides = useRef<{ doc: DocState | null; pages: Map<number, PageGuides> }>({ doc: null, pages: new Map() });
  const pageGuides = useCallback(
    (page: number) => {
      const cache = guideCache.current;
      if (cache.doc !== latest.current) {
        cache.doc = latest.current;
        cache.pages = new Map();
      }
      let asked = cache.pages.get(page);
      if (!asked) {
        const doc = latest.current;
        asked = engine.pageGuides(id, page).catch(() => null);
        void asked.then((g) => {
          if (readyGuides.current.doc !== doc) readyGuides.current = { doc, pages: new Map() };
          if (g) readyGuides.current.pages.set(page, g);
        });
        cache.pages.set(page, asked);
      }
      return asked;
    },
    [id],
  );
  /** The guides of the pages a drag has been on, ready to use as the pointer moves. */
  const dragGuides = useRef(new Map<number, PageGuides | null>());
  const loadDragGuides = useCallback(
    (page: number) => {
      const at = dragGuides.current;
      if (at.has(page)) return;
      at.set(page, null);
      void pageGuides(page).then((g) => {
        if (dragGuides.current === at) at.set(page, g);
      });
    },
    [pageGuides],
  );
  const startDragGuides = (page: number) => {
    dragGuides.current = new Map();
    loadDragGuides(page);
  };
  const reach = SNAP_PIXELS / pxPerPt;
  const snapRef = useRef(snap);
  snapRef.current = snap;

  // The table under the pointer shows its tools. They stay while the pointer is on its way to
  // them (or on them), but coming from the text beside a table doesn't bring them up.
  const [tools, setTools] = useState<{ page: number; table: TableGuide } | null>(null);
  const toolsRef = useRef(tools);
  toolsRef.current = tools;
  const pointer = useRef<{ page: number; x: number; y: number } | null>(null);
  const showTools = useCallback(
    async (page: number) => {
      const g = await pageGuides(page);
      const at = pointer.current;
      if (!at || at.page !== page) {
        if (!at) setTools(null);
        return;
      }
      const within = (b: TableGuide, l: number, u: number, r: number, d: number) =>
        at.x >= b.left - l && at.x <= b.right + r && at.y >= b.top - u && at.y <= b.bottom + d;
      const inside = (g?.tables ?? []).filter((b) => within(b, 1, 1, 1, 1));
      // Of tables inside tables, the innermost.
      let table: TableGuide | undefined = inside.sort((a, b) => a.right - a.left - (b.right - b.left))[0];
      if (!table) {
        const was = toolsRef.current?.page === page ? toolsRef.current.table : null;
        const strip = (STRIP_GAP + STRIP + 4) / pxPerPt;
        table = was ? g?.tables.find((b) => near(b.left, was.left) && near(b.top, was.top) && within(b, 24, 14, strip, strip)) : undefined;
      }
      const found = table;
      setTools((was) => (!found ? null : was?.page === page && was.table === found ? was : { page, table: found }));
    },
    [pageGuides, pxPerPt],
  );
  // An edit can move the table, or add to it.
  useEffect(() => {
    if (toolsRef.current) void showTools(toolsRef.current.page);
  }, [doc, showTools]);

  // Tables: what is under the pointer (a border to drag, a row or column to select).
  const [hoverSpot, setHoverSpot] = useState<{ page: number; spot: TableSpot } | null>(null);
  const hoverRef = useRef(hoverSpot);
  hoverRef.current = hoverSpot;
  const spotAsk = useRef<{ busy: boolean; next: { page: number; x: number; y: number } | null }>({ busy: false, next: null });
  const askSpot = useCallback(
    (page: number, x: number, y: number) => {
      const a = spotAsk.current;
      a.next = { page, x, y };
      if (a.busy) return;
      a.busy = true;
      void (async () => {
        while (a.next) {
          const at = a.next;
          a.next = null;
          const spot = await engine.tableSpot(id, at.page, at.x, at.y).catch(() => null);
          setHoverSpot(spot ? { page: at.page, spot } : null);
        }
        a.busy = false;
      })();
    },
    [id],
  );
  const [tableDrag, setTableDrag] = useState<TableDrag | null>(null);
  const tableDragRef = useRef(tableDrag);
  tableDragRef.current = tableDrag;

  /** Where a Ctrl+drag that adds a piece of text began. */
  const adding = useRef<Place | null>(null);
  const [textDrag, setTextDrag] = useState<TextDrag | null>(null);
  const textDragRef = useRef(textDrag);
  textDragRef.current = textDrag;
  const [boxDrag, setBoxDrag] = useState<BoxDrag | null>(null);
  const boxDragRef = useRef(boxDrag);
  boxDragRef.current = boxDrag;

  /** The page under the pointer, or the nearest above or below it, and the point on it. */
  const placeOf = useCallback(
    (e: { clientX: number; clientY: number }): Place | null => {
      let best: Place | null = null;
      let away = Infinity;
      column.current?.querySelectorAll<HTMLElement>('[data-page]').forEach((el) => {
        const r = el.getBoundingClientRect();
        const d = Math.max(r.top - e.clientY, e.clientY - r.bottom, 0);
        if (d < away) {
          away = d;
          best = { page: Number(el.dataset.page), x: (e.clientX - r.left) / pxPerPt, y: (e.clientY - r.top) / pxPerPt };
        }
      });
      return best;
    },
    [pxPerPt],
  );

  // Dragging selected text: a cursor shows where it would go, and letting go puts it there
  // (a copy of it, with Ctrl).
  useEffect(() => {
    if (!textDrag) return;
    let asking = false;
    let next: Place | null = null;
    let over = false;
    const ask = async (at: Place) => {
      next = at;
      if (asking) return;
      asking = true;
      while (next && !over) {
        const p: Place = next;
        next = null;
        const mark = await engine.dropMark(id, p).catch(() => null);
        if (!over) setTextDrag((d) => d && { ...d, mark });
      }
      asking = false;
    };
    const move = (e: MouseEvent) => {
      if ((e.buttons & 1) === 0) return textDragRef.current?.moved ? setTextDrag(null) : up(e);
      const d = textDragRef.current;
      if (!d) return;
      const moved = d.moved || Math.hypot(e.clientX - d.startX, e.clientY - d.startY) >= DRAG_START + 1;
      if (!moved) return;
      if (!d.moved) setTextDrag({ ...d, moved });
      const at = placeOf(e);
      if (at) void ask(at);
    };
    const up = (e: MouseEvent) => {
      const d = textDragRef.current;
      textDragRef.current = null;
      setTextDrag(null);
      if (!d) return;
      const at = placeOf(e);
      if (!d.moved) run(() => (d.letGo ? engine.addText(id, d.from, d.from, true) : engine.click(id, d.from.page, d.from.x, d.from.y, false)), false);
      else if (at) run(async () => (await engine.dropText(id, at, e.ctrlKey || e.metaKey)).state);
    };
    const key = (e: KeyboardEvent) => {
      if (e.key !== 'Escape') return;
      e.preventDefault();
      e.stopPropagation();
      setTextDrag(null);
    };
    window.addEventListener('mousemove', move);
    window.addEventListener('mouseup', up);
    window.addEventListener('keydown', key, true);
    return () => {
      over = true;
      window.removeEventListener('mousemove', move);
      window.removeEventListener('mouseup', up);
      window.removeEventListener('keydown', key, true);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [textDrag !== null, id, placeOf, run]);

  // Dragging a box around objects selects them.
  useEffect(() => {
    if (!boxDrag) return;
    const at = (e: MouseEvent): BoxDrag | null => {
      const d = boxDragRef.current;
      const box = d && pageEl(d.page)?.getBoundingClientRect();
      return d && box ? { ...d, to: [(e.clientX - box.left) / pxPerPt, (e.clientY - box.top) / pxPerPt] } : null;
    };
    const move = (e: MouseEvent) => setBoxDrag((e.buttons & 1) === 0 ? null : at(e));
    const up = (e: MouseEvent) => {
      const d = at(e);
      setBoxDrag(null);
      if (!d) return;
      const area = between(...d.from, ...d.to);
      if (Math.hypot(area[2], area[3]) * pxPerPt < DRAG_START) {
        if (!d.add) run(() => engine.click(id, d.page, d.from[0], d.from[1], false), false);
        return;
      }
      run(() => engine.pickInBox(id, d.page, area, d.add), false);
    };
    const key = (e: KeyboardEvent) => {
      if (e.key !== 'Escape') return;
      e.preventDefault();
      e.stopPropagation();
      setBoxDrag(null);
    };
    window.addEventListener('mousemove', move);
    window.addEventListener('mouseup', up);
    window.addEventListener('keydown', key, true);
    return () => {
      window.removeEventListener('mousemove', move);
      window.removeEventListener('mouseup', up);
      window.removeEventListener('keydown', key, true);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [boxDrag !== null, id, pageEl, pxPerPt, run]);

  const onPageMouseDown = (e: React.MouseEvent<HTMLElement>, page: number) => {
    if (e.button === 2) {
      // Right click: the cursor moves there first, unless it is on the selection.
      e.preventDefault();
      focus();
      const { x, y } = pointOnPage(e);
      const inSelection = latest.current.selection.some(
        (r) => r.page === page && x >= r.x && x <= r.x + r.width && y >= r.y && y <= r.y + r.height,
      );
      const o = latest.current.object;
      const onObject = [...latest.current.objects, ...(o ? [o] : [])].some(
        (m) => m.page === page && x >= m.x && x <= m.x + m.width && y >= m.y && y <= m.y + m.height,
      );
      if (!inSelection && !onObject) run(() => engine.click(id, page, x, y, false), false);
      return;
    }
    if (e.button !== 0) return;
    e.preventDefault();
    focus();
    const { x, y } = pointOnPage(e);
    const hover = hoverRef.current?.page === page ? hoverRef.current.spot : null;
    if (hover && !readOnly) {
      if (hover.kind === 'insertRow' || hover.kind === 'insertColumn') {
        setHoverSpot(null);
        run(async () => (await engine.command(id, 'table.insertAt', { page, x, y })).state, false);
        return;
      }
      if (e.detail === 2 && hover.kind === 'column') {
        // Double click on a column border: the column fits its contents.
        setTableDrag(null);
        run(async () => (await engine.command(id, 'table.fitColumn', { page, x, y })).state);
        return;
      }
      if (hover.kind === 'selectColumn' || hover.kind === 'selectRow' || hover.kind === 'selectTable') {
        run(async () => (await engine.command(id, 'table.selectAt', { page, x, y })).state, false);
      }
      startDragGuides(page);
      setTableDrag({ spot: hover, page, x, y, toX: x, toY: y, guides: [] });
      return;
    }
    const more = e.ctrlKey || e.metaKey;
    if (more && e.detail === 2) {
      // Ctrl and a double click: this word too.
      const at = { page, x, y };
      run(() => engine.addText(id, at, at, false, true), false);
      return;
    }
    if (e.detail === 2) {
      // Double click: the word, or into (and out of) the header and footer.
      run(() => engine.doubleClick(id, page, x, y), false);
      return;
    }
    if (e.detail === 3) {
      run(async () => {
        await engine.click(id, page, x, y, false);
        return (await engine.command(id, 'select.paragraph')).state;
      }, false);
      return;
    }
    // In the margins, away from the text, a drag draws a box that selects the objects in it.
    const g = readyGuides.current.doc === latest.current ? readyGuides.current.pages.get(page) : null;
    const story = latest.current.story;
    if (g && !readOnly && g.objects.length > 0 && story !== 'header' && story !== 'footer') {
      const { x: bx, y: by, width, height } = g.body;
      const outside = x < bx - BOX_MARGIN || x > bx + width + BOX_MARGIN || y < by - BOX_MARGIN || y > by + height + BOX_MARGIN;
      const onObject = g.objects.some((o) => x >= o.x - 3 && x <= o.x + o.width + 3 && y >= o.y - 3 && y <= o.y + o.height + 3);
      if (outside && !onObject) {
        setBoxDrag({ page, from: [x, y], to: [x, y], add: more || e.shiftKey });
        return;
      }
    }
    // Selected text is dragged to another place; a click on it only puts the cursor there.
    // Ctrl held from the start drags a copy, as in Word, and a Ctrl+click lets go of the piece.
    if (!readOnly && !e.shiftKey && !latest.current.object) {
      const onSelection = latest.current.selection.some(
        (r) => r.page === page && x >= r.x && x <= r.x + r.width && y >= r.y && y <= r.y + r.height,
      );
      if (onSelection) {
        setTextDrag({ from: { page, x, y }, startX: e.clientX, startY: e.clientY, moved: false, mark: null, letGo: more });
        return;
      }
    }
    if (more || (e.shiftKey && latest.current.object)) {
      // One more object, or one less; with Ctrl, one more piece of text.
      const extend = e.shiftKey;
      const at = { page, x, y };
      adding.current = null;
      dragging.current = true;
      run(async () => {
        const next = readOnly ? null : await engine.pickObject(id, page, x, y);
        if (next) {
          dragging.current = false;
          return next;
        }
        if (extend && !more) return engine.click(id, page, x, y, true);
        adding.current = at;
        return engine.addText(id, at, at, true);
      }, false);
      return;
    }
    adding.current = null;
    dragging.current = true;
    const press = { x: e.clientX, y: e.clientY };
    const extend = e.shiftKey;
    run(async () => {
      const next = await engine.click(id, page, x, y, extend);
      // The press took hold of a picture, shape or text box: dragging on moves it.
      const o = next.object;
      if (o && !extend && !readOnly && dragging.current && o.page === page && x >= o.x - 3 && x <= o.x + o.width + 3 && y >= o.y - 3 && y <= o.y + o.height + 3) {
        dragging.current = false;
        beginObjectDrag('move', o, press.x, press.y);
      }
      // A click on the part of a table row carried onto this page, where the cell's text is on
      // the page before: the cursor goes to that text, so bring it into view.
      if (next.cursor && next.cursor.page !== page) followCursor.current = true;
      return next;
    }, false);
  };

  const onPageMouseMove = (e: React.MouseEvent<HTMLElement>, page: number) => {
    const { x, y } = pointOnPage(e);
    if (tableDragRef.current || boxDragRef.current || textDragRef.current) return;
    if (!dragging.current || (e.buttons & 1) === 0) {
      if (e.buttons === 0 && !objectDragRef.current) {
        pointer.current = { page, x, y };
        askSpot(page, x, y);
        if (!readOnly) void showTools(page);
      }
      return;
    }
    // Drag to select; skip moves while the engine is still busy with the last one.
    if (pending.current > 0) return;
    const add = adding.current;
    run(() => (add ? engine.addText(id, add, { page, x, y }, false) : engine.click(id, page, x, y, true)), false);
  };

  // A drag on a table: a border follows the pointer and the table resizes when it is let go;
  // across the selection areas, every row or column on the way is selected.
  useEffect(() => {
    if (!tableDrag) return;
    const el = pageEl(tableDrag.page);
    /** The drag with the pointer at `e`, snapped. */
    const at = (e: MouseEvent): TableDrag | null => {
      const d = tableDragRef.current;
      const box = el?.getBoundingClientRect();
      if (!d || !box) return null;
      const [toX, toY] = [(e.clientX - box.left) / pxPerPt, (e.clientY - box.top) / pxPerPt];
      const free = { ...d, toX, toY, guides: [] };
      const g = dragGuides.current.get(d.page) ?? null;
      const border = borderOf(g, d.spot);
      if (!g || !border || !snapRef.current || e.altKey) return free;
      const { table, line } = border;
      const [x, y] = [d.spot.x0 + toX - d.x, d.spot.y0 + toY - d.y];
      if (d.spot.kind === 'column' || d.spot.kind === 'corner') {
        const lines = d.spot.kind === 'corner' ? objectTargets(g, [], table, false).x : columnTargets(g, table, line, e.shiftKey);
        const s = snapLine(x, lines, reach);
        const guides = s.lines.map((l): GuideLine => ({ axis: 'x', at: s.at, from: Math.min(l.from, table.top), to: Math.max(l.to, table.bottom) }));
        return { ...free, toX: d.x + s.at - d.spot.x0, guides: guides.slice(0, 1).map((q) => ({ ...q, from: Math.min(...guides.map((k) => k.from)), to: Math.max(...guides.map((k) => k.to)) })) };
      }
      if (d.spot.kind === 'row') {
        const s = snapLine(y, rowTargets(table, line), reach);
        return { ...free, toY: d.y + s.at - d.spot.y0, guides: s.lines.slice(0, 1).map((l) => ({ axis: 'y', ...l, at: s.at })) };
      }
      if (d.spot.kind === 'moveTable') {
        const s = snapMove([x, y, table.right - table.left, table.bottom - table.top], objectTargets(g, [], table), reach);
        return { ...free, toX: d.x + s.rect[0] - d.spot.x0, toY: d.y + s.rect[1] - d.spot.y0, guides: s.guides };
      }
      return free;
    };
    const move = (e: MouseEvent) => {
      const d = at(e);
      if (!d) return;
      setTableDrag(d);
      if (d.spot.kind.startsWith('select') && d.spot.kind !== 'selectTable' && pending.current === 0) {
        run(async () => (await engine.command(id, 'table.selectAt', { page: d.page, x: d.x, y: d.y, toX: d.toX, toY: d.toY })).state, false);
      }
    };
    const up = (e: MouseEvent) => {
      const d = at(e);
      setTableDrag(null);
      setHoverSpot(null);
      if (!d) return;
      const { page, x, y, toX, toY } = d;
      const moved = Math.abs(toX - x) >= 0.5 || Math.abs(toY - y) >= 0.5;
      if (d.spot.kind === 'moveTable') {
        // A drag moves the table; a click selects it.
        run(async () => (await engine.command(id, moved ? 'table.moveDrag' : 'table.selectAt', moved ? { page, x, y, toX, toY } : { page, x, y })).state, false);
      } else if (moved && (d.spot.kind === 'column' || d.spot.kind === 'row' || d.spot.kind === 'corner')) {
        run(async () => (await engine.command(id, 'table.resizeDrag', { page, x, y, toX, toY, shift: e.shiftKey, ctrl: e.ctrlKey })).state);
      }
    };
    const key = (e: KeyboardEvent) => {
      if (e.key !== 'Escape') return;
      e.preventDefault();
      e.stopPropagation();
      setTableDrag(null);
    };
    window.addEventListener('mousemove', move);
    window.addEventListener('mouseup', up);
    window.addEventListener('keydown', key, true);
    return () => {
      window.removeEventListener('mousemove', move);
      window.removeEventListener('mouseup', up);
      window.removeEventListener('keydown', key, true);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [tableDrag !== null, id, pxPerPt, run]);

  useEffect(() => {
    const stop = () => {
      const was = dragging.current;
      dragging.current = false;
      // Format Painter: the formatting goes onto what was just selected (or the word clicked).
      if (was && latest.current.painter) run(async () => (await engine.command(id, 'edit.pasteFormat')).state, false);
    };
    window.addEventListener('mouseup', stop);
    return () => window.removeEventListener('mouseup', stop);
  }, [id, run]);

  const cursor = doc.cursor;

  // Dragging a selected picture, shape or text box to move it, or one of its handles to resize it.
  const [objectDrag, setObjectDrag] = useState<ObjectDrag | null>(null);
  const objectDragRef = useRef<ObjectDrag | null>(null);
  objectDragRef.current = objectDrag;

  const beginObjectDrag = (kind: ObjectDrag['kind'], frame: Mark, startX: number, startY: number, group: Mark[] | null = null) => {
    startDragGuides(frame.page);
    setTools(null);
    setObjectDrag({ kind, frame, startX, startY, page: frame.page, rect: markRect(frame), guides: [], ghost: null, group, ghosts: [], moved: false });
  };

  /** A press on one of several selected objects: they all move; Shift or Ctrl lets go of it. */
  const startGroupDrag = (e: React.MouseEvent, m: Mark) => {
    if (e.button !== 0) return;
    e.preventDefault();
    e.stopPropagation();
    focus();
    if (e.shiftKey || e.ctrlKey || e.metaKey) {
      const box = pageEl(m.page)?.getBoundingClientRect();
      if (!box) return;
      const [x, y] = [(e.clientX - box.left) / pxPerPt, (e.clientY - box.top) / pxPerPt];
      run(async () => (await engine.pickObject(id, m.page, x, y)) ?? engine.pickObject(id, m.page, m.x, m.y), false);
      return;
    }
    const group = latest.current.objects;
    const here = group.filter((o) => o.page === m.page).map(markRect);
    beginObjectDrag('move', markOf(m.page, around(here)), e.clientX, e.clientY, group);
  };

  const startObjectDrag = (e: React.MouseEvent, kind: ObjectDrag['kind'], frame: Mark, selected: boolean) => {
    if (e.button !== 0) return;
    e.preventDefault();
    e.stopPropagation();
    focus();
    if (!selected) {
      // The cursor is in the text box: a press on its border selects the box itself.
      const box = pageEl(frame.page)?.getBoundingClientRect();
      if (!box) return;
      const clamp = (v: number, from: number, size: number) => Math.min(Math.max(v, from), from + size);
      const x = clamp((e.clientX - box.left) / pxPerPt, frame.x, frame.width);
      const y = clamp((e.clientY - box.top) / pxPerPt, frame.y, frame.height);
      run(() => engine.click(id, frame.page, x, y, false), false);
    }
    beginObjectDrag(kind, frame, e.clientX, e.clientY);
  };

  /** What is drawn on the page in `m`, as a picture. */
  const pictureOf = (m: Mark): string | null => {
    const canvas = canvases.current[m.page];
    const width = latest.current.pages[m.page]?.width;
    if (!canvas || !canvas.width || !width) return null;
    const k = canvas.width / width;
    const copy = document.createElement('canvas');
    copy.width = Math.max(1, Math.round(m.width * k));
    copy.height = Math.max(1, Math.round(m.height * k));
    copy.getContext('2d')?.drawImage(canvas, m.x * k, m.y * k, m.width * k, m.height * k, 0, 0, copy.width, copy.height);
    try {
      return copy.toDataURL();
    } catch {
      return null;
    }
  };

  useEffect(() => {
    if (!objectDrag) return;
    const kindOf = latest.current.objectKind;
    const at = (e: MouseEvent): ObjectDrag | null => {
      const d = objectDragRef.current;
      if (!d) return null;
      const moved = d.moved || Math.hypot(e.clientX - d.startX, e.clientY - d.startY) >= DRAG_START;
      if (!moved) return d;
      // Resizing a text box doesn't stretch its letters, so there is no picture to show.
      const pictured = d.kind === 'move' || (latest.current.objectKind ?? kindOf) === 'picture';
      const ghost = d.moved ? d.ghost : pictured && !d.group ? pictureOf(d.frame) : null;
      const ghosts = d.moved || !d.group ? d.ghosts : d.group.map(pictureOf);
      const [dx, dy] = [(e.clientX - d.startX) / pxPerPt, (e.clientY - d.startY) / pxPerPt];
      const [x, y, w, h] = markRect(d.frame);
      const snapping = snapRef.current && !e.altKey;
      if (d.kind !== 'move') {
        // A picture keeps its proportions; Shift does it for the others (and frees a picture).
        const keep = d.kind.length === 2 && ((latest.current.objectKind ?? kindOf) === 'picture') !== e.shiftKey;
        const g = dragGuides.current.get(d.frame.page);
        const s =
          snapping && g
            ? snapResize([x, y, w, h], d.kind, dx, dy, keep, objectTargets(g, [[x, y, w, h]]), reach)
            : { rect: resizeRect([x, y, w, h], d.kind, dx, dy, keep), guides: [] };
        return { ...d, ...s, ghost, moved };
      }
      // Over another page, it goes there.
      const over = document.elementsFromPoint(e.clientX, e.clientY).find((el) => (el as HTMLElement).dataset?.page !== undefined) as HTMLElement | undefined;
      const page = over ? Number(over.dataset.page) : d.page;
      const [from, to] = [pageEl(d.frame.page)?.getBoundingClientRect(), pageEl(page)?.getBoundingClientRect()];
      if (!from || !to) return null;
      loadDragGuides(page);
      const rect: Rect = [x + dx + (from.left - to.left) / pxPerPt, y + dy + (from.top - to.top) / pxPerPt, w, h];
      const g = dragGuides.current.get(page);
      const s = snapping && g ? snapMove(rect, objectTargets(g, page === d.frame.page ? (d.group ?? [d.frame]).map(markRect) : []), reach) : { rect, guides: [] };
      return { ...d, ...s, page, ghost, ghosts, moved };
    };
    const move = (e: MouseEvent) => {
      // The button went up where the page couldn't see it, or (a quick tap) isn't reported yet.
      if ((e.buttons & 1) === 0) return objectDragRef.current?.moved ? setObjectDrag(null) : up(e);
      const d = at(e);
      if (d) setObjectDrag(d);
    };
    const up = (e: MouseEvent) => {
      const d = at(e);
      objectDragRef.current = null;
      setObjectDrag(null);
      if (!d) return;
      const [x, y, width, height] = d.rect;
      if (d.group) {
        if (!d.moved) {
          // A click on one of them selects it alone.
          const at = placeOf(e);
          if (at) run(() => engine.click(id, at.page, at.x, at.y, false), false);
          return;
        }
        const last = latest.current.pages.length - 1;
        const pageOf = (p: number) => Math.min(last, Math.max(0, p + d.page - d.frame.page));
        void placeObjects(d.group, d.group.map((m) => ({ page: pageOf(m.page), x: m.x + x - d.frame.x, y: m.y + y - d.frame.y })));
        return;
      }
      if (!d.moved) return;
      run(async () => {
        const o = latest.current;
        if (!sameMark(o.object, d.frame)) return null;
        const params: Record<string, number> = d.kind === 'move' ? { page: d.page, x, y } : { width, height };
        // Resized from its left or top, a floating object's opposite side stays where it is.
        if (d.kind !== 'move' && o.objectFloating && /[nw]/.test(d.kind)) Object.assign(params, { page: d.page, x, y });
        return (await engine.command(id, 'arrange.bounds', params)).state;
      }, false);
    };
    const key = (e: KeyboardEvent) => {
      if (e.key !== 'Escape') return;
      e.preventDefault();
      e.stopPropagation();
      setObjectDrag(null);
    };
    window.addEventListener('mousemove', move);
    window.addEventListener('mouseup', up);
    window.addEventListener('keydown', key, true);
    return () => {
      window.removeEventListener('mousemove', move);
      window.removeEventListener('mouseup', up);
      window.removeEventListener('keydown', key, true);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [objectDrag !== null, id, pxPerPt, run]);

  /** The frame to draw: the selected object's, or the text box's the cursor is typing in. */
  const framed = doc.objects.length > 1 ? null : (doc.object ?? doc.textBox);
  const group = readOnly ? [] : doc.objects;
  /** The selection is a found match: its highlight shows it. */
  const foundSelected = findMarks?.some((m) => m.current) ?? false;
  /** What a dragged table border or handle does to its table, for drawing it. */
  const dragBorder = tableDrag ? borderOf(dragGuides.current.get(tableDrag.page) ?? null, tableDrag.spot) : null;

  // The page in the top third of the window is the current one, for the status bar.
  const reportPage = useCallback(() => {
    const root = scroller.current;
    if (!root) return;
    savedScroll.set(id, { top: root.scrollTop, left: root.scrollLeft });
    const line = root.scrollTop + root.clientHeight / 3;
    const pages = root.querySelectorAll<HTMLElement>('[data-page]');
    let current = 0;
    pages.forEach((el, i) => {
      if (el.offsetTop <= line) current = i;
    });
    onCurrentPage(current);
  }, [id, onCurrentPage]);

  // Coming back to a tab puts the view where it was left.
  useLayoutEffect(() => {
    const root = scroller.current;
    const saved = savedScroll.get(id);
    if (root && saved) {
      root.scrollTop = saved.top;
      root.scrollLeft = saved.left;
    }
    // Only when the view first shows this document.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [id]);

  useEffect(() => {
    reportPage();
  }, [doc.pages.length, zoom, reportPage]);

  return (
    <div
      ref={scroller}
      onScroll={reportPage}
      className="relative flex-1 overflow-auto bg-desk outline-none"
      onMouseDown={(e) => {
        // Clicking the grey area keeps the keyboard in the document; a drag from it draws a box
        // around objects.
        if (e.target === e.currentTarget || e.target === column.current) {
          // (A press on the scroll bar scrolls.)
          const el = e.currentTarget;
          const r = el.getBoundingClientRect();
          if (e.clientX - r.left >= el.clientWidth || e.clientY - r.top >= el.clientHeight) return;
          e.preventDefault();
          focus();
          const at = placeOf(e);
          const story = latest.current.story;
          if (e.button === 0 && at && !readOnly && story !== 'header' && story !== 'footer') {
            setBoxDrag({ page: at.page, from: [at.x, at.y], to: [at.x, at.y], add: true });
          }
        }
      }}
    >
      <div ref={column} className="relative flex min-w-fit flex-col items-center gap-6 px-6 py-6">
        {doc.pages.map((page, i) => (
          <div
            key={i}
            data-page={i}
            className="paper paper-page relative shrink-0 bg-surface shadow-[0_1px_3px_rgba(8,59,105,0.18),0_4px_14px_rgba(8,59,105,0.08)]"
            style={{
              width: page.width * pxPerPt,
              height: page.height * pxPerPt,
              cursor: (() => {
                const spot = tableDrag?.page === i ? tableDrag.spot : hoverSpot?.page === i && !readOnly ? hoverSpot.spot : null;
                if (spot) return TABLE_CURSORS[spot.kind];
                return textDrag?.moved ? 'grabbing' : boxDrag ? 'crosshair' : 'text';
              })(),
            }}
            onMouseDown={(e) => onPageMouseDown(e, i)}
            onMouseMove={(e) => onPageMouseMove(e, i)}
            onMouseLeave={() => {
              pointer.current = null;
              setHoverSpot(null);
              setTools(null);
            }}
            onContextMenu={(e) => {
              e.preventDefault();
              // Wait for the click to reach the engine, so the menu sees the new cursor.
              const { clientX, clientY } = e;
              void enqueue(async () => undefined).then(() => onContextMenu(clientX, clientY));
            }}
          >
            <canvas
              ref={(el) => {
                // A new canvas is blank: it needs the whole page.
                // (React also calls this around every update, with null first: that is no new canvas.)
                if (!el || canvases.current[i] === el) return;
                drawn.current.delete(i);
                canvases.current[i] = el;
              }}
              className="pointer-events-none block h-full w-full"
            />
            {findMarks && <FindMarks marks={findMarks.filter((m) => m.page === i)} pxPerPt={pxPerPt} />}
            {doc.selection
              .filter((r) => r.page === i)
              .map((r, j) => (
                <div
                  key={flash > 0 ? `f${flash}-${j}` : j}
                  data-sel-mark=""
                  className={`pointer-events-none absolute ${foundSelected ? '' : 'bg-[#6C9FCB]/35'} ${flash > 0 ? 'lithora-flash' : ''}`}
                  // A found match comes into view with some of the text around it.
                  style={{ left: r.x * pxPerPt, top: r.y * pxPerPt, width: r.width * pxPerPt, height: r.height * pxPerPt, scrollMargin: findMarks ? 96 : undefined }}
                />
              ))}
            {tableDrag?.page === i && (tableDrag.spot.kind === 'column' || tableDrag.spot.kind === 'row') && (
              // The border's new place while it is dragged.
              <div
                className="pointer-events-none absolute border-brand"
                style={
                  tableDrag.spot.kind === 'column'
                    ? { left: (tableDrag.spot.x0 + tableDrag.toX - tableDrag.x) * pxPerPt, top: tableDrag.spot.y0 * pxPerPt, height: (tableDrag.spot.y1 - tableDrag.spot.y0) * pxPerPt, borderLeftWidth: 1, borderStyle: 'dashed' }
                    : { top: (tableDrag.spot.y0 + tableDrag.toY - tableDrag.y) * pxPerPt, left: tableDrag.spot.x0 * pxPerPt, width: (tableDrag.spot.x1 - tableDrag.spot.x0) * pxPerPt, borderTopWidth: 1, borderStyle: 'dashed' }
                }
              />
            )}
            {tableDrag?.page === i && dragBorder && (
              <>
                {tableDrag.spot.kind === 'column' && (
                  <ColumnWidths table={dragBorder.table} line={dragBorder.line} at={tableDrag.spot.x0 + tableDrag.toX - tableDrag.x} pxPerPt={pxPerPt} unit={unit} t={t} />
                )}
                {tableDrag.spot.kind === 'row' && (
                  <Pill x={dragBorder.table.left * pxPerPt - 32} y={(tableDrag.spot.y0 + tableDrag.toY - tableDrag.y) * pxPerPt - 8} strong={tableDrag.guides.length > 0}>
                    {tableDrag.guides.length > 0 ? '= ' : ''}
                    {lengthText(Math.max(0, tableDrag.spot.y0 + tableDrag.toY - tableDrag.y - dragBorder.table.rows[dragBorder.line - 1]), unit, t)}
                  </Pill>
                )}
                {(tableDrag.spot.kind === 'corner' || tableDrag.spot.kind === 'moveTable') && (
                  // Where the table goes, or how big it gets.
                  <div
                    className="pointer-events-none absolute z-10 border border-dashed border-brand bg-[#6C9FCB]/10"
                    style={(() => {
                      const { left, top, right, bottom } = dragBorder.table;
                      const [dx, dy] = [tableDrag.toX - tableDrag.x, tableDrag.toY - tableDrag.y];
                      const by = tableDrag.spot.kind === 'corner' ? [0, 0, dx, dy] : [dx, dy, 0, 0];
                      return {
                        left: (left + by[0]) * pxPerPt,
                        top: (top + by[1]) * pxPerPt,
                        width: Math.max(8, (right - left + by[2]) * pxPerPt),
                        height: Math.max(8, (bottom - top + by[3]) * pxPerPt),
                      };
                    })()}
                  />
                )}
                <GuideLines guides={tableDrag.guides} pxPerPt={pxPerPt} />
              </>
            )}
            {tools?.page === i && !tableDrag && !objectDrag && !readOnly && (
              <TableTools
                table={tools.table}
                pxPerPt={pxPerPt}
                t={t}
                onAdd={([x, y]) => {
                  focus();
                  run(async () => (await engine.command(id, 'table.insertAt', { page: i, x, y })).state, false);
                }}
              />
            )}
            {hoverSpot?.page === i && !tableDrag && !objectDrag && !readOnly && (hoverSpot.spot.kind === 'insertRow' || hoverSpot.spot.kind === 'insertColumn') && (
              <InsertMark spot={hoverSpot.spot} pxPerPt={pxPerPt} />
            )}
            {group.length > 1 && (
              <ObjectFrames
                rects={group.filter((m) => m.page + (objectDrag ? objectDrag.page - objectDrag.frame.page : 0) === i).map(markRect)}
                by={objectDrag ? [objectDrag.rect[0] - objectDrag.frame.x, objectDrag.rect[1] - objectDrag.frame.y] : [0, 0]}
                ghosts={objectDrag ? group.map((m, j) => ({ m, g: objectDrag.ghosts[j] ?? null })).filter(({ m }) => m.page + objectDrag.page - objectDrag.frame.page === i).map(({ g }) => g) : []}
                pxPerPt={pxPerPt}
                onStart={(e, j) => startGroupDrag(e, group.filter((m) => m.page === i)[j])}
              />
            )}
            {boxDrag?.page === i && <PickBox rect={between(...boxDrag.from, ...boxDrag.to)} pxPerPt={pxPerPt} />}
            {textDrag?.moved && textDrag.mark?.page === i && (
              // Where the dragged text would go.
              <div
                data-drop-mark=""
                className="pointer-events-none absolute z-40 w-[2px] bg-[#E0458B]"
                style={{ left: textDrag.mark.x * pxPerPt - 1, top: textDrag.mark.y * pxPerPt, height: Math.max(textDrag.mark.height * pxPerPt, 12) }}
              />
            )}
            {framed && !readOnly && (objectDrag ? objectDrag.page : framed.page) === i && (
              <ObjectFrame
                rect={objectDrag ? objectDrag.rect : markRect(framed)}
                pxPerPt={pxPerPt}
                textBox={!doc.object || doc.objectKind === 'textBox'}
                corners={doc.objectKind === 'picture'}
                editing={!doc.object && !objectDrag}
                ghost={objectDrag?.ghost}
                dragging={objectDrag?.moved ?? false}
                onStart={(e, kind) => startObjectDrag(e, kind, framed, doc.object !== null)}
              />
            )}
            {objectDrag?.page === i && objectDrag.moved && (
              <>
                <GuideLines guides={objectDrag.guides} pxPerPt={pxPerPt} />
                {objectDrag.kind !== 'move' && (
                  <Pill x={(objectDrag.rect[0] + objectDrag.rect[2] / 2) * pxPerPt} y={(objectDrag.rect[1] + objectDrag.rect[3]) * pxPerPt + 10}>
                    {lengthText(objectDrag.rect[2], unit, t)} × {lengthText(objectDrag.rect[3], unit, t)}
                  </Pill>
                )}
              </>
            )}
            {cursor?.page === i && (
              <div
                ref={cursorEl}
                className="lithora-caret pointer-events-none absolute w-[2px] bg-action"
                style={{
                  left: cursor.x * pxPerPt,
                  top: cursor.y * pxPerPt,
                  height: Math.max(cursor.height * pxPerPt, 12),
                }}
              />
            )}
          </div>
        ))}
        {/* The keyboard goes into this text box, kept at the cursor so input method windows open there. */}
        <textarea
          ref={input}
          aria-label="Document text"
          autoCapitalize="off"
          autoComplete="off"
          autoCorrect="off"
          spellCheck={false}
          className="pointer-events-none absolute left-0 top-0 h-4 w-px resize-none overflow-hidden border-0 bg-transparent p-0 opacity-0 outline-none"
          onKeyDown={onKeyDown}
          onInput={onInput}
          onPaste={onPaste}
          onCompositionStart={() => (composing.current = true)}
          onCompositionEnd={(e) => {
            composing.current = false;
            e.currentTarget.value = '';
            if (!readOnly) typeText(e.data);
          }}
        />
      </div>
    </div>
  );
});
