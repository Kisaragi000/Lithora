/**
 * Several things selected together: the box around them, and lining them up with each other.
 * Rectangles are in points.
 */
import type { MenuItem } from './ContextMenu';
import type { Rect } from './snap';
import type { Strings } from './strings';

export type Arrange = 'left' | 'center' | 'right' | 'top' | 'middle' | 'bottom' | 'across' | 'down';

/** The box around some rectangles. */
export function around(rects: Rect[]): Rect {
  const x0 = Math.min(...rects.map((r) => r[0]));
  const y0 = Math.min(...rects.map((r) => r[1]));
  const x1 = Math.max(...rects.map((r) => r[0] + r[2]));
  const y1 = Math.max(...rects.map((r) => r[1] + r[3]));
  return [x0, y0, x1 - x0, y1 - y0];
}

export const touches = (a: Rect, b: Rect) => a[0] <= b[0] + b[2] && a[0] + a[2] >= b[0] && a[1] <= b[1] + b[3] && a[1] + a[3] >= b[1];

/** The rectangle between two corners. */
export const between = (ax: number, ay: number, bx: number, by: number): Rect => [Math.min(ax, bx), Math.min(ay, by), Math.abs(ax - bx), Math.abs(ay - by)];

/** Where the rectangles go when lined up on a side of the box around them, or spread evenly inside it. */
export function arranged(rects: Rect[], how: Arrange): Rect[] {
  const [bx, by, bw, bh] = around(rects);
  if (how === 'across' || how === 'down') {
    const i = how === 'across' ? 0 : 1;
    const order = rects.map((_, n) => n).sort((a, b) => rects[a][i] + rects[a][i + 2] / 2 - (rects[b][i] + rects[b][i + 2] / 2));
    const gap = ((i === 0 ? bw : bh) - rects.reduce((sum, r) => sum + r[i + 2], 0)) / Math.max(1, rects.length - 1);
    const out = rects.map((r): Rect => [...r]);
    let at = i === 0 ? bx : by;
    for (const n of order) {
      out[n][i] = at;
      at += rects[n][i + 2] + gap;
    }
    return out;
  }
  return rects.map(([x, y, w, h]): Rect => {
    switch (how) {
      case 'left':
        return [bx, y, w, h];
      case 'center':
        return [bx + (bw - w) / 2, y, w, h];
      case 'right':
        return [bx + bw - w, y, w, h];
      case 'top':
        return [x, by, w, h];
      case 'middle':
        return [x, by + (bh - h) / 2, w, h];
      default:
        return [x, by + bh - h, w, h];
    }
  });
}

/** The right-click menu's lines for lining up `count` selected things. */
export function arrangeItems(t: Strings, count: number, arrange: (how: Arrange) => void): MenuItem[] {
  const item = (label: string, how: Arrange): MenuItem => ({ label, onClick: () => arrange(how) });
  const items = [
    item(t.arrangeLeft, 'left'),
    item(t.arrangeCenter, 'center'),
    item(t.arrangeRight, 'right'),
    item(t.arrangeTop, 'top'),
    item(t.arrangeMiddle, 'middle'),
    item(t.arrangeBottom, 'bottom'),
  ];
  if (count > 2) items.push(item(t.arrangeAcross, 'across'), item(t.arrangeDown, 'down'));
  return items;
}
