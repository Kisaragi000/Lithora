/**
 * What the page view draws over a page while it is worked on with the mouse: the guides a
 * dragged object lines up with, a selected object's frame, and a table's tools (the "+" strips
 * along its right and bottom edges, the "+" between rows and columns, the move handle, and the
 * column widths while a border is dragged). Positions are in points.
 */
import React from 'react';
import { Move, Plus } from 'lucide-react';
import type { TableGuide, TableSpot } from './engine';
import type { GuideLine, Handle, Rect } from './snap';
import type { Strings } from './strings';

/** Guides are pink: nothing else on the page or in Lithora's blues looks like them. */
const GUIDE = '#E0458B';

export type LengthUnit = 'in' | 'cm';

/** "1.25 in" or "3.2 cm". */
export function lengthText(pt: number, unit: LengthUnit, t: Strings): string {
  const v = unit === 'in' ? pt / 72 : (pt / 72) * 2.54;
  return `${(Math.round(v * 100) / 100).toFixed(unit === 'in' ? 2 : 1)} ${unit === 'in' ? t.unitIn : t.unitCm}`;
}

export function GuideLines({ guides, pxPerPt }: { guides: GuideLine[]; pxPerPt: number }) {
  return (
    <>
      {guides.map((g) => (
        <div
          key={`${g.axis}${g.at.toFixed(1)}`}
          data-guide={g.axis}
          className="pointer-events-none absolute z-20"
          style={
            g.axis === 'x'
              ? { left: Math.round(g.at * pxPerPt), top: g.from * pxPerPt, width: 1, height: (g.to - g.from) * pxPerPt, background: GUIDE }
              : { top: Math.round(g.at * pxPerPt), left: g.from * pxPerPt, height: 1, width: (g.to - g.from) * pxPerPt, background: GUIDE }
          }
        />
      ))}
    </>
  );
}

/** A small label: a size, or a column's width. */
export function Pill({ x, y, strong, children }: { x: number; y: number; strong?: boolean; children: React.ReactNode }) {
  return (
    <div
      className="pointer-events-none absolute z-30 -translate-x-1/2 whitespace-nowrap rounded px-1.5 py-0.5 text-[11px] font-medium leading-none text-white shadow"
      style={{ left: x, top: y, background: strong ? GUIDE : '#083B69' }}
    >
      {children}
    </div>
  );
}

const HANDLES: [Handle, number, number, string][] = [
  ['nw', 0, 0, 'nwse-resize'],
  ['n', 0.5, 0, 'ns-resize'],
  ['ne', 1, 0, 'nesw-resize'],
  ['e', 1, 0.5, 'ew-resize'],
  ['se', 1, 1, 'nwse-resize'],
  ['s', 0.5, 1, 'ns-resize'],
  ['sw', 0, 1, 'nesw-resize'],
  ['w', 0, 0.5, 'ew-resize'],
];

/** How far (points) either side of a text box's border a press grabs it, as the engine's. */
const RING = 3;

/**
 * The frame and handles around a selected object. A picture or shape is dragged from anywhere
 * on it; a text box by its border, so that a click inside goes into its text.
 */
export function ObjectFrame({
  rect,
  pxPerPt,
  textBox,
  corners,
  editing,
  ghost,
  dragging,
  onStart,
}: {
  rect: Rect;
  pxPerPt: number;
  textBox: boolean;
  /** Corner handles only (a picture keeps its proportions). */
  corners: boolean;
  /** The cursor is typing in this text box: a lighter frame. */
  editing?: boolean;
  /** A picture of what is dragged. */
  ghost?: string | null;
  dragging: boolean;
  onStart(e: React.MouseEvent, kind: 'move' | Handle): void;
}) {
  const [x, y, w, h] = rect.map((v) => v * pxPerPt);
  const ring = RING * pxPerPt;
  const side = (style: React.CSSProperties) => (
    <div className="pointer-events-auto absolute cursor-move" style={style} onMouseDown={(e) => onStart(e, 'move')} />
  );
  return (
    <div
      data-object-frame=""
      className={`absolute z-10 border outline outline-1 outline-white/70 ${editing ? 'border-dashed border-[#6C9FCB]' : 'border-[#376FA3]'} ${
        textBox ? 'pointer-events-none' : 'cursor-move'
      }`}
      style={{ left: x, top: y, width: w, height: h, background: dragging && !ghost ? 'rgba(108,159,203,0.12)' : undefined }}
      onMouseDown={textBox ? undefined : (e) => onStart(e, 'move')}
    >
      {ghost && <img alt="" src={ghost} draggable={false} className="pointer-events-none absolute inset-0 h-full w-full opacity-75" />}
      {textBox && (
        <>
          {side({ left: -ring, right: -ring, top: -ring, height: ring * 2 })}
          {side({ left: -ring, right: -ring, bottom: -ring, height: ring * 2 })}
          {side({ top: -ring, bottom: -ring, left: -ring, width: ring * 2 })}
          {side({ top: -ring, bottom: -ring, right: -ring, width: ring * 2 })}
        </>
      )}
      {HANDLES.filter(([k]) => !corners || k.length === 2).map(([k, fx, fy, cursor]) => (
        <div
          key={k}
          data-handle={k}
          onMouseDown={(e) => onStart(e, k)}
          className="pointer-events-auto absolute h-2.5 w-2.5 rounded-full border border-white bg-[#376FA3] shadow"
          style={{ left: `calc(${fx * 100}% - 5px)`, top: `calc(${fy * 100}% - 5px)`, cursor }}
        />
      ))}
    </div>
  );
}

/** The frames of several objects selected together (moved by `by` while they are dragged). */
export function ObjectFrames({
  rects,
  by,
  ghosts,
  pxPerPt,
  onStart,
}: {
  rects: Rect[];
  by: [number, number];
  ghosts: (string | null)[];
  pxPerPt: number;
  onStart(e: React.MouseEvent, index: number): void;
}) {
  return (
    <>
      {rects.map((r, i) => (
        <div
          key={i}
          data-object-frame=""
          // (Not around a line of text: it would cover the letters' edges.)
          className={`absolute z-10 cursor-move border border-[#376FA3] bg-[#6C9FCB]/10 ${r[3] * pxPerPt > 28 ? 'outline outline-1 outline-white/70' : ''}`}
          style={{ left: (r[0] + by[0]) * pxPerPt, top: (r[1] + by[1]) * pxPerPt, width: r[2] * pxPerPt, height: r[3] * pxPerPt }}
          onMouseDown={(e) => onStart(e, i)}
        >
          {ghosts[i] && <img alt="" src={ghosts[i] ?? ''} draggable={false} className="pointer-events-none absolute inset-0 h-full w-full opacity-75" />}
        </div>
      ))}
    </>
  );
}

/** The box dragged around things to select them. */
export function PickBox({ rect, pxPerPt }: { rect: Rect; pxPerPt: number }) {
  return (
    <div
      data-pick-box=""
      className="pointer-events-none absolute z-40 border border-[#376FA3] bg-[#6C9FCB]/20"
      style={{ left: rect[0] * pxPerPt, top: rect[1] * pxPerPt, width: rect[2] * pxPerPt, height: rect[3] * pxPerPt }}
    />
  );
}

/** Where the "+" strips start past the table's edge (its border can still be grabbed there), and how thick they are, in pixels. */
export const STRIP_GAP = 7;
export const STRIP = 16;

/**
 * The tools of the table under the pointer. The move handle and the resize corner are only
 * drawn here: the engine says when the pointer is on them. The strips are buttons.
 */
export function TableTools({
  table,
  pxPerPt,
  t,
  onAdd,
}: {
  table: TableGuide;
  pxPerPt: number;
  t: Strings;
  onAdd(at: [number, number]): void;
}) {
  const left = table.left * pxPerPt;
  const right = table.right * pxPerPt;
  const top = table.top * pxPerPt;
  const bottom = table.bottom * pxPerPt;
  // The "+" is in the middle, and in a table longer than the window it stays in view.
  const strip = (label: string, at: [number, number], style: React.CSSProperties, sticky: React.CSSProperties) => (
    <button
      type="button"
      title={label}
      aria-label={label}
      tabIndex={-1}
      className="absolute z-20 flex cursor-pointer items-center justify-center rounded-[5px] bg-[#6C9FCB]/20 text-[#376FA3] transition-colors hover:bg-[#6C9FCB]/50 hover:text-[#083B69]"
      style={style}
      onMouseDown={(e) => {
        e.preventDefault();
        e.stopPropagation();
        if (e.button === 0) onAdd(at);
      }}
    >
      <Plus className="sticky h-3.5 w-3.5 shrink-0" style={sticky} strokeWidth={2.25} />
    </button>
  );
  return (
    <>
      {table.movable && table.startsHere && (
        <div
          className="pointer-events-none absolute z-20 flex items-center justify-center rounded-[3px] border border-[#6C9FCB] bg-white text-[#376FA3] shadow-sm"
          style={{ left: left - 10 * pxPerPt, top: top - 10 * pxPerPt, width: 8 * pxPerPt, height: 8 * pxPerPt }}
        >
          <Move className="h-full w-full p-px" />
        </div>
      )}
      {table.addColumn &&
        strip(t.addColumn, table.addColumn, { left: right + STRIP_GAP, top, width: STRIP, height: bottom - top }, { top: 8, bottom: 8 })}
      {table.addRow &&
        strip(t.addRow, table.addRow, { left, top: bottom + STRIP_GAP, height: STRIP, width: right - left }, { left: 8, right: 8 })}
      {table.addRow && (
        // The resize corner.
        <div
          className="pointer-events-none absolute z-20 rounded-[2px] border border-[#6C9FCB] bg-white"
          style={{ left: right + pxPerPt, top: bottom + pxPerPt, width: 6 * pxPerPt, height: 6 * pxPerPt }}
        />
      )}
    </>
  );
}

/** The "+" between two rows or columns, and the border the new one goes at. */
export function InsertMark({ spot, pxPerPt }: { spot: TableSpot; pxPerPt: number }) {
  if (spot.cx === undefined || spot.cy === undefined) return null;
  const across = spot.kind === 'insertRow';
  return (
    <>
      <div
        className="pointer-events-none absolute z-20 bg-[#376FA3]"
        style={
          across
            ? { left: spot.x0 * pxPerPt, top: spot.y0 * pxPerPt - 1, width: (spot.x1 - spot.x0) * pxPerPt, height: 2 }
            : { left: spot.x0 * pxPerPt - 1, top: spot.y0 * pxPerPt, height: (spot.y1 - spot.y0) * pxPerPt, width: 2 }
        }
      />
      <div
        className="pointer-events-none absolute z-20 flex h-4 w-4 -translate-x-1/2 -translate-y-1/2 items-center justify-center rounded-full bg-[#376FA3] text-white shadow"
        style={{ left: spot.cx * pxPerPt, top: spot.cy * pxPerPt }}
      >
        <Plus className="h-3 w-3" strokeWidth={2.75} />
      </div>
    </>
  );
}

/** The widths of the columns beside a dragged border, and of any other column now as wide. */
export function ColumnWidths({
  table,
  line,
  at,
  pxPerPt,
  unit,
  t,
}: {
  table: TableGuide;
  /** Which of the table's column borders is dragged, and where it is now. */
  line: number;
  at: number;
  pxPerPt: number;
  unit: LengthUnit;
  t: Strings;
}) {
  const cols = table.cols.map((c, i) => (i === line ? at : c));
  const widths = cols.slice(1).map((c, i) => c - cols[i]);
  const beside = [line - 1, line].filter((i) => i >= 0 && i < widths.length);
  const same = (i: number, j: number) => i !== j && Math.abs(widths[i] - widths[j]) < 0.3;
  return (
    <>
      {widths.map((w, i) => {
        const equal = beside.some((j) => same(i, j));
        if (!equal && !beside.includes(i)) return null;
        return (
          <Pill key={i} x={((cols[i] + cols[i + 1]) / 2) * pxPerPt} y={table.top * pxPerPt - 20} strong={equal}>
            {equal ? '= ' : ''}
            {lengthText(w, unit, t)}
          </Pill>
        );
      })}
    </>
  );
}

/** Every match of what the Find bar looks for, the selected one stronger. */
export function FindMarks({ marks, pxPerPt }: { marks: { x: number; y: number; width: number; height: number; current: boolean }[]; pxPerPt: number }) {
  return (
    <>
      {marks.map((m, i) => (
        <div
          key={i}
          data-find-mark={m.current ? 'current' : ''}
          className="pointer-events-none absolute rounded-[2px]"
          style={{
            left: m.x * pxPerPt - 1,
            top: m.y * pxPerPt,
            width: m.width * pxPerPt + 2,
            height: m.height * pxPerPt,
            // Light enough for the letters under it to stay black.
            background: m.current ? 'rgba(249,115,22,0.38)' : 'rgba(250,204,21,0.38)',
            boxShadow: m.current ? '0 0 0 1.5px rgba(234,88,12,0.9)' : undefined,
          }}
        />
      ))}
    </>
  );
}
