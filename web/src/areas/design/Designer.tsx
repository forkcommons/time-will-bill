// The free-placement bill designer: drag, resize, align, snap, undo, fields to fill in,
// preview as the real PDF, copy, import/export and page sizes.
import { useCallback, useEffect, useId, useReducer, useRef, useState, type PointerEvent as ReactPointerEvent } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useBlocker } from "react-router";
import { useSees,
  api,
  Button,
  Card,
  Dialog,
  ErrorBox,
  Loading,
  PageHead,
  Stack,
  Tabs,
  t,
  useToast,
} from "../../kit";
import { DESIGN_VARIABLES, PALETTE, PALETTE_GROUPS, createFromPalette } from "./palette.ts";
import { numOf, pagePoints, parseDesign, postPdf, strOf, styleOf, type DesignData, type DesignElement, type PageSize, PAGE_SIZES } from "./parts.tsx";
import Properties from "./Properties.tsx";
import type { PdfTemplateReply } from "./types/index.ts";

interface DragState {
  index: number;
  mode: "move" | "resize";
  startX: number;
  startY: number;
  origX: number;
  origY: number;
  origW: number;
  origH: number;
  origDesign: DesignData;
  changed: boolean;
}

interface Guide {
  axis: "x" | "y";
  pos: number;
}

interface PreviewState {
  open: boolean;
  url: string | null;
  loading: boolean;
  error: unknown;
  zoom: number;
}

const BASE_FONT: Record<string, string> = {
  helvetica: "sans-serif",
  arial: "sans-serif",
  sans: "sans-serif",
  times: "serif",
  georgia: "serif",
  serif: "serif",
  courier: "monospace",
  mono: "monospace",
  verdana: "sans-serif",
};

function fontCss(font: string): { fontFamily: string; fontWeight: number; fontStyle: string } {
  const lower = font.toLowerCase();
  const family = Object.entries(BASE_FONT).find(([key]) => lower.includes(key))?.[1] ?? "sans-serif";
  return {
    fontFamily: family,
    fontWeight: lower.includes("bold") ? 700 : 400,
    fontStyle: lower.includes("italic") || lower.includes("oblique") ? "italic" : "normal",
  };
}

function isTyping(target: EventTarget | null): boolean {
  const el = target as HTMLElement | null;
  if (!el) return false;
  const tag = el.tagName;
  return tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT" || el.isContentEditable;
}

function clone<T>(value: T): T {
  return JSON.parse(JSON.stringify(value)) as T;
}

function elementLabel(element: DesignElement): string {
  if (element.type === "text") {
    const text = strOf(element.text).replace(/\s+/g, " ").trim();
    return text.length > 28 ? `${text.slice(0, 28)}…` : text || element.type;
  }
  return element.type;
}

function overlapBox(element: DesignElement): { w: number; h: number } {
  if (element.type === "text") {
    const style = styleOf(element);
    const size = numOf(style.size, 10);
    const plain = strOf(element.text).replace(/\{\{[^}]*\}\}/g, "Sample").replace(/\{%[^%]*%\}/g, "");
    const lines = plain.split("\n");
    const longest = Math.max(1, ...lines.map((line) => line.length));
    const w = Math.min(numOf(element.width, 400), Math.max(20, longest * size * 0.55));
    const h = numOf(element.height) > 0 ? numOf(element.height) : Math.max(1, lines.length) * size * 1.25;
    return { w, h };
  }
  return elementBox(element);
}

function elementBox(element: DesignElement): { w: number; h: number } {
  const w = numOf(element.width, element.type === "text" ? 400 : element.type === "table" ? 515 : 100);
  const h = numOf(element.height, element.type === "circle" ? w : element.type === "line" ? 1 : element.type === "qr_code" ? 80 : element.type === "barcode" ? 50 : element.type === "text" ? 20 : 100);
  return { w, h };
}

function snapPosition(
  x: number,
  y: number,
  w: number,
  h: number,
  index: number,
  design: DesignData,
  pageW: number,
  pageH: number,
  margin: { left: number; right: number; top: number; bottom: number },
  snapGrid: boolean,
  smart: boolean,
): { x: number; y: number; guides: Guide[] } {
  let nx = x;
  let ny = y;
  if (snapGrid) {
    nx = Math.round(nx / 10) * 10;
    ny = Math.round(ny / 10) * 10;
  }
  const guides: Guide[] = [];
  if (!smart) return { x: nx, y: ny, guides };
  const others = design.elements.map((el, i) => ({ el, i })).filter(({ i }) => i !== index);
  const xs = [0, pageW / 2, pageW, margin.left, pageW - margin.right];
  const ys = [0, pageH / 2, pageH, margin.top, pageH - margin.bottom];
  for (const { el } of others) {
    const ox = numOf(el.x);
    const oy = numOf(el.y);
    const ob = elementBox(el);
    xs.push(ox, ox + ob.w / 2, ox + ob.w);
    ys.push(oy, oy + ob.h / 2, oy + ob.h);
  }
  const near = 6;
  const myX = [nx, nx + w / 2, nx + w];
  let bestDx: number | null = null;
  let bestGuideX: number | null = null;
  for (const target of xs) {
    for (const mine of myX) {
      const d = target - mine;
      if (Math.abs(d) <= near && (bestDx === null || Math.abs(d) < Math.abs(bestDx))) {
        bestDx = d;
        bestGuideX = target;
      }
    }
  }
  if (bestDx !== null && bestGuideX !== null) {
    nx += bestDx;
    guides.push({ axis: "x", pos: bestGuideX });
  }
  const myY = [ny, ny + h / 2, ny + h];
  let bestDy: number | null = null;
  let bestGuideY: number | null = null;
  for (const target of ys) {
    for (const mine of myY) {
      const d = target - mine;
      if (Math.abs(d) <= near && (bestDy === null || Math.abs(d) < Math.abs(bestDy))) {
        bestDy = d;
        bestGuideY = target;
      }
    }
  }
  if (bestDy !== null && bestGuideY !== null) {
    ny += bestDy;
    guides.push({ axis: "y", pos: bestGuideY });
  }
  return { x: nx, y: ny, guides };
}

export default function Designer() {
  const sees = useSees();
  const toast = useToast();
  const client = useQueryClient();
  const [pageSize, setPageSize] = useState<PageSize>("A4");
  const [pendingSize, setPendingSize] = useState<PageSize | null>(null);
  const [design, setDesign] = useState<DesignData | null>(null);
  const [dateFormat, setDateFormat] = useState("%d.%m.%Y");
  const [selected, setSelected] = useState<number | null>(null);
  const [zoom, setZoom] = useState(0.45);
  const [snapGrid, setSnapGrid] = useState(true);
  const [smart, setSmart] = useState(true);
  const [guides, setGuides] = useState<Guide[]>([]);
  const [dirty, setDirty] = useState(false);
  const [paletteTab, setPaletteTab] = useState("elements");
  const [search, setSearch] = useState("");
  const [resetOpen, setResetOpen] = useState(false);
  const [clearOpen, setClearOpen] = useState(false);
  const [deleteOpen, setDeleteOpen] = useState(false);
  const [preview, setPreview] = useState<PreviewState>({ open: false, url: null, loading: false, error: null, zoom: 1 });
  const [warningTick, bumpWarnings] = useReducer((n: number) => n + 1, 0);
  const [, bumpHistory] = useReducer((n: number) => n + 1, 0);
  const past = useRef<DesignData[]>([]);
  const future = useRef<DesignData[]>([]);
  const [clipboard, setClipboard] = useState<DesignElement | null>(null);
  const loadedSize = useRef<string | null>(null);
  const fittedSize = useRef<string | null>(null);
  const drag = useRef<DragState | null>(null);
  const pageRef = useRef<HTMLDivElement>(null);
  const viewportRef = useRef<HTMLDivElement>(null);
  const previewBox = useRef<HTMLDivElement>(null);
  const fullscreenBox = useRef<HTMLDivElement>(null);
  const importInput = useRef<HTMLInputElement>(null);
  const base = useId();

  const q = useQuery({
    queryKey: ["design", "template", pageSize],
    queryFn: () => api.get<PdfTemplateReply>(`/api/v1/invoice-pdf-templates/${pageSize}`),
  });
  const logo = useQuery({
    queryKey: ["settings", "logo"],
    queryFn: () => api.get<{ has_logo: boolean; logo_url: string | null }>("/api/v1/settings/logo"),
  });

  useEffect(() => {
    if (!q.data) return;
    const template = q.data.template;
    if (loadedSize.current === template.page_size) return;
    loadedSize.current = template.page_size;
    setDesign(parseDesign(template.template_json, template.page_size));
    setDateFormat(template.date_format || "%d.%m.%Y");
    setSelected(null);
    past.current = [];
    future.current = [];
    setDirty(false);
    bumpHistory();
  }, [q.data]);

  const points = pagePoints(pageSize);
  useEffect(() => {
    if (!design || fittedSize.current === pageSize) return;
    const width = viewportRef.current?.clientWidth;
    if (!width) return;
    fittedSize.current = pageSize;
    setZoom(Math.min(1, Math.max(0.25, (width - 24) / points.width)));
  }, [design, pageSize, points.width]);
  const margin = design?.page.margin ?? { top: 20, right: 20, bottom: 20, left: 20 };
  const marginPt = { top: (margin.top / 25.4) * 72, right: (margin.right / 25.4) * 72, bottom: (margin.bottom / 25.4) * 72, left: (margin.left / 25.4) * 72 };

  const commit = useCallback(
    (next: DesignData) => {
      setDesign((current) => {
        if (current) {
          past.current.push(current);
          if (past.current.length > 100) past.current.shift();
          future.current = [];
        }
        return next;
      });
      setDirty(true);
      bumpHistory();
    },
    [],
  );

  const undo = useCallback(() => {
    setDesign((current) => {
      const prev = past.current.pop();
      if (!prev || !current) return current;
      future.current.push(current);
      setDirty(true);
      return prev;
    });
    bumpHistory();
  }, []);

  const redo = useCallback(() => {
    setDesign((current) => {
      const next = future.current.pop();
      if (!next || !current) return current;
      past.current.push(current);
      setDirty(true);
      return next;
    });
    bumpHistory();
  }, []);

  const updateSelected = useCallback(
    (updater: (element: DesignElement) => DesignElement) => {
      if (!design || selected === null) return;
      const next = clone(design);
      const element = next.elements[selected];
      if (!element) return;
      next.elements[selected] = updater(element);
      commit(next);
    },
    [design, selected, commit],
  );

  const addElement = useCallback(
    (itemId: string) => {
      if (!design) return;
      const item = PALETTE.find((p) => p.id === itemId);
      if (!item) return;
      const element = createFromPalette(item, points.width, points.height, design.elements.length);
      const next = clone(design);
      next.elements.push(element);
      commit(next);
      setSelected(next.elements.length - 1);
    },
    [design, points.width, points.height, commit],
  );

  const removeSelected = useCallback(() => {
    if (!design || selected === null) return;
    const next = clone(design);
    next.elements.splice(selected, 1);
    commit(next);
    setSelected(null);
  }, [design, selected, commit]);

  const copySelected = useCallback(() => {
    if (!design || selected === null) return;
    const element = design.elements[selected];
    if (element) setClipboard(clone(element));
  }, [design, selected]);

  const pasteClipboard = useCallback(() => {
    if (!design || !clipboard) return;
    const element = clone(clipboard);
    element.x = numOf(element.x) + 12;
    element.y = numOf(element.y) + 12;
    setClipboard(clone(element));
    const next = clone(design);
    next.elements.push(element);
    commit(next);
    setSelected(next.elements.length - 1);
  }, [design, clipboard, commit]);

  const duplicateSelected = useCallback(() => {
    if (!design || selected === null) return;
    const element = design.elements[selected];
    if (!element) return;
    const copy = clone(element);
    copy.x = numOf(copy.x) + 12;
    copy.y = numOf(copy.y) + 12;
    const next = clone(design);
    next.elements.push(copy);
    commit(next);
    setSelected(next.elements.length - 1);
  }, [design, selected, commit]);

  const moveLayer = useCallback(
    (direction: "up" | "down" | "top" | "bottom") => {
      if (!design || selected === null) return;
      const next = clone(design);
      const [item] = next.elements.splice(selected, 1);
      if (!item) return;
      if (direction === "up") next.elements.splice(Math.min(selected + 1, next.elements.length), 0, item);
      else if (direction === "down") next.elements.splice(Math.max(selected - 1, 0), 0, item);
      else if (direction === "top") next.elements.push(item);
      else next.elements.unshift(item);
      const at = next.elements.indexOf(item);
      commit(next);
      setSelected(at);
    },
    [design, selected, commit],
  );

  const toggleHidden = useCallback(
    (index: number) => {
      if (!design) return;
      const next = clone(design);
      const element = next.elements[index];
      if (!element) return;
      element.hidden = !element.hidden;
      commit(next);
    },
    [design, commit],
  );

  const align = useCallback(
    (how: "left" | "center" | "right" | "top" | "middle" | "bottom") => {
      if (!design || selected === null) return;
      const next = clone(design);
      const element = next.elements[selected];
      if (!element) return;
      const box = elementBox(element);
      if (how === "left") element.x = Math.round(marginPt.left);
      else if (how === "center") element.x = Math.round((points.width - box.w) / 2);
      else if (how === "right") element.x = Math.round(points.width - marginPt.right - box.w);
      else if (how === "top") element.y = Math.round(marginPt.top);
      else if (how === "middle") element.y = Math.round((points.height - box.h) / 2);
      else if (how === "bottom") element.y = Math.round(points.height - marginPt.bottom - box.h);
      commit(next);
    },
    [design, selected, points.width, points.height, marginPt.left, marginPt.right, marginPt.top, marginPt.bottom, commit],
  );

  // Keyboard: shortcuts of the old canvas.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (!design) return;
      const mod = e.ctrlKey || e.metaKey;
      const key = e.key.toLowerCase();
      if (mod && key === "z") {
        if (isTyping(e.target)) return;
        e.preventDefault();
        if (e.shiftKey) redo();
        else undo();
        return;
      }
      if (mod && key === "y") {
        if (isTyping(e.target)) return;
        e.preventDefault();
        redo();
        return;
      }
      if (isTyping(e.target)) return;
      if (mod && key === "c") {
        e.preventDefault();
        copySelected();
        return;
      }
      if (mod && key === "v") {
        e.preventDefault();
        pasteClipboard();
        return;
      }
      if (mod && key === "d") {
        e.preventDefault();
        duplicateSelected();
        return;
      }
      if (e.key === "Escape") {
        setSelected(null);
        return;
      }
      if (selected === null) return;
      if (e.key === "Delete" || e.key === "Backspace") {
        e.preventDefault();
        setDeleteOpen(true);
        return;
      }
      const step = e.shiftKey ? 10 : 1;
      const move = { ArrowLeft: [-step, 0], ArrowRight: [step, 0], ArrowUp: [0, -step], ArrowDown: [0, step] }[e.key];
      if (move) {
        e.preventDefault();
        updateSelected((el) => ({ ...el, x: numOf(el.x) + move[0], y: numOf(el.y) + move[1] }));
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [design, selected, undo, redo, copySelected, pasteClipboard, duplicateSelected, removeSelected, updateSelected]);

  // Leaving with unsaved changes asks first.
  const blocker = useBlocker(({ currentLocation, nextLocation }) => dirty && currentLocation.pathname !== nextLocation.pathname);

  // Pointer dragging and resizing.
  const pagePoint = (clientX: number, clientY: number): { x: number; y: number } => {
    const rect = pageRef.current?.getBoundingClientRect();
    if (!rect) return { x: 0, y: 0 };
    return { x: (clientX - rect.left) / zoom, y: (clientY - rect.top) / zoom };
  };

  const startDrag = (e: ReactPointerEvent, index: number, mode: "move" | "resize") => {
    if (!design) return;
    const element = design.elements[index];
    if (!element) return;
    e.stopPropagation();
    setSelected(index);
    const at = pagePoint(e.clientX, e.clientY);
    drag.current = {
      index,
      mode,
      startX: at.x,
      startY: at.y,
      origX: numOf(element.x),
      origY: numOf(element.y),
      origW: numOf(element.width, 100),
      origH: numOf(element.height, 100),
      origDesign: clone(design),
      changed: false,
    };
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
  };

  const onDragMove = (e: ReactPointerEvent) => {
    const state = drag.current;
    if (!state || !design) return;
    const at = pagePoint(e.clientX, e.clientY);
    const dx = at.x - state.startX;
    const dy = at.y - state.startY;
    const next = clone(state.origDesign);
    const element = next.elements[state.index];
    if (!element) return;
    if (state.mode === "move") {
      const box = elementBox(element);
      const snapped = snapPosition(state.origX + dx, state.origY + dy, box.w, box.h, state.index, state.origDesign, points.width, points.height, marginPt, snapGrid, smart);
      element.x = Math.round(snapped.x * 10) / 10;
      element.y = Math.round(snapped.y * 10) / 10;
      setGuides(snapped.guides);
    } else {
      const w = Math.max(10, state.origW + dx);
      const h = Math.max(10, state.origH + dy);
      element.width = Math.round((snapGrid ? Math.round(w / 10) * 10 : w) * 10) / 10;
      if (element.type !== "circle") {
        element.height = Math.round((snapGrid ? Math.round(h / 10) * 10 : h) * 10) / 10;
      }
      setGuides([]);
    }
    state.changed = true;
    setDesign(next);
  };

  const onDragEnd = () => {
    const state = drag.current;
    if (!state) return;
    drag.current = null;
    setGuides([]);
    if (state.changed) {
      past.current.push(state.origDesign);
      if (past.current.length > 100) past.current.shift();
      future.current = [];
      setDirty(true);
      bumpHistory();
    }
  };

  const save = async () => {
    if (!design) return;
    try {
      const saved = await api.put<PdfTemplateReply>(`/api/v1/invoice-pdf-templates/${pageSize}`, {
        template_json: design,
        date_format: dateFormat,
      });
      setDirty(false);
      loadedSize.current = saved.template.page_size;
      setDesign(parseDesign(saved.template.template_json, saved.template.page_size));
      await client.invalidateQueries({ queryKey: ["design", "template", pageSize] });
      toast(t("Design saved"));
    } catch (error) {
      toast(error instanceof Error ? error.message : t("The design could not be saved."), { tone: "bad" });
    }
  };

  const reset = async () => {
    try {
      const saved = await api.post<PdfTemplateReply>(`/api/v1/invoice-pdf-templates/${pageSize}/reset`, {});
      loadedSize.current = saved.template.page_size;
      setDesign(parseDesign(saved.template.template_json, saved.template.page_size));
      setDateFormat(saved.template.date_format || "%d.%m.%Y");
      setSelected(null);
      past.current = [];
      future.current = [];
      setDirty(false);
      bumpHistory();
      await client.invalidateQueries({ queryKey: ["design", "template", pageSize] });
      toast(t("Design reset to the default"));
    } catch (error) {
      toast(error instanceof Error ? error.message : t("The design could not be reset."), { tone: "bad" });
    }
  };

  const importJson = async (file: File) => {
    const data = new FormData();
    data.append("json_file", file);
    const saved = await api.post<PdfTemplateReply>(`/api/v1/invoice-pdf-templates/${pageSize}/import`, data);
    loadedSize.current = saved.template.page_size;
    setPageSize(saved.template.page_size as PageSize);
    setDesign(parseDesign(saved.template.template_json, saved.template.page_size));
    setSelected(null);
    past.current = [];
    future.current = [];
    setDirty(false);
    bumpHistory();
    toast(t("Template imported"));
  };

  const generatePreview = async () => {
    if (!design) return;
    setPreview((p) => ({ ...p, open: true, loading: true, error: null }));
    try {
      const blob = await postPdf(`/api/v1/invoice-pdf-templates/${pageSize}/preview`, { template_json: design });
      setPreview((p) => {
        if (p.url) URL.revokeObjectURL(p.url);
        return { ...p, url: URL.createObjectURL(blob), loading: false, error: null };
      });
    } catch (e) {
      setPreview((p) => ({ ...p, loading: false, error: e }));
    }
  };

  const fit = (how: "width" | "height" | "actual" | "reset" | "in" | "out") => {
    if (how === "actual") return setZoom(1);
    if (how === "reset") return setZoom(0.75);
    if (how === "in") return setZoom((z) => Math.min(3, Math.round((z + 0.1) * 10) / 10));
    if (how === "out") return setZoom((z) => Math.max(0.2, Math.round((z - 0.1) * 10) / 10));
    const width = viewportRef.current?.clientWidth ?? 600;
    const height = viewportRef.current?.clientHeight ?? 600;
    if (how === "width") setZoom(Math.max(0.2, (width - 24) / points.width));
    else setZoom(Math.max(0.2, (height - 24) / points.height));
  };

  if (q.isPending) return <Loading />;
  if (q.error && !q.data) return <ErrorBox error={q.error} retry={() => void q.refetch()} />;
  if (!design) return <Loading />;

  const warnings: { index: number; text: string }[] = [];
  design.elements.forEach((el, index) => {
    if (el.hidden) return;
    const box = elementBox(el);
    const x = numOf(el.x);
    const y = numOf(el.y);
    if (x < 0 || y < 0 || x + box.w > points.width + 0.5 || y + box.h > points.height + 0.5) {
      warnings.push({ index, text: t("Outside the page") });
    }
  });
  for (let i = 0; i < design.elements.length; i++) {
    const a = design.elements[i];
    if (!a || a.hidden || a.type === "line" || a.type === "spacer") continue;
    const ab = overlapBox(a);
    for (let j = i + 1; j < design.elements.length; j++) {
      const b = design.elements[j];
      if (!b || b.hidden || b.type === "line" || b.type === "spacer") continue;
      const bb = overlapBox(b);
      const overlap =
        numOf(a.x) + 0.5 < numOf(b.x) + bb.w &&
        numOf(b.x) + 0.5 < numOf(a.x) + ab.w &&
        numOf(a.y) + 0.5 < numOf(b.y) + bb.h &&
        numOf(b.y) + 0.5 < numOf(a.y) + ab.h;
      if (overlap) warnings.push({ index: i, text: t("Overlaps another element") });
    }
  }
  void warningTick;

  const selectedElement = selected !== null ? design.elements[selected] : null;
  const groups = PALETTE_GROUPS.map((group) => ({
    group,
    items: PALETTE.filter((p) => p.group === group && p.label.toLowerCase().includes(search.toLowerCase().trim())),
  })).filter((g) => g.items.length > 0);
  const previewSize = pagePoints(pageSize);
  const previewPx = { w: Math.round((previewSize.width * 96) / 72), h: Math.round((previewSize.height * 96) / 72) };

  const renderElement = (element: DesignElement, index: number) => {
    if (element.hidden) return null;
    const box = elementBox(element);
    const x = numOf(element.x);
    const y = numOf(element.y);
    const style = styleOf(element);
    const rotation = numOf(element.rotation, 0);
    const opacity = numOf(element.opacity ?? style.opacity, 1);
    const isSelected = selected === index;
    const outline = isSelected ? "2px solid var(--accent)" : "none";
    const wrapperStyle: React.CSSProperties = {
      position: "absolute",
      left: x,
      top: y,
      width: element.type === "line" ? Math.max(1, numOf(element.width, 200)) : Math.max(1, box.w),
      height: element.type === "line" ? 12 : element.type === "spacer" ? Math.max(8, numOf(element.height, 20)) : Math.max(1, box.h),
      transform: rotation ? `rotate(${rotation}deg)` : undefined,
      transformOrigin: "top left",
      opacity,
      cursor: "move",
      outline,
      outlineOffset: 1,
      touchAction: "none",
    };
    let inner: React.ReactNode = null;
    if (element.type === "text") {
      const font = fontCss(strOf(style.font, "Helvetica"));
      const valign = strOf(style.verticalAlign, "top");
      inner = (
        <div
          data-raw=""
          style={{
            width: "100%",
            height: numOf(element.height) > 0 ? "100%" : "auto",
            display: "flex",
            flexDirection: "column",
            justifyContent: valign === "middle" || valign === "center" ? "center" : valign === "bottom" ? "flex-end" : "flex-start",
            fontSize: numOf(style.size, 10),
            lineHeight: 1.25,
            ...font,
            color: strOf(style.color, "#000000"),
            textAlign: (strOf(style.align, "left") as React.CSSProperties["textAlign"]),
            whiteSpace: "pre-wrap",
            overflowWrap: "anywhere",
          }}
        >
          {strOf(element.text)}
        </div>
      );
    } else if (element.type === "rectangle") {
      const fill = style.fill ?? element.fill;
      const noFill = fill === null || fill === undefined || fill === "" || fill === "transparent" || fill === "none";
      const sw = numOf(style.strokeWidth ?? element.strokeWidth, 1);
      const stroke = strOf(style.stroke ?? element.stroke, "#000000");
      inner = (
        <div
          style={{
            width: "100%",
            height: "100%",
            background: noFill ? "transparent" : strOf(fill, "transparent"),
            border: sw > 0 ? `${sw}px solid ${stroke}` : "none",
            boxSizing: "border-box",
          }}
        />
      );
    } else if (element.type === "circle") {
      const fill = style.fill ?? element.fill;
      const noFill = fill === null || fill === undefined || fill === "" || fill === "transparent" || fill === "none";
      const sw = numOf(style.strokeWidth ?? element.strokeWidth, 1);
      const stroke = strOf(style.stroke ?? element.stroke, "#000000");
      inner = (
        <div
          style={{
            width: "100%",
            height: "100%",
            borderRadius: "50%",
            background: noFill ? "transparent" : strOf(fill, "transparent"),
            border: sw > 0 ? `${sw}px solid ${stroke}` : "none",
            boxSizing: "border-box",
          }}
        />
      );
    } else if (element.type === "line") {
      const sw = Math.max(1, numOf(style.strokeWidth ?? element.strokeWidth, 1));
      const stroke = strOf(style.stroke ?? element.stroke, "#000000");
      inner = <div style={{ width: "100%", height: 0, marginTop: 4, borderTop: `${sw}px solid ${stroke}` }} />;
    } else if (element.type === "image") {
      const source = strOf(element.source);
      const showLogo = source === "logo";
      inner = (
        <div
          style={{
            width: "100%",
            height: "100%",
            display: "flex",
            alignItems: "center",
            justifyContent: "center",
            overflow: "hidden",
            border: "1px dashed #9ca3af",
            background: "#f3f4f6",
            fontSize: 9,
            color: "#4b5563",
          }}
        >
          {showLogo && logo.data?.logo_url ? (
            <img src={logo.data.logo_url} alt="" style={{ maxWidth: "100%", maxHeight: "100%", objectFit: "contain" }} />
          ) : source.startsWith("data:image/") ? (
            <img src={source} alt="" style={{ maxWidth: "100%", maxHeight: "100%", objectFit: Boolean(element.decorative) ? "fill" : "contain" }} />
          ) : (
            <span>{showLogo ? t("Logo") : t("Image")}</span>
          )}
        </div>
      );
    } else if (element.type === "table") {
      const rawCols = Array.isArray(element.columns) ? element.columns : [];
      const cols = rawCols.map((c) => {
        const obj = (c && typeof c === "object" ? c : {}) as Record<string, unknown>;
        return { header: strOf(obj.header), width: Math.max(10, numOf(obj.width, 100)), align: strOf(obj.align, "left") };
      });
      const grid = cols.length ? cols.map((c) => `${c.width}fr`).join(" ") : "1fr";
      inner = (
        <div style={{ width: "100%", height: "100%", overflow: "hidden", border: "1px solid var(--line)", background: strOf(style.rowBackground, "#ffffff"), color: strOf(style.rowTextColor, "#000000") }}>
          <div style={{ display: "grid", gridTemplateColumns: grid, background: strOf(style.headerBackground, "#f8f9fa"), color: strOf(style.headerTextColor, "#000000"), fontSize: numOf(style.headerFontSize, 12), fontWeight: 700 }}>
            {cols.map((c, i) => (
              <div key={i} data-raw="" style={{ padding: "3px 5px", textAlign: c.align as React.CSSProperties["textAlign"], overflow: "hidden", whiteSpace: "nowrap" }}>{c.header}</div>
            ))}
          </div>
          <div data-raw="" style={{ padding: "4px 5px", fontSize: numOf(style.rowFontSize, 10), color: "#4b5563" }}>{strOf(element.data)}</div>
        </div>
      );
    } else if (element.type === "qr_code" || element.type === "barcode") {
      inner = (
        <div style={{ width: "100%", height: "100%", display: "flex", flexDirection: "column", alignItems: "center", justifyContent: "center", border: "1px solid var(--line)", background: "#ffffff", color: "#000000", fontSize: 9, overflow: "hidden" }}>
          <span>{element.type === "qr_code" ? t("QR code") : t("Barcode")}</span>
          <span data-raw="" style={{ maxWidth: "100%", overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>{strOf(element.value)}</span>
        </div>
      );
    } else if (element.type === "spacer") {
      inner = <div style={{ width: "100%", height: "100%", border: "1px dashed var(--line)" }} />;
    }

    return (
      <div
        key={index}
        style={wrapperStyle}
        onPointerDown={(e) => startDrag(e, index, "move")}
        onPointerMove={onDragMove}
        onPointerUp={onDragEnd}
        onPointerCancel={onDragEnd}
      >
        {inner}
        {isSelected && element.type !== "line" && element.type !== "spacer" && (
          <div
            role="presentation"
            style={{ position: "absolute", insetInlineEnd: -5, insetBlockEnd: -5, width: 10, height: 10, background: "var(--accent)", border: "2px solid #ffffff", borderRadius: 2, cursor: "nwse-resize" }}
            onPointerDown={(e) => startDrag(e, index, "resize")}
            onPointerMove={onDragMove}
            onPointerUp={onDragEnd}
            onPointerCancel={onDragEnd}
          />
        )}
      </div>
    );
  };

  return (
    <Stack gap="large">
      <PageHead
        title={t("Bill designer")}
        sub={t("Place the fields of the bill freely on the page. Preview it as the real PDF.")}
        back={{ to: "/bill-design", label: t("Bill design") }}
        actions={
          <>
            {sees.prices && <Button onClick={generatePreview}>{t("Generate preview")}</Button>}
            <Button variant="primary" onClick={() => void save()}>{t("Save design")}</Button>
          </>
        }
      />

      <Card>
        <div className="row between">
          <div className="row">
            <label className="field" htmlFor={`${base}-size`}>
              <span>{t("Page size")}</span>
              <select
                id={`${base}-size`}
                value={pageSize}
                onChange={(e) => {
                  const next = e.target.value as PageSize;
                  if (dirty) setPendingSize(next);
                  else setPageSize(next);
                }}
              >
                {PAGE_SIZES.map((s) => <option key={s} value={s}>{s}</option>)}
              </select>
            </label>
            <label className="field" htmlFor={`${base}-date`}>
              <span>{t("Date format")}</span>
              <input id={`${base}-date`} type="text" value={dateFormat} onChange={(e) => { setDateFormat(e.target.value); setDirty(true); }} placeholder="%d.%m.%Y" />
            </label>
            <label className="field" htmlFor={`${base}-margin`}>
              <span>{t("Page margin in mm")}</span>
              <input
                id={`${base}-margin`}
                type="number"
                style={{ inlineSize: "6rem" }}
                value={margin.top}
                min={0}
                onChange={(e) => {
                  const value = Math.max(0, numOf(e.target.value));
                  commit({
                    ...design,
                    page: { ...design.page, margin: { top: value, right: value, bottom: value, left: value } },
                  });
                }}
              />
            </label>
          </div>
          <div className="row">
            <label className="check">
              <input type="checkbox" checked={snapGrid} onChange={(e) => setSnapGrid(e.target.checked)} />
              <span>{t("Snap to grid (10 pt)")}</span>
            </label>
            <label className="check">
              <input type="checkbox" checked={smart} onChange={(e) => setSmart(e.target.checked)} />
              <span>{t("Smart guides")}</span>
            </label>
          </div>
        </div>
      </Card>

      <Card>
        <div className="row between">
          <div className="row">
            <Button small onClick={undo} disabled={past.current.length === 0} title={past.current.length === 0 ? t("There is nothing to undo") : undefined}>{t("Undo")}</Button>
            <Button small onClick={redo} disabled={future.current.length === 0} title={future.current.length === 0 ? t("There is nothing to redo") : undefined}>{t("Redo")}</Button>
            <Button small onClick={copySelected} disabled={selected === null} title={selected === null ? t("Select an element first") : undefined}>{t("Copy")}</Button>
            <Button small onClick={pasteClipboard} disabled={!clipboard} title={clipboard ? undefined : t("Nothing is copied yet")}>{t("Paste")}</Button>
            <Button small onClick={duplicateSelected} disabled={selected === null} title={selected === null ? t("Select an element first") : undefined}>{t("Duplicate")}</Button>
            <Button small variant="danger" onClick={() => setDeleteOpen(true)} disabled={selected === null} title={selected === null ? t("Select an element first") : undefined}>{t("Delete selected")}</Button>
          </div>
          <div className="row">
            <Button small onClick={() => fit("out")}>{t("Zoom out")}</Button>
            <span className="muted" data-fmt="">{Math.round(zoom * 100)}%</span>
            <Button small onClick={() => fit("in")}>{t("Zoom in")}</Button>
            <Button small onClick={() => fit("width")}>{t("Fit width")}</Button>
            <Button small onClick={() => fit("height")}>{t("Fit height")}</Button>
            <Button small onClick={() => fit("actual")}>{t("Actual size")}</Button>
            <Button small onClick={() => fit("reset")}>{t("Reset zoom")}</Button>
          </div>
        </div>
        <div className="row" style={{ marginTop: "0.75rem" }}>
          <Button small onClick={() => align("left")} disabled={selected === null} title={selected === null ? t("Select an element first") : undefined}>{t("Align left")}</Button>
          <Button small onClick={() => align("center")} disabled={selected === null} title={selected === null ? t("Select an element first") : undefined}>{t("Align centre")}</Button>
          <Button small onClick={() => align("right")} disabled={selected === null} title={selected === null ? t("Select an element first") : undefined}>{t("Align right")}</Button>
          <Button small onClick={() => align("top")} disabled={selected === null} title={selected === null ? t("Select an element first") : undefined}>{t("Align top")}</Button>
          <Button small onClick={() => align("middle")} disabled={selected === null} title={selected === null ? t("Select an element first") : undefined}>{t("Align middle")}</Button>
          <Button small onClick={() => align("bottom")} disabled={selected === null} title={selected === null ? t("Select an element first") : undefined}>{t("Align bottom")}</Button>
          <span className="grow" />
          <a className="btn small" href={`/api/v1/invoice-pdf-templates/${pageSize}/export`}>{t("Export JSON")}</a>
          <input
            ref={importInput}
            type="file"
            accept=".json,application/json"
            style={{ display: "none" }}
            aria-label={t("Import JSON")}
            onChange={(e) => {
              const file = e.target.files?.[0];
              if (file) void importJson(file).catch((err: unknown) => toast(err instanceof Error ? err.message : t("The file could not be imported."), { tone: "bad" }));
              e.target.value = "";
            }}
          />
          <Button small onClick={() => importInput.current?.click()}>{t("Import JSON")}</Button>
          <Button small onClick={() => setClearOpen(true)}>{t("Clear canvas")}</Button>
          <Button small variant="danger" onClick={() => setResetOpen(true)}>{t("Reset")}</Button>
        </div>
      </Card>

      <div className="grid" style={{ "--min": "17rem" } as React.CSSProperties}>
        <Card title={t("Toolbox")}>
          <Stack>
            <input
              type="search"
              aria-label={t("Search elements and fields")}
              placeholder={t("Search elements and fields")}
              value={search}
              onChange={(e) => setSearch(e.target.value)}
            />
            <Tabs
              label={t("Toolbox tabs")}
              value={paletteTab}
              onChange={setPaletteTab}
              tabs={[
                {
                  id: "elements",
                  label: t("Elements"),
                  content: (
                    <Stack gap="small">
                      {groups.map(({ group, items }) => (
                        <div key={group}>
                          <h3>{t(group)}</h3>
                          <div className="row" style={{ gap: "0.3rem", marginTop: "0.35rem" }}>
                            {items.map((item) => (
                              <Button key={item.id} small onClick={() => addElement(item.id)}>{t(item.label)}</Button>
                            ))}
                          </div>
                        </div>
                      ))}
                    </Stack>
                  ),
                },
                {
                  id: "fields",
                  label: t("Fields to fill in"),
                  content: (
                    <Stack gap="small">
                      <p className="muted">{t("Click a field to add it as text. Write fields between double braces.")}</p>
                      <div className="row" style={{ gap: "0.3rem" }}>
                        {DESIGN_VARIABLES.filter((v) => v.toLowerCase().includes(search.toLowerCase().trim())).map((code) => (
                          <Button
                            key={code}
                            small
                            onClick={() => {
                              if (!design) return;
                              const element: DesignElement = {
                                type: "text",
                                x: 57,
                                y: 57,
                                text: `{{ ${code} }}`,
                                width: 400,
                                height: 0,
                                style: { font: "Helvetica", size: 12, color: "#000000", align: "left", verticalAlign: "top" },
                              };
                              const next = clone(design);
                              next.elements.push(element);
                              commit(next);
                              setSelected(next.elements.length - 1);
                            }}
                          >
                            <span data-raw="">{code}</span>
                          </Button>
                        ))}
                      </div>
                    </Stack>
                  ),
                },
              ]}
            />
          </Stack>
        </Card>

        <Card title={t("Design canvas")}>
          <Stack>
            <div
              ref={viewportRef}
              role="region"
              aria-label={t("Design canvas")}
              tabIndex={0}
              style={{ overflow: "auto", maxWidth: "100%", maxHeight: "70vh", border: "1px solid var(--line)", borderRadius: "var(--radius)", background: "var(--sunken)", padding: "0.5rem" }}
            >
              <div style={{ width: points.width * zoom, height: points.height * zoom, margin: "0 auto" }}>
                <div
                  ref={pageRef}
                  style={{
                    position: "relative",
                    width: points.width,
                    height: points.height,
                    background: "#ffffff",
                    transform: `scale(${zoom})`,
                    transformOrigin: "top left",
                    boxShadow: "0 0 0 1px var(--field-line)",
                    overflow: "hidden",
                  }}
                  onPointerDown={() => setSelected(null)}
                >
                  <div
                    style={{
                      position: "absolute",
                      left: marginPt.left,
                      top: marginPt.top,
                      width: Math.max(1, points.width - marginPt.left - marginPt.right),
                      height: Math.max(1, points.height - marginPt.top - marginPt.bottom),
                      border: "1px dashed #cbd5e1",
                      pointerEvents: "none",
                    }}
                  />
                  {design.elements.map((element, index) => renderElement(element, index))}
                  {guides.map((guide, i) => (
                    <div
                      key={i}
                      style={
                        guide.axis === "x"
                          ? { position: "absolute", left: guide.pos, top: 0, width: 1, height: points.height, background: "var(--accent)", pointerEvents: "none" }
                          : { position: "absolute", top: guide.pos, left: 0, height: 1, width: points.width, background: "var(--accent)", pointerEvents: "none" }
                      }
                    />
                  ))}
                </div>
              </div>
            </div>
            <p className="muted">{t("Click an element to select it. Drag it to move, drag the corner to resize. Arrow keys move it; Ctrl+Z undoes.")}</p>
          </Stack>
        </Card>

        <Card title={t("Properties")}>
          <Stack>
            <div>
              <div className="row between">
                <h3>{t("Warnings")}</h3>
                <Button small onClick={bumpWarnings}>{t("Refresh warnings")}</Button>
              </div>
              {warnings.length === 0 ? (
                <p className="muted">{t("No warnings")}</p>
              ) : (
                <ul>
                  {warnings.map((w, i) => (
                    <li key={i}>
                      <Button small variant="quiet" aria-current={selected === w.index ? "true" : undefined} onClick={() => setSelected(w.index)}>
                        <span data-raw="">{elementLabel(design.elements[w.index] ?? { type: "" })}</span>: {w.text}
                      </Button>
                    </li>
                  ))}
                </ul>
              )}
            </div>
            {selectedElement ? (
              <Properties element={selectedElement} onChange={(next) => updateSelected(() => next)} />
            ) : (
              <p className="muted">{t("Select an element to edit its properties.")}</p>
            )}
            <div>
              <h3>{t("Layers")}</h3>
              {design.elements.length === 0 ? (
                <p className="muted">{t("The page is empty. Add elements from the toolbox.")}</p>
              ) : (
                <Stack gap="small">
                  {selected !== null && (
                    <div className="row">
                      <Button small onClick={() => moveLayer("up")}>{t("Move up")}</Button>
                      <Button small onClick={() => moveLayer("down")}>{t("Move down")}</Button>
                      <Button small onClick={() => moveLayer("top")}>{t("Move to top")}</Button>
                      <Button small onClick={() => moveLayer("bottom")}>{t("Move to bottom")}</Button>
                    </div>
                  )}
                  <div role="region" aria-label={t("Layers")} tabIndex={0} style={{ maxHeight: "18rem", overflow: "auto" }}>
                    <Stack gap="small">
                      {design.elements.map((el, index) => ({ el, index })).reverse().map(({ el, index }) => (
                        <div key={index} className="row" style={{ gap: "0.25rem", flexWrap: "nowrap" }}>
                          <Button
                            small
                            variant={index === selected ? "primary" : "plain"}
                            style={{ flex: 1, minWidth: 0, justifyContent: "flex-start", overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap", display: "block" }}
                            onClick={() => setSelected(index)}
                            title={elementLabel(el)}
                            data-raw=""
                          >
                            <span data-raw="">{elementLabel(el)}</span>
                          </Button>
                          <Button small onClick={() => toggleHidden(index)}>{el.hidden ? t("Show") : t("Hide")}</Button>
                        </div>
                      ))}
                    </Stack>
                  </div>
                </Stack>
              )}
            </div>
          </Stack>
        </Card>
      </div>

      <Dialog
        open={deleteOpen}
        onClose={() => setDeleteOpen(false)}
        title={t("Delete the chosen element?")}
        actions={
          <>
            <Button onClick={() => setDeleteOpen(false)}>{t("Cancel")}</Button>
            <Button variant="danger" onClick={() => { setDeleteOpen(false); removeSelected(); }}>{t("Delete")}</Button>
          </>
        }
      >
        <p>{t("The chosen element is removed from the page. You can undo this.")}</p>
      </Dialog>

      <Dialog
        open={resetOpen}
        onClose={() => setResetOpen(false)}
        title={t("Reset the design?")}
        actions={
          <>
            <Button onClick={() => setResetOpen(false)}>{t("Cancel")}</Button>
            <Button variant="danger" onClick={() => { setResetOpen(false); void reset(); }}>{t("Reset")}</Button>
          </>
        }
      >
        <p>{t("Every element of this page size goes back to the default design. Save nothing first if you want to keep your changes.")}</p>
      </Dialog>

      <Dialog
        open={clearOpen}
        onClose={() => setClearOpen(false)}
        title={t("Clear the canvas?")}
        actions={
          <>
            <Button onClick={() => setClearOpen(false)}>{t("Cancel")}</Button>
            <Button
              variant="danger"
              onClick={() => {
                setClearOpen(false);
                commit({ ...design, elements: [] });
                setSelected(null);
              }}
            >
              {t("Clear canvas")}
            </Button>
          </>
        }
      >
        <p>{t("Every element on this page is removed. Save the design to keep it empty.")}</p>
      </Dialog>

      <Dialog
        open={pendingSize !== null}
        onClose={() => setPendingSize(null)}
        title={t("Leave without saving?")}
        actions={
          <>
            <Button onClick={() => setPendingSize(null)}>{t("Stay on this page")}</Button>
            <Button
              variant="danger"
              onClick={() => {
                if (pendingSize) setPageSize(pendingSize);
                setPendingSize(null);
                setDirty(false);
              }}
            >
              {t("Leave")}
            </Button>
          </>
        }
      >
        <p>{t("Your changes to this design are not saved yet.")}</p>
      </Dialog>

      <Dialog
        open={blocker.state === "blocked"}
        title={t("Leave without saving?")}
        onClose={() => blocker.reset?.()}
        actions={
          <>
            <Button onClick={() => blocker.reset?.()}>{t("Stay on this page")}</Button>
            <Button variant="danger" onClick={() => blocker.proceed?.()}>{t("Leave")}</Button>
          </>
        }
      >
        <p>{t("Your changes to this design are not saved yet.")}</p>
      </Dialog>

      <Dialog
        open={preview.open}
        wide
        title={t("PDF preview")}
        onClose={() => setPreview((p) => ({ ...p, open: false }))}
        actions={<Button onClick={() => setPreview((p) => ({ ...p, open: false }))}>{t("Close preview")}</Button>}
      >
        <Stack>
          <div className="row">
            <Button small onClick={() => setPreview((p) => ({ ...p, zoom: Math.max(0.25, Math.round((p.zoom - 0.1) * 10) / 10) }))}>{t("Zoom out")}</Button>
            <span data-fmt="">{Math.round(preview.zoom * 100)}%</span>
            <Button small onClick={() => setPreview((p) => ({ ...p, zoom: Math.min(2, Math.round((p.zoom + 0.1) * 10) / 10) }))}>{t("Zoom in")}</Button>
            <Button small onClick={() => setPreview((p) => ({ ...p, zoom: 1 }))}>{t("Reset zoom")}</Button>
            <Button small onClick={() => setPreview((p) => ({ ...p, zoom: Math.max(0.25, (previewBox.current?.clientWidth ?? 700) / previewPx.w) }))}>{t("Fit width")}</Button>
            <Button small onClick={() => setPreview((p) => ({ ...p, zoom: Math.max(0.25, (previewBox.current?.clientHeight ?? 500) / previewPx.h) }))}>{t("Fit height")}</Button>
            <Button small onClick={() => setPreview((p) => ({ ...p, zoom: 1 }))}>{t("Actual size")}</Button>
            <Button small onClick={() => void generatePreview()}>{t("Refresh preview")}</Button>
            <Button small onClick={() => void fullscreenBox.current?.requestFullscreen?.()}>{t("Toggle fullscreen")}</Button>
          </div>
          <ErrorBox error={preview.error} retry={() => void generatePreview()} />
          {preview.error ? <Button small onClick={() => void generatePreview()}>{t("Retry")}</Button> : null}
          {preview.loading && <Loading />}
          {preview.url && !preview.loading && !preview.error && (
            <div ref={previewBox} style={{ overflow: "auto", maxHeight: "60vh", border: "1px solid var(--line)", background: "var(--sunken)" }}>
              <div ref={fullscreenBox} style={{ background: "#ffffff", padding: "0.5rem" }}>
                <div style={{ width: previewPx.w * preview.zoom, height: previewPx.h * preview.zoom }}>
                  <iframe
                    src={preview.url}
                    title={t("Invoice preview")}
                    style={{ width: previewPx.w, height: previewPx.h, border: 0, transform: `scale(${preview.zoom})`, transformOrigin: "top left", background: "#ffffff" }}
                  />
                </div>
              </div>
            </div>
          )}
        </Stack>
      </Dialog>
    </Stack>
  );
}

