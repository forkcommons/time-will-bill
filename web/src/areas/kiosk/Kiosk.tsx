import { useCallback, useEffect, useRef, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "react-router";
import {
  api,
  ApiError,
  Badge,
  Button,
  Card,
  Data,
  Dialog,
  EmptyState,
  ErrorBox,
  Form,
  Grid,
  LinkButton,
  Loading,
  PageHead,
  Row,
  Stack,
  Tabs,
  t,
  useToast,
  type Values,
} from "../../kit";
import type { Task } from "../tasks/types/index.ts";
import type {
  AdjustReply,
  BarcodeReply,
  KioskItem as Item,
  KioskStatus,
  ProjectList,
  StartTimerReply,
  StockLevel,
  TimerStatusReply,
  TransferReply,
  WarehouseList,
} from "./types/index.ts";

const recentKey = "twb.kiosk.recent";
const adjustmentReasons = ["Kiosk adjustment", "Physical count", "Found", "Damaged", "Expired", "Other"];

function roundQ(value: number): number {
  return Math.round(value * 10000) / 10000;
}

function formatClock(seconds: number): string {
  const s = Math.max(0, Math.floor(seconds));
  const hours = Math.floor(s / 3600);
  const minutes = Math.floor((s % 3600) / 60);
  const secs = s % 60;
  return `${String(hours).padStart(2, "0")}:${String(minutes).padStart(2, "0")}:${String(secs).padStart(2, "0")}`;
}

interface Recent {
  id: number;
  name: string;
  sku: string;
  code: string;
}

function loadRecent(): Recent[] {
  try {
    const raw = localStorage.getItem(recentKey);
    const list = raw ? (JSON.parse(raw) as unknown) : [];
    return Array.isArray(list) ? (list as Recent[]) : [];
  } catch {
    return [];
  }
}

function stockTone(level: StockLevel): "good" | "warn" | "bad" {
  if (level.quantity_available <= 0) return "bad";
  if (level.quantity_available < 10) return "warn";
  return "good";
}

function stockLabel(level: StockLevel): string {
  if (level.quantity_available <= 0) return t("Out of stock");
  if (level.quantity_available < 10) return t("Low stock");
  return t("In stock");
}

function ItemSummary({ item }: { item: Item }) {
  return (
    <Stack gap="small">
      <p>
        <strong><Data>{item.name}</Data></strong>{" "}
        <span className="muted"><Data>{item.sku}</Data></span>
      </p>
      <p className="muted">
        {t("Barcode")}: <Data>{item.barcode ?? "—"}</Data> · {t("Unit")}: <Data>{item.unit}</Data>
        {item.category && <> · {t("Category")}: <Data>{item.category}</Data></>}
      </p>
    </Stack>
  );
}

function StockLevels({ item, levels }: { item: Item; levels: StockLevel[] }) {
  if (levels.length === 0) {
    return <EmptyState title={t("No stock levels found")} text={t("This item is not stocked in any warehouse")} />;
  }
  return (
    <Grid min={14}>
      {levels.map((level) => (
        <Card key={level.warehouse_id}>
          <Stack gap="small">
            <Row between>
              <strong><Data>{level.warehouse_name}</Data></strong>
              <Badge tone={stockTone(level)}>{stockLabel(level)}</Badge>
            </Row>
            <span className="muted"><Data>{level.warehouse_code}</Data></span>
            <p>
              {t("On Hand")}: <span data-fmt="">{level.quantity_on_hand}</span> <Data>{item.unit}</Data>
            </p>
            <p>
              {t("Available")}: <span data-fmt="">{level.quantity_available}</span> <Data>{item.unit}</Data>
            </p>
            {level.location && (
              <p className="muted">
                {t("Location")}: <Data>{level.location}</Data>
              </p>
            )}
          </Stack>
        </Card>
      ))}
    </Grid>
  );
}

export default function Kiosk() {
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const now = useNow();
  const barcodeRef = useRef<HTMLInputElement>(null);
  const videoRef = useRef<HTMLVideoElement>(null);
  const streamRef = useRef<MediaStream | null>(null);
  const scanningRef = useRef(false);
  const lookupRef = useRef<(code: string) => Promise<void>>(async () => {});

  const [tab, setTab] = useState("scan");
  const [helpOpen, setHelpOpen] = useState(false);
  const [barcode, setBarcode] = useState("");
  const [result, setResult] = useState<BarcodeReply | null>(null);
  const [loading, setLoading] = useState(false);
  const [statusText, setStatusText] = useState<{ tone: "good" | "bad"; text: string } | null>(null);
  const [recent, setRecent] = useState<Recent[]>(() => loadRecent());
  const [cameraActive, setCameraActive] = useState(false);
  const [warehouseId, setWarehouseId] = useState("");
  const reason = "Kiosk adjustment";
  const [adjustQty, setAdjustQty] = useState("0");
  const [lastAdjustment, setLastAdjustment] = useState<{ stock_item_id: number; warehouse_id: number; quantity: number; warehouse_name: string; unit: string } | null>(null);
  const [undoOpen, setUndoOpen] = useState(false);
  const [fromId, setFromId] = useState("");
  const [toId, setToId] = useState("");
  const [transferQty, setTransferQty] = useState("1");
  const [timerProject, setTimerProject] = useState("");
  const [timerFormKey, setTimerFormKey] = useState(0);
  const [stopOpen, setStopOpen] = useState(false);
  const [autoLogoutOpen, setAutoLogoutOpen] = useState(false);
  const resetInactivity = useRef<() => void>(() => {});

  const status = useQuery({
    queryKey: ["kiosk", "status"],
    queryFn: () => api.get<KioskStatus>("/api/v1/kiosk/status"),
  });
  const warehouses = useQuery({
    queryKey: ["kiosk", "warehouses"],
    queryFn: () => api.get<WarehouseList>("/api/kiosk/warehouses"),
    enabled: Boolean(status.data?.enabled),
  });
  const projects = useQuery({
    queryKey: ["kiosk", "projects"],
    queryFn: () => api.get<ProjectList>("/api/kiosk/projects"),
    enabled: Boolean(status.data?.enabled),
  });
  const timer = useQuery({
    queryKey: ["kiosk", "timer"],
    queryFn: () => api.get<TimerStatusReply>("/api/kiosk/timer-status"),
    enabled: Boolean(status.data?.enabled),
    refetchInterval: 5000,
  });
  const tasks = useQuery({
    queryKey: ["kiosk", "tasks", timerProject],
    queryFn: () => api.get<{ items: Task[] }>("/api/v1/tasks", { project_id: timerProject, per_page: 100 }),
    enabled: Boolean(timerProject),
  });

  const item = result?.item ?? null;
  const levels = result?.stock_levels ?? [];
  const warehouseList = warehouses.data?.warehouses ?? [];
  const projectList = projects.data?.projects ?? [];
  const activeTimer = timer.data?.active ? timer.data.timer : null;

  useEffect(() => {
    if (!warehouseId && warehouseList.length > 0) setWarehouseId(String(levels[0]?.warehouse_id ?? warehouseList[0]!.id));
    // Only pick a first warehouse when none is chosen.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [warehouseList.length, levels[0]?.warehouse_id]);
  useEffect(() => {
    if (!fromId && warehouseList.length > 0) setFromId(String(warehouseList[0]!.id));
    if (!toId && warehouseList.length > 1) setToId(String(warehouseList[1]!.id));
    // Only pick the first warehouses when none is chosen.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [warehouseList.length]);

  const remember = useCallback((found: Item, code: string) => {
    setRecent((old) => {
      const entry: Recent = { id: found.id, name: found.name, sku: found.sku, code: found.barcode ?? code };
      const next = [entry, ...old.filter((r) => r.id !== found.id)].slice(0, 20);
      try {
        localStorage.setItem(recentKey, JSON.stringify(next));
      } catch {
        // No storage: the list stays for this visit.
      }
      return next;
    });
  }, []);

  const lookup = useCallback(
    async (code: string) => {
      const text = code.trim();
      if (!text) return;
      setLoading(true);
      setStatusText(null);
      try {
        const reply = await api.post<BarcodeReply>("/api/kiosk/barcode-lookup", { barcode: text });
        setResult(reply);
        setStatusText({ tone: "good", text: t("Item found") });
        remember(reply.item, text);
      } catch (e) {
        setResult(null);
        const message = e instanceof Error ? e.message : t("Item not found");
        setStatusText({ tone: "bad", text: message });
        toast(message, { tone: "bad" });
      } finally {
        setLoading(false);
        barcodeRef.current?.focus();
      }
    },
    [remember, toast],
  );
  lookupRef.current = lookup;

  const stopCamera = useCallback(() => {
    scanningRef.current = false;
    streamRef.current?.getTracks().forEach((track) => track.stop());
    streamRef.current = null;
    if (videoRef.current) videoRef.current.srcObject = null;
    setCameraActive(false);
  }, []);

  const startCamera = async () => {
    if (!status.data?.allow_camera_scanning) {
      toast(t("Camera scanning is disabled in settings"), { tone: "bad" });
      return;
    }
    const Detector = (window as unknown as { BarcodeDetector?: new (options: { formats: string[] }) => { detect(source: CanvasImageSource): Promise<{ rawValue: string }[]> } }).BarcodeDetector;
    if (!Detector) {
      toast(t("Camera scanning is not available in this browser."), { tone: "bad" });
      return;
    }
    try {
      const stream = await navigator.mediaDevices.getUserMedia({ video: { facingMode: "environment" } });
      streamRef.current = stream;
      setCameraActive(true);
    } catch {
      toast(t("Could not access camera. Please check permissions."), { tone: "bad" });
    }
  };

  useEffect(() => {
    if (!cameraActive) return;
    const video = videoRef.current;
    const stream = streamRef.current;
    if (!video || !stream) return;
    video.srcObject = stream;
    void video.play().catch(() => {});
    const Detector = (window as unknown as { BarcodeDetector?: new (options: { formats: string[] }) => { detect(source: CanvasImageSource): Promise<{ rawValue: string }[]> } }).BarcodeDetector;
    if (!Detector) return;
    const detector = new Detector({ formats: ["ean_13", "ean_8", "upc_a", "upc_e", "code_128", "code_39", "code_93", "codabar", "qr_code"] });
    const canvas = document.createElement("canvas");
    scanningRef.current = true;
    let frame = 0;
    const scan = async () => {
      if (!scanningRef.current) return;
      if (video.videoWidth > 0) {
        canvas.width = video.videoWidth;
        canvas.height = video.videoHeight;
        const context = canvas.getContext("2d");
        if (context) {
          context.drawImage(video, 0, 0);
          try {
            const codes = await detector.detect(canvas);
            const found = codes[0]?.rawValue;
            if (found) {
              stopCamera();
              void lookupRef.current(found);
              return;
            }
          } catch {
            // Keep scanning the next frame.
          }
        }
      }
      frame = requestAnimationFrame(() => void scan());
    };
    void scan();
    return () => {
      scanningRef.current = false;
      cancelAnimationFrame(frame);
    };
  }, [cameraActive, stopCamera]);

  useEffect(() => () => {
    scanningRef.current = false;
    streamRef.current?.getTracks().forEach((track) => track.stop());
    streamRef.current = null;
  }, []);

  // Keyboard shortcuts: Ctrl+K barcode, ? help, 1-4 tabs, Ctrl+Enter submit, Esc clear/close.
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      const target = event.target as HTMLElement | null;
      const typing = Boolean(target && ["INPUT", "TEXTAREA", "SELECT"].includes(target.tagName));
      if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "k") {
        event.preventDefault();
        setTab("scan");
        requestAnimationFrame(() => {
          barcodeRef.current?.focus();
          barcodeRef.current?.select();
        });
        return;
      }
      if (event.key === "Escape") {
        if (cameraActive) {
          stopCamera();
          event.preventDefault();
          return;
        }
        if (helpOpen) {
          setHelpOpen(false);
          event.preventDefault();
          return;
        }
        if (target === barcodeRef.current) {
          setBarcode("");
          barcodeRef.current?.blur();
          event.preventDefault();
        }
        return;
      }
      if ((event.ctrlKey || event.metaKey) && event.key === "Enter") {
        const form = document.querySelector<HTMLFormElement>(".tabpanel form");
        if (form) {
          event.preventDefault();
          form.dispatchEvent(new Event("submit", { cancelable: true, bubbles: true }));
        }
        return;
      }
      if (event.key === "?" && !typing && !event.ctrlKey && !event.metaKey && !event.altKey) {
        setHelpOpen((open) => !open);
        event.preventDefault();
        return;
      }
      if (!typing && !event.ctrlKey && !event.metaKey && ["1", "2", "3", "4"].includes(event.key)) {
        setTab(["scan", "adjust", "transfer", "timer"][Number(event.key) - 1] ?? "scan");
        event.preventDefault();
      }
    };
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, [cameraActive, helpOpen, stopCamera]);

  // Auto-logout after inactivity (old initAutoLogout).
  const enabled = Boolean(status.data?.enabled);
  const timeoutMinutes = status.data?.auto_logout_minutes ?? 15;
  useEffect(() => {
    if (!enabled) return;
    const timeoutMs = Math.max(1, timeoutMinutes) * 60 * 1000;
    let mainTimer: ReturnType<typeof setTimeout> | undefined;
    let warnTimer: ReturnType<typeof setTimeout> | undefined;
    let warned = false;
    const reset = () => {
      clearTimeout(mainTimer);
      clearTimeout(warnTimer);
      warned = false;
      warnTimer = setTimeout(() => {
        if (!warned) {
          warned = true;
          toast(t("You will be logged out in {minutes} minutes due to inactivity.", { minutes: Math.max(1, Math.ceil(timeoutMinutes * 0.2)) }), { tone: "bad" });
        }
      }, timeoutMs * 0.8);
      mainTimer = setTimeout(() => setAutoLogoutOpen(true), timeoutMs);
    };
    resetInactivity.current = reset;
    const events = ["mousedown", "mousemove", "keypress", "scroll", "touchstart", "click", "keydown"] as const;
    events.forEach((name) => document.addEventListener(name, reset, true));
    reset();
    return () => {
      clearTimeout(mainTimer);
      clearTimeout(warnTimer);
      events.forEach((name) => document.removeEventListener(name, reset, true));
    };
  }, [enabled, timeoutMinutes, toast]);

  const logout = async () => {
    try {
      await api.post("/api/v1/auth/logout", {});
    } catch {
      // Go to the sign-in page anyway.
    }
    try {
      localStorage.removeItem(recentKey);
    } catch {
      // Storage is only a convenience.
    }
    await navigate("/kiosk/login", { replace: true });
  };

  const toggleFullscreen = () => {
    if (!document.fullscreenElement) {
      void document.documentElement.requestFullscreen?.().catch(() => {});
    } else {
      void document.exitFullscreen?.().catch(() => {});
    }
  };

  const refreshItem = async () => {
    if (!item) return;
    await lookup(item.barcode ?? item.sku);
  };

  const submitAdjust = async (values: Values) => {
    if (!item) {
      toast(t("Please scan an item first"), { tone: "bad" });
      return;
    }
    const wid = values.warehouse_id ? Number(values.warehouse_id) : 0;
    const qty = Number(adjustQty);
    if (!wid || !Number.isFinite(qty) || qty === 0) {
      throw new ApiError(422, t("Please select warehouse and enter quantity"), "", { quantity: t("Please select warehouse and enter quantity") });
    }
    try {
      const reply = await api.post<AdjustReply>("/api/kiosk/adjust-stock", {
        stock_item_id: item.id,
        warehouse_id: wid,
        quantity: qty,
        reason: String(values.reason ?? "Kiosk adjustment"),
      });
      const wh = warehouseList.find((w) => w.id === wid);
      setLastAdjustment({
        stock_item_id: item.id,
        warehouse_id: wid,
        quantity: qty,
        warehouse_name: wh ? `${wh.name} (${wh.code})` : String(wid),
        unit: item.unit,
      });
      toast(t("Stock adjustment recorded successfully"));
      setAdjustQty("0");
      await refreshItem();
      void reply;
    } catch (e) {
      toast(e instanceof Error ? e.message : t("Something went wrong. Please try again."), { tone: "bad" });
    }
  };

  const undoAdjustment = async () => {
    if (!lastAdjustment) return;
    try {
      await api.post<AdjustReply>("/api/kiosk/adjust-stock", {
        stock_item_id: lastAdjustment.stock_item_id,
        warehouse_id: lastAdjustment.warehouse_id,
        quantity: roundQ(-lastAdjustment.quantity),
        reason: "Undo previous adjustment",
      });
      setLastAdjustment(null);
      setUndoOpen(false);
      toast(t("Adjustment undone successfully"));
      await refreshItem();
    } catch (e) {
      toast(e instanceof Error ? e.message : t("Something went wrong. Please try again."), { tone: "bad" });
    }
  };

  const submitTransfer = async (values: Values) => {
    if (!item) {
      toast(t("Please scan an item first"), { tone: "bad" });
      return;
    }
    const from = Number(values.from_warehouse_id ?? 0);
    const to = Number(values.to_warehouse_id ?? 0);
    const qty = Number(values.quantity);
    if (from === to) {
      toast(t("Source and destination warehouses must be different"), { tone: "bad" });
      return;
    }
    if (!Number.isFinite(qty) || qty <= 0) {
      toast(t("Quantity must be greater than zero"), { tone: "bad" });
      return;
    }
    try {
      await api.post<TransferReply>("/api/kiosk/transfer-stock", {
        stock_item_id: item.id,
        from_warehouse_id: from,
        to_warehouse_id: to,
        quantity: qty,
      });
      toast(t("Stock transfer completed successfully"));
      setTransferQty("1");
      await refreshItem();
    } catch (e) {
      toast(e instanceof Error ? e.message : t("Something went wrong. Please try again."), { tone: "bad" });
    }
  };

  const submitTimer = async (values: Values) => {
    const project = values.project_id ? Number(values.project_id) : 0;
    if (!project) {
      throw new ApiError(422, t("Please select a project"), "", { project_id: t("Please select a project") });
    }
    try {
      await api.post<StartTimerReply>("/api/kiosk/start-timer", {
        project_id: project,
        task_id: values.task_id ? Number(values.task_id) : null,
        notes: values.notes ? String(values.notes) : "",
      });
      toast(t("Timer started successfully"));
      setTab("timer");
      setTimerFormKey((n) => n + 1);
      await client.invalidateQueries({ queryKey: ["kiosk", "timer"] });
    } catch (e) {
      toast(e instanceof Error ? e.message : t("Something went wrong. Please try again."), { tone: "bad" });
    }
  };

  const stopTimer = async () => {
    try {
      await api.post("/api/kiosk/stop-timer", {});
      setStopOpen(false);
      toast(t("Timer stopped successfully"));
      await client.invalidateQueries({ queryKey: ["kiosk", "timer"] });
    } catch (e) {
      toast(e instanceof Error ? e.message : t("Something went wrong. Please try again."), { tone: "bad" });
    }
  };

  if (status.isPending) return <Loading />;
  if (status.error) return <ErrorBox error={status.error} retry={() => void status.refetch()} />;
  if (status.data && !status.data.enabled) {
    return (
      <EmptyState page title={t("Kiosk mode is not enabled")} text={t("Ask an office administrator to switch on kiosk mode.")}>
        <LinkButton to="/" variant="primary">{t("Go to the start page")}</LinkButton>
      </EmptyState>
    );
  }

  const timerSeconds = activeTimer ? Math.max(0, Math.floor((now - Date.parse(activeTimer.start_time)) / 1000)) : 0;

  const scanTab = (
    <Stack gap="large">
      <Card title={t("Scan Barcode or Enter SKU")}>
        <Stack gap="small">
          <p className="muted">{t("Use a barcode scanner or type the SKU manually")}</p>
          <div className="field">
            <label htmlFor="kiosk-barcode">{t("Barcode or SKU")}</label>
            <Row>
              <input
                ref={barcodeRef}
                id="kiosk-barcode"
                type="text"
                autoComplete="off"
                placeholder={t("Scan barcode or enter SKU...")}
                value={barcode}
                onChange={(e) => setBarcode(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === "Enter") {
                    e.preventDefault();
                    const code = barcode.trim();
                    if (code) {
                      setBarcode("");
                      void lookup(code);
                    }
                  }
                }}
                aria-describedby="kiosk-barcode-status"
              />
              <Button onClick={() => void (cameraActive ? stopCamera() : startCamera())}>
                {cameraActive ? t("Close Camera") : t("Use Camera to Scan")}
              </Button>
            </Row>
          </div>
          <div id="kiosk-barcode-status" role="status" aria-live="polite">
            {loading && <Loading />}
            {statusText && (
              <Badge tone={statusText.tone === "good" ? "good" : "bad"}>{statusText.text}</Badge>
            )}
          </div>
          {cameraActive && (
            <Stack gap="small">
              <video ref={videoRef} autoPlay playsInline muted style={{ maxWidth: "24rem", width: "100%" }} />
              <div>
                <Button onClick={stopCamera}>{t("Close Camera")}</Button>
              </div>
            </Stack>
          )}
          {recent.length > 0 && (
            <Stack gap="small">
              <h2>{t("Recent Items")}</h2>
              <Grid min={10}>
                {recent.slice(0, 10).map((entry) => (
                  <Button key={entry.id} small onClick={() => void lookup(entry.code)}>
                    <Data>{entry.name}</Data> · <Data>{entry.sku}</Data>
                  </Button>
                ))}
              </Grid>
            </Stack>
          )}
        </Stack>
      </Card>
      {result && item && (
        <Card title={t("Item")}>
          <Stack gap="large">
            <ItemSummary item={item} />
            <StockLevels item={item} levels={levels} />
          </Stack>
        </Card>
      )}
    </Stack>
  );

  const adjustTab = (
    <Card title={t("Adjust Stock")}>
      <Stack gap="small">
        {item ? <ItemSummary item={item} /> : <p className="muted">{t("Please scan an item first")}</p>}
        <Form
          fields={[
            {
              name: "warehouse_id",
              label: t("Warehouse"),
              type: "choice",
              required: true,
              options: warehouseList.map((w) => ({ value: String(w.id), label: `${w.name} (${w.code})` })),
            },
            {
              name: "reason",
              label: t("Reason"),
              type: "choice",
              required: true,
              options: adjustmentReasons.map((value) => ({ value, label: t(value) })),
            },
          ]}
          values={{ warehouse_id: warehouseId, reason }}
          submitLabel={t("Apply Adjustment")}
          onSubmit={submitAdjust}
        >
          <div className="field">
            <label htmlFor="kiosk-adjust-quantity">{t("Quantity")}</label>
            <Row>
              <Button
                small
                aria-label={t("Decrease quantity")}
                onClick={() => setAdjustQty((old) => String(Math.max(0, roundQ((Number(old) || 0) - 1))))}
              >
                −
              </Button>
              <input
                id="kiosk-adjust-quantity"
                type="number"
                step="0.01"
                value={adjustQty}
                onChange={(e) => setAdjustQty(e.target.value)}
              />
              <Button
                small
                aria-label={t("Increase quantity")}
                onClick={() => setAdjustQty((old) => String(roundQ((Number(old) || 0) + 1)))}
              >
                +
              </Button>
            </Row>
          </div>
          {lastAdjustment && (
            <div>
              <Button onClick={() => setUndoOpen(true)}>{t("Undo Last Adjustment")}</Button>
            </div>
          )}
        </Form>
        {result && item && <StockLevels item={item} levels={levels} />}
      </Stack>
    </Card>
  );

  const transferTab = (
    <Card title={t("Transfer Stock")}>
      <Stack gap="small">
        {item ? <ItemSummary item={item} /> : <p className="muted">{t("Please scan an item first")}</p>}
        <Form
          fields={[
            {
              name: "from_warehouse_id",
              label: t("From Warehouse"),
              type: "choice",
              required: true,
              options: warehouseList.map((w) => ({ value: String(w.id), label: `${w.name} (${w.code})` })),
            },
            {
              name: "to_warehouse_id",
              label: t("To Warehouse"),
              type: "choice",
              required: true,
              options: warehouseList.map((w) => ({ value: String(w.id), label: `${w.name} (${w.code})` })),
            },
            { name: "quantity", label: t("Quantity"), type: "number", required: true, presets: [{ label: "1", value: "1" }] },
          ]}
          values={{ from_warehouse_id: fromId, to_warehouse_id: toId, quantity: transferQty }}
          submitLabel={t("Transfer Stock")}
          onChange={(values) => {
            setTransferQty(String(values.quantity ?? ""));
          }}
          onSubmit={submitTransfer}
        />
      </Stack>
    </Card>
  );

  const timerTab = activeTimer ? (
    <Card title={t("Timer")}>
      <Stack gap="large">
        <div>
          <p><strong>{t("Active Timer")}</strong></p>
          <p className="muted"><span data-fmt="">{formatClock(timerSeconds)}</span></p>
          <p>
            <Data>{activeTimer.project_name ?? "—"}</Data>
            {activeTimer.task_name && <> · <Data>{activeTimer.task_name}</Data></>}
          </p>
        </div>
        <div>
          <Button variant="danger" onClick={() => setStopOpen(true)}>{t("Stop Timer")}</Button>
        </div>
      </Stack>
    </Card>
  ) : (
    <Card title={t("Timer")}>
      <Stack gap="small">
        {projectList.length === 0 && (
          <p className="muted">{t("No active projects found. Please create a project first.")}</p>
        )}
        <Form
          key={timerFormKey}
          fields={[
            {
              name: "project_id",
              label: t("Project"),
              type: "choice",
              required: true,
              options: projectList.map((p) => ({ value: String(p.id), label: p.client_name ? `${p.name} (${p.client_name})` : p.name })),
            },
            {
              name: "task_id",
              label: t("Task"),
              type: "choice",
              placeholder: t("No task"),
              options: (tasks.data?.items ?? []).map((task) => ({ value: String(task.id), label: task.name })),
              help: t("Tasks will load after selecting a project"),
            },
            { name: "notes", label: t("Notes"), type: "textarea", placeholder: t("What are you working on?"), maxLength: 5000 },
          ]}
          values={{ project_id: timerProject, task_id: "", notes: "" }}
          submitLabel={t("Start Timer")}
          onChange={(values) => {
            const next = String(values.project_id ?? "");
            if (next !== timerProject) setTimerProject(next);
          }}
          onSubmit={submitTimer}
        />
      </Stack>
    </Card>
  );

  return (
    <Stack gap="large">
      <PageHead
        title={t("Kiosk Mode")}
        sub={t("Inventory and time tracking")}
        actions={
          <>
            {activeTimer && (
              <Badge tone="info">
                <span data-fmt="">{formatClock(timerSeconds)}</span> <Data>{activeTimer.project_name ?? ""}</Data>
              </Badge>
            )}
            <Button onClick={() => setHelpOpen(true)}>{t("Keyboard Shortcuts")}</Button>
            <Button onClick={toggleFullscreen}>{t("Toggle Fullscreen")}</Button>
            <Button variant="danger" onClick={() => void logout()}>{t("Logout")}</Button>
          </>
        }
      />
      <ErrorBox error={warehouses.error ?? projects.error ?? timer.error} retry={() => { void warehouses.refetch(); void projects.refetch(); void timer.refetch(); }} />
      <Tabs
        label={t("Kiosk sections")}
        value={tab}
        onChange={setTab}
        tabs={[
          { id: "scan", label: t("Scan") },
          { id: "adjust", label: t("Adjust Stock") },
          { id: "transfer", label: t("Transfer") },
          { id: "timer", label: t("Timer") },
        ]}
      />
      <div role="tabpanel" className="tabpanel">
        {tab === "scan" && scanTab}
        {tab === "adjust" && adjustTab}
        {tab === "transfer" && transferTab}
        {tab === "timer" && timerTab}
      </div>

      <Dialog open={helpOpen} title={t("Keyboard Shortcuts")} onClose={() => setHelpOpen(false)}>
        <Stack gap="small">
          <Row between>
            <span>{t("Focus barcode input")}</span>
            <kbd>{t("Ctrl+K")}</kbd>
          </Row>
          <Row between>
            <span>{t("Switch tabs")}</span>
            <kbd>{t("1-4")}</kbd>
          </Row>
          <Row between>
            <span>{t("Submit form")}</span>
            <kbd>{t("Ctrl+Enter")}</kbd>
          </Row>
          <Row between>
            <span>{t("Close/clear")}</span>
            <kbd>{t("Esc")}</kbd>
          </Row>
          <div>
            <Button onClick={() => setHelpOpen(false)}>{t("Close keyboard shortcuts")}</Button>
          </div>
        </Stack>
      </Dialog>

      <Dialog
        open={undoOpen}
        title={t("Undo Adjustment")}
        onClose={() => setUndoOpen(false)}
        actions={
          <>
            <Button onClick={() => setUndoOpen(false)}>{t("Cancel")}</Button>
            <Button variant="danger" onClick={() => void undoAdjustment()}>{t("Undo")}</Button>
          </>
        }
      >
        <p>{t("Are you sure you want to undo the last adjustment?")}</p>
        {lastAdjustment && (
          <p className="muted">
            <Data>{lastAdjustment.warehouse_name}</Data> · <Data>{lastAdjustment.unit}</Data>{" "}
            <span data-fmt="">{lastAdjustment.quantity}</span>
          </p>
        )}
      </Dialog>

      <Dialog
        open={stopOpen}
        title={t("Stop Timer")}
        onClose={() => setStopOpen(false)}
        actions={
          <>
            <Button onClick={() => setStopOpen(false)}>{t("Cancel")}</Button>
            <Button variant="danger" onClick={() => void stopTimer()}>{t("Stop")}</Button>
          </>
        }
      >
        <p>{t("Stop the active timer?")}</p>
      </Dialog>

      <Dialog
        open={autoLogoutOpen}
        title={t("Auto-logout")}
        onClose={() => {
          setAutoLogoutOpen(false);
          resetInactivity.current();
        }}
        actions={
          <>
            <Button
              onClick={() => {
                setAutoLogoutOpen(false);
                resetInactivity.current();
              }}
            >
              {t("Stay")}
            </Button>
            <Button variant="danger" onClick={() => void logout()}>{t("Logout")}</Button>
          </>
        }
      >
        <p>{t("You have been inactive. Logout now?")}</p>
      </Dialog>
    </Stack>
  );
}

function useNow(ms = 1000): number {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const timer = setInterval(() => setNow(Date.now()), ms);
    return () => clearInterval(timer);
  }, [ms]);
  return now;
}
