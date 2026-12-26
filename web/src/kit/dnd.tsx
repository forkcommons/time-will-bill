// Drag and drop for mouse, touch and keyboard: a sortable list and a board.
import { useRef, useState, type KeyboardEvent, type PointerEvent, type ReactNode } from "react";
import { t } from "./t.ts";

interface Drop {
  column: string;
  index: number;
}

/** Where in which list the pointer is. */
function dropAt(x: number, y: number, id: string): Drop | null {
  const list = document.elementFromPoint(x, y)?.closest<HTMLElement>("[data-drop]");
  if (!list) return null;
  const items = [...list.querySelectorAll<HTMLElement>(":scope > [data-item]")].filter((el) => el.dataset.item !== id);
  const index = items.findIndex((el) => {
    const box = el.getBoundingClientRect();
    return y < box.top + box.height / 2;
  });
  return { column: list.dataset.drop!, index: index < 0 ? items.length : index };
}

function useDrag(onDrop: (id: string, to: Drop) => void) {
  const [dragging, setDragging] = useState<string | null>(null);
  const target = useRef<Drop | null>(null);
  const [over, setOver] = useState<string | null>(null);
  const handle = (id: string) => ({
    onPointerDown: (e: PointerEvent<HTMLElement>) => {
      if (e.button !== 0) return;
      e.currentTarget.setPointerCapture(e.pointerId);
      setDragging(id);
      target.current = null;
    },
    onPointerMove: (e: PointerEvent) => {
      if (dragging !== id) return;
      target.current = dropAt(e.clientX, e.clientY, id);
      setOver(target.current?.column ?? null);
    },
    onPointerUp: () => {
      if (dragging === id && target.current) onDrop(id, target.current);
      setDragging(null);
      setOver(null);
    },
    onPointerCancel: () => {
      setDragging(null);
      setOver(null);
    },
  });
  return { dragging, over, handle };
}

function moveIn<T>(items: T[], from: number, to: number): T[] {
  const next = [...items];
  next.splice(to, 0, ...next.splice(from, 1));
  return next;
}

/** `onReorder` gets the ids in the new order. Arrow keys on the handle move an entry. */
export function SortableList<T>({ items, id, name, render, onReorder, label }: { items: T[]; id: (item: T) => string; name: (item: T) => string; render: (item: T) => ReactNode; onReorder: (ids: string[]) => void; label: string }) {
  const ids = items.map(id);
  const drag = useDrag((dragged, to) => onReorder(moveIn(ids, ids.indexOf(dragged), to.index)));
  const keys = (item: string) => (e: KeyboardEvent) => {
    const step = { ArrowUp: -1, ArrowDown: 1 }[e.key];
    const from = ids.indexOf(item);
    if (!step || from + step < 0 || from + step >= ids.length) return;
    e.preventDefault();
    onReorder(moveIn(ids, from, from + step));
  };
  return (
    <ul className="sortable" data-drop="list" aria-label={label}>
      {items.map((item) => (
        <li key={id(item)} data-item={id(item)} className={drag.dragging === id(item) ? "dragging" : undefined}>
          <button type="button" className="handle" aria-label={t("Move {name}: drag it, or use the arrow keys", { name: name(item) })} onKeyDown={keys(id(item))} {...drag.handle(id(item))}>⠿</button>
          <div className="grow">{render(item)}</div>
        </li>
      ))}
    </ul>
  );
}

export interface BoardColumn<T> {
  id: string;
  title: string;
  items: T[];
}

/** A board of columns. Left and right arrows on the handle move a card to the next column, up and down within it. */
export function Board<T>({ columns, id, name, render, onMove }: { columns: BoardColumn<T>[]; id: (item: T) => string; name: (item: T) => string; render: (item: T) => ReactNode; onMove: (item: string, column: string, index: number) => void }) {
  const drag = useDrag((item, to) => onMove(item, to.column, to.index));
  const keys = (item: string, c: number, i: number) => (e: KeyboardEvent) => {
    const rtl = document.documentElement.dir === "rtl" ? -1 : 1;
    const side = { ArrowLeft: -rtl, ArrowRight: rtl }[e.key];
    const step = { ArrowUp: -1, ArrowDown: 1 }[e.key];
    if (side && columns[c + side]) onMove(item, columns[c + side]!.id, Math.min(i, columns[c + side]!.items.length));
    else if (step && i + step >= 0 && i + step < columns[c]!.items.length) onMove(item, columns[c]!.id, i + step);
    else return;
    e.preventDefault();
  };
  return (
    <div className="board">
      {columns.map((column, c) => (
        <section key={column.id} className={drag.over === column.id ? "board-column over" : "board-column"} aria-label={column.title}>
          <h3>
            {column.title} <span className="muted" data-fmt="">{column.items.length}</span>
          </h3>
          <ul data-drop={column.id}>
            {column.items.map((item, i) => (
              <li key={id(item)} data-item={id(item)} className={drag.dragging === id(item) ? "dragging" : undefined}>
                <button type="button" className="handle" aria-label={t("Move {name}: drag it, or use the arrow keys", { name: name(item) })} onKeyDown={keys(id(item), c, i)} {...drag.handle(id(item))}>⠿</button>
                <div className="grow">{render(item)}</div>
              </li>
            ))}
          </ul>
        </section>
      ))}
    </div>
  );
}
