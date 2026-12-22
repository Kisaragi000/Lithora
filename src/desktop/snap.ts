/**
 * Snapping: while something is dragged, its edges and middle stick to lines worth lining up
 * with (margins, the middle of the page, other objects, table borders, lines of text), and a
 * guide shows what it lined up with. Everything is in points from the page's top-left corner.
 */

/** A rectangle: x, y, width, height. */
export type Rect = [number, number, number, number];

export type Handle = 'nw' | 'n' | 'ne' | 'e' | 'se' | 's' | 'sw' | 'w';

/** A line to snap to: where it is on one axis, and how far it runs along the other. */
export interface SnapLine {
  at: number;
  from: number;
  to: number;
}

/** `x`: vertical lines (at an x). `y`: horizontal lines (at a y). */
export interface SnapTargets {
  x: SnapLine[];
  y: SnapLine[];
}

/** A guide to draw: a vertical ('x') or horizontal ('y') line. */
export interface GuideLine extends SnapLine {
  axis: 'x' | 'y';
}

/** How near a line has to be to pull, in screen pixels. */
export const SNAP_PIXELS = 6;

/** Lines this close (points) are the same line. */
const SAME = 0.3;

const SNAP_KEY = 'lithora_snap';

/** Whether dragged things snap (on unless turned off in Settings). */
export function storedSnap(): boolean {
  try {
    return localStorage.getItem(SNAP_KEY) !== 'off';
  } catch {
    return true;
  }
}

export function storeSnap(on: boolean) {
  try {
    localStorage.setItem(SNAP_KEY, on ? 'on' : 'off');
  } catch {
    /* storage unavailable */
  }
}

export const noTargets = (): SnapTargets => ({ x: [], y: [] });

/** Add a rectangle's edges, and its middle, to the lines to snap to. */
export function addRect(t: SnapTargets, [x, y, w, h]: Rect, middle = true) {
  for (const at of middle ? [x, x + w / 2, x + w] : [x, x + w]) t.x.push({ at, from: y, to: y + h });
  for (const at of middle ? [y, y + h / 2, y + h] : [y, y + h]) t.y.push({ at, from: x, to: x + w });
}

/** The smallest move that puts one of `edges` on one of `lines`, if one is within `reach`. */
export function nearestSnap(edges: number[], lines: SnapLine[], reach: number): number | null {
  let best: number | null = null;
  for (const e of edges) {
    for (const l of lines) {
      const by = l.at - e;
      if (Math.abs(by) <= reach && (best === null || Math.abs(by) < Math.abs(best))) best = by;
    }
  }
  return best;
}

/** The guides for a rectangle that has been snapped: every line one of its `edges` is now on. */
function guidesFor(axis: 'x' | 'y', edges: number[], lines: SnapLine[], span: [number, number]): GuideLine[] {
  const out: GuideLine[] = [];
  for (const l of lines) {
    if (!edges.some((e) => Math.abs(e - l.at) < SAME)) continue;
    const from = Math.min(l.from, span[0]);
    const to = Math.max(l.to, span[1]);
    const same = out.find((g) => Math.abs(g.at - l.at) < SAME);
    if (same) {
      same.from = Math.min(same.from, from);
      same.to = Math.max(same.to, to);
    } else out.push({ axis, at: l.at, from, to });
  }
  return out;
}

export interface Snapped {
  rect: Rect;
  guides: GuideLine[];
}

const thirds = (at: number, size: number) => [at, at + size / 2, at + size];

/** Where a rectangle dragged to `rect` goes. `yEdges`: what lines up vertically, if not its top, middle and bottom (a line of text's baseline). */
export function snapMove(rect: Rect, targets: SnapTargets, reach: number, yEdges?: (y: number) => number[]): Snapped {
  const [x, y, w, h] = rect;
  const ys = yEdges ?? ((top: number) => thirds(top, h));
  const dx = nearestSnap(thirds(x, w), targets.x, reach) ?? 0;
  const dy = nearestSnap(ys(y), targets.y, reach) ?? 0;
  const r: Rect = [x + dx, y + dy, w, h];
  return {
    rect: r,
    guides: [
      ...guidesFor('x', thirds(r[0], w), targets.x, [r[1], r[1] + h]),
      ...guidesFor('y', ys(r[1]), targets.y, [r[0], r[0] + w]),
    ],
  };
}

/** A frame's new rectangle when `handle` is dragged by (dx, dy) points. */
export function resizeRect(r: Rect, handle: Handle, dx: number, dy: number, keepAspect: boolean): Rect {
  let [x0, y0] = [r[0], r[1]];
  let [x1, y1] = [r[0] + r[2], r[1] + r[3]];
  if (handle.includes('w')) x0 += dx;
  if (handle.includes('e')) x1 += dx;
  if (handle.includes('n')) y0 += dy;
  if (handle.includes('s')) y1 += dy;
  const min = 4;
  if (x1 - x0 < min) handle.includes('w') ? (x0 = x1 - min) : (x1 = x0 + min);
  if (y1 - y0 < min) handle.includes('n') ? (y0 = y1 - min) : (y1 = y0 + min);
  if (keepAspect && handle.length === 2) {
    // Follow whichever way the pointer moved most, keeping the proportions.
    return scaled(r, handle, Math.max((x1 - x0) / r[2], (y1 - y0) / r[3]));
  }
  return [x0, y0, x1 - x0, y1 - y0];
}

/** `r` made `k` times its size, the corner opposite `handle` staying where it is. */
function scaled(r: Rect, handle: Handle, k: number): Rect {
  const w = r[2] * k;
  const h = r[3] * k;
  return [handle.includes('w') ? r[0] + r[2] - w : r[0], handle.includes('n') ? r[1] + r[3] - h : r[1], w, h];
}

/** As {@link resizeRect}, the dragged edges sticking to the lines near them. */
export function snapResize(
  rect: Rect,
  handle: Handle,
  dx: number,
  dy: number,
  keepAspect: boolean,
  targets: SnapTargets,
  reach: number,
): Snapped {
  let r = resizeRect(rect, handle, dx, dy, keepAspect);
  const xEdge = (q: Rect) => (handle.includes('w') ? [q[0]] : handle.includes('e') ? [q[0] + q[2]] : []);
  const yEdge = (q: Rect) => (handle.includes('n') ? [q[1]] : handle.includes('s') ? [q[1] + q[3]] : []);
  const sx = nearestSnap(xEdge(r), targets.x, reach);
  const sy = nearestSnap(yEdge(r), targets.y, reach);
  if (keepAspect && handle.length === 2) {
    // One edge can be put on a line; the other follows, to keep the proportions.
    if (sx !== null && (sy === null || Math.abs(sx) <= Math.abs(sy))) {
      r = scaled(rect, handle, (r[2] + (handle.includes('w') ? -sx : sx)) / rect[2]);
    } else if (sy !== null) {
      r = scaled(rect, handle, (r[3] + (handle.includes('n') ? -sy : sy)) / rect[3]);
    }
  } else {
    if (sx !== null) r = handle.includes('w') ? [r[0] + sx, r[1], r[2] - sx, r[3]] : [r[0], r[1], r[2] + sx, r[3]];
    if (sy !== null) r = handle.includes('n') ? [r[0], r[1] + sy, r[2], r[3] - sy] : [r[0], r[1], r[2], r[3] + sy];
  }
  return {
    rect: r,
    guides: [
      ...guidesFor('x', xEdge(r), targets.x, [r[1], r[1] + r[3]]),
      ...guidesFor('y', yEdge(r), targets.y, [r[0], r[0] + r[2]]),
    ],
  };
}

/** A border dragged along one axis to `at` (a table's column or row border). */
export function snapLine(at: number, lines: SnapLine[], reach: number): { at: number; lines: SnapLine[] } {
  const by = nearestSnap([at], lines, reach);
  if (by === null) return { at, lines: [] };
  const to = at + by;
  return { at: to, lines: lines.filter((l) => Math.abs(l.at - to) < SAME) };
}
