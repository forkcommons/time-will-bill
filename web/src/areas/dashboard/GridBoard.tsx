// The dashboard boxes on a freeform 12-column grid (GridStack 14.1.1, MIT).
// Drag a header to move a box, drag its side edge to resize it, or use the keyboard on the header:
// the arrow keys move the box and Shift with the arrow keys changes its size. On a phone the grid
// folds to one column.
import { useEffect, useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import { GridStack, type GridItemHTMLElement, type GridStackOptions, type GridStackWidget } from "gridstack";
import "gridstack/dist/gridstack.min.css";
import { t } from "../../kit";

export interface GridCell {
  id: string;
  x: number;
  y: number;
  w: number;
  h: number;
}

export interface GridSize {
  minW: number;
  minH: number;
}

export const GRID_COLUMNS = 12;

const OPTIONS: GridStackOptions = {
  column: GRID_COLUMNS,
  margin: 8,
  cellHeight: 8,
  mode: "top",
  staticGrid: true,
  animate: true,
  sizeToContent: true,
  columnOpts: { breakpoints: [{ w: 768, c: 1 }] },
  draggable: {
    handle: ".dashboard-grid-drag-handle",
    scroll: true,
    cancel: "button:not(.dashboard-grid-drag-handle),a,input,textarea,select,label",
  },
  resizable: { handles: "e,w" },
  alwaysShowResizeHandle: true,
};

function savedCells(grid: GridStack): GridCell[] {
  const list = grid.save(false) as GridStackWidget[];
  return list
    .filter((item) => typeof item.id === "string")
    .map((item) => ({
      id: String(item.id),
      x: Number(item.x ?? 0),
      y: Number(item.y ?? 0),
      w: Number(item.w ?? 1),
      h: Number(item.h ?? 1),
    }));
}

function samePlace(a: GridCell[], b: GridCell[]): boolean {
  if (a.length !== b.length) return false;
  return a.every((cell) => b.some((other) => other.id === cell.id && other.x === cell.x && other.y === cell.y && other.w === cell.w));
}

export function GridBoard({
  cells,
  editing,
  labelOf,
  minOf,
  render,
  onRemove,
  onLayout,
}: {
  cells: GridCell[];
  editing: boolean;
  labelOf: (id: string) => string;
  minOf: (id: string) => GridSize;
  render: (id: string) => ReactNode;
  onRemove: (id: string) => void;
  onLayout: (cells: GridCell[]) => void;
}) {
  const root = useRef<HTMLDivElement>(null);
  const gridRef = useRef<GridStack | null>(null);
  const observer = useRef<ResizeObserver | null>(null);
  const frame = useRef<number | null>(null);
  const layoutRef = useRef(onLayout);
  layoutRef.current = onLayout;
  const editingRef = useRef(editing);
  editingRef.current = editing;
  const [announce, setAnnounce] = useState("");
  const signature = cells
    .map((cell) => `${cell.id}:${cell.x},${cell.y},${cell.w}`)
    .sort()
    .join(";");

  const emit = (grid: GridStack) => {
    layoutRef.current(savedCells(grid));
  };

  /** Fit each box to its content when the content loads or changes (old observeContent). */
  const observeContent = (grid: GridStack) => {
    observer.current?.disconnect();
    observer.current = null;
    if (typeof ResizeObserver === "undefined") return;
    const pending = new Set<GridItemHTMLElement>();
    const watch = new ResizeObserver((entries) => {
      for (const entry of entries) {
        const item = (entry.target as HTMLElement).closest<GridItemHTMLElement>(".grid-stack-item");
        if (item) pending.add(item);
      }
      if (pending.size === 0 || frame.current !== null) return;
      frame.current = window.requestAnimationFrame(() => {
        frame.current = null;
        for (const item of pending) {
          if (item.gridstackNode) grid.resizeToContent(item);
        }
        pending.clear();
      });
    });
    for (const item of grid.getGridItems()) {
      const inner = item.querySelector(".dashboard-grid-inner");
      if (inner) watch.observe(inner);
    }
    observer.current = watch;
  };

  const initGrid = () => {
    const el = root.current;
    if (!el) return;
    if (frame.current !== null) {
      window.cancelAnimationFrame(frame.current);
      frame.current = null;
    }
    observer.current?.disconnect();
    observer.current = null;
    if (gridRef.current) {
      gridRef.current.destroy(false);
      gridRef.current = null;
    }
    const grid = GridStack.init({ ...OPTIONS, staticGrid: !editingRef.current }, el);
    if (!grid) return;
    gridRef.current = grid;
    grid.on("dragstop", () => emit(grid));
    grid.on("resizestop", () => emit(grid));
    grid.setStatic(!editingRef.current);
    if (editingRef.current) {
      grid.enableMove(true);
      grid.enableResize(true);
    }
    observeContent(grid);
  };

  useEffect(() => {
    initGrid();
    return () => {
      if (frame.current !== null) window.cancelAnimationFrame(frame.current);
      observer.current?.disconnect();
      observer.current = null;
      gridRef.current?.destroy(false);
      gridRef.current = null;
    };
    // The grid is started again only when another set of boxes or places comes in.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  useEffect(() => {
    const grid = gridRef.current;
    if (!grid) return;
    if (!samePlace(savedCells(grid), cells)) initGrid();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [signature]);

  useEffect(() => {
    const grid = gridRef.current;
    if (!grid) return;
    grid.setStatic(!editing);
    if (editing) {
      grid.enableMove(true);
      grid.enableResize(true);
    } else {
      grid.enableMove(false);
      grid.enableResize(false);
    }
    if (typeof grid.getGridItems === "function") {
      for (const item of grid.getGridItems()) grid.resizeToContent(item);
    }
  }, [editing]);

  const keys = (event: KeyboardEvent<HTMLButtonElement>, id: string) => {
    const grid = gridRef.current;
    const cell = cells.find((item) => item.id === id);
    if (!grid || !cell) return;
    const el = root.current?.querySelector<GridItemHTMLElement>(`.grid-stack-item[gs-id="${id}"]`);
    if (!el) return;
    const min = minOf(id);
    const node = el.gridstackNode;
    let x = node?.x ?? cell.x;
    let y = node?.y ?? cell.y;
    let w = node?.w ?? cell.w;
    const h = node?.h ?? cell.h;
    const resize = event.shiftKey;
    switch (event.key) {
      case "ArrowLeft":
        if (resize) w = Math.max(min.minW, w - 1);
        else x = Math.max(0, x - 1);
        break;
      case "ArrowRight":
        if (resize) w = Math.min(GRID_COLUMNS - x, w + 1);
        else x = Math.min(GRID_COLUMNS - w, x + 1);
        break;
      case "ArrowUp":
        if (resize) return;
        y = Math.max(0, y - 1);
        break;
      case "ArrowDown":
        if (resize) return;
        y += 1;
        break;
      default:
        return;
    }
    event.preventDefault();
    event.stopPropagation();
    grid.update(el, { x, y, w, h });
    const saved = savedCells(grid);
    const placed = saved.find((item) => item.id === id) ?? { id, x, y, w, h };
    const name = labelOf(id);
    setAnnounce(
      resize
        ? t("Resized {name} to {columns} columns wide", { name, columns: placed.w })
        : t("Moved {name} to column {column}, row {row}", { name, column: placed.x + 1, row: placed.y + 1 }),
    );
    layoutRef.current(saved);
  };

  return (
    <>
      <div className="grid-stack dashboard-grid" ref={root} data-edit={editing ? "1" : "0"}>
        {cells.map((cell) => {
          const label = labelOf(cell.id);
          const min = minOf(cell.id);
          const attrs = {
            "gs-id": cell.id,
            "gs-x": cell.x,
            "gs-y": cell.y,
            "gs-w": cell.w,
            "gs-h": cell.h,
            "gs-min-w": min.minW,
            "gs-min-h": min.minH,
          } as Record<string, string | number>;
          return (
            <div key={cell.id} className="grid-stack-item" {...attrs}>
              <div className="grid-stack-item-content">
                <div className="dashboard-grid-inner">
                  {editing && (
                    <div className="dashboard-grid-chrome">
                      <button
                        type="button"
                        className="dashboard-grid-drag-handle dashboard-grid-chrome-label"
                        title={t("Drag to move")}
                        aria-label={t(
                          "Move {name}: drag the header, or use the arrow keys to move and Shift with the arrow keys to resize",
                          { name: label },
                        )}
                        onKeyDown={(event) => keys(event, cell.id)}
                      >
                        ⠿ <span>{label}</span>
                      </button>
                      <button
                        type="button"
                        className="dashboard-grid-remove"
                        aria-label={t("Remove {name}", { name: label })}
                        title={t("Remove")}
                        onClick={() => onRemove(cell.id)}
                      >
                        ×
                      </button>
                    </div>
                  )}
                  <div className="dashboard-grid-body">{render(cell.id)}</div>
                </div>
              </div>
            </div>
          );
        })}
      </div>
      <p className="sr-only" role="status" aria-live="polite">
        {announce}
      </p>
    </>
  );
}
