import { ok, problem, type MockRoute } from "../../../mock/handle.ts";
import type {
  BarcodeReply,
  KioskItem,
  KioskSettings,
  KioskStatus,
  ProjectList,
  Session,
  StockLevel,
  TimerInfo,
  TimerStatusReply,
  WarehouseList,
  WorkdayStatusReply,
} from "./types/index.ts";

const iso = (offsetSeconds: number) => new Date(Date.now() + offsetSeconds * 1000).toISOString().replace(/\.\d+Z$/, "Z");

function roundQ(value: number): number {
  return Math.round(value * 10000) / 10000;
}

interface StockRow {
  warehouse_id: number;
  stock_item_id: number;
  quantity_on_hand: number;
  quantity_reserved: number;
  location: string | null;
}

export function mock(): MockRoute[] {
  const status: KioskStatus = { enabled: true, allow_camera_scanning: true, auto_logout_minutes: 15 };
  const settings: KioskSettings = { kiosk_allow_camera_scanning: true, kiosk_auto_logout_minutes: 15 };
  const menu = { ui_show_kiosk: true };
  const warehouseRows = [
    { id: 1, name: "Main store", code: "MAIN" },
    { id: 2, name: "Depot", code: "DEPOT" },
  ];
  const projects = [
    { id: 1, name: "Harbour lease", client_name: "Example Client" },
    { id: 2, name: "Pier survey", client_name: "Example Client" },
  ];
  const tasks: Record<number, string> = { 1: "Review annexes", 2: "Draft the handover", 3: "Check the pier" };
  const items: KioskItem[] = [
    { id: 1, sku: "SKU-1", name: "Network cable", barcode: "4006381333931", unit: "pcs", description: "Cat 6 cable", category: "Cables", image_url: null, is_trackable: true },
    { id: 2, sku: "SKU-2", name: "Router", barcode: "4006381333932", unit: "pcs", description: null, category: "Hardware", image_url: null, is_trackable: true },
  ];
  let stock: StockRow[] = [
    { warehouse_id: 1, stock_item_id: 1, quantity_on_hand: 10, quantity_reserved: 2, location: "A-1" },
    { warehouse_id: 2, stock_item_id: 1, quantity_on_hand: 5, quantity_reserved: 0, location: null },
    { warehouse_id: 1, stock_item_id: 2, quantity_on_hand: 3, quantity_reserved: 0, location: "B-2" },
  ];
  let nextMovementId = 100;
  let timer: TimerInfo | null = null;
  let session: Session | null = null;
  let nextSessionId = 20;

  const levelsFor = (itemId: number): StockLevel[] =>
    stock
      .filter((row) => row.stock_item_id === itemId)
      .map((row) => {
        const warehouse = warehouseRows.find((w) => w.id === row.warehouse_id)!;
        return {
          warehouse_id: row.warehouse_id,
          warehouse_name: warehouse.name,
          warehouse_code: warehouse.code,
          quantity_on_hand: row.quantity_on_hand,
          quantity_available: roundQ(row.quantity_on_hand - row.quantity_reserved),
          quantity_reserved: row.quantity_reserved,
          location: row.location,
        };
      });

  const findItem = (id: number) => items.find((item) => item.id === id);
  const findStock = (warehouseId: number, itemId: number) => stock.find((row) => row.warehouse_id === warehouseId && row.stock_item_id === itemId);
  const timerReply = (): TimerStatusReply => ({ active: timer !== null, timer });

  return [
    ["GET", "/api/v1/kiosk/login/people", () =>
      ok({
        enabled: true,
        sso_only: false,
        requires_password: true,
        people: [
          { id: 1, username: "sam", display_name: "Sam Example" },
          { id: 2, username: "alex", display_name: "Alex Example" },
        ],
      })],
    ["POST", "/api/v1/kiosk/login", ({ body }) => {
      const input = body as { username?: string; password?: string };
      if (!input.password) return problem(401, "Invalid username or password");
      return ok({ ok: true, user: { id: 1, username: input.username ?? "sam", name: "Sam Example", is_admin: true } });
    }],
    ["GET", "/api/v1/kiosk/status", () => ok(status)],
    ["GET", "/api/kiosk/settings", () => ok(settings)],
    ["GET", "/api/v1/settings/kiosk", () => ok(menu)],
    ["PUT", "/api/v1/settings/kiosk", ({ body }) => {
      Object.assign(menu, body as Record<string, unknown>);
      return ok(menu);
    }],
    ["GET", "/api/kiosk/warehouses", () => {
      const reply: WarehouseList = { warehouses: warehouseRows };
      return ok(reply);
    }],
    ["GET", "/api/kiosk/projects", () => {
      const reply: ProjectList = { projects };
      return ok(reply);
    }],
    ["POST", "/api/kiosk/barcode-lookup", ({ body }) => {
      const code = String((body as { barcode?: string }).barcode ?? "").trim();
      if (!code) return problem(400, "Barcode required");
      const item = items.find((i) => i.barcode === code) ?? items.find((i) => i.sku.toLowerCase() === code.toLowerCase());
      if (!item) return problem(404, "Item not found");
      const reply: BarcodeReply = { item, stock_levels: levelsFor(item.id) };
      return ok(reply);
    }],
    ["POST", "/api/kiosk/adjust-stock", ({ body }) => {
      const input = body as { stock_item_id?: number; warehouse_id?: number; quantity?: number; reason?: string };
      const itemId = Number(input.stock_item_id ?? 0);
      const warehouseId = Number(input.warehouse_id ?? 0);
      const quantity = Number(input.quantity ?? 0);
      if (!itemId || !warehouseId) return problem(400, "Item and warehouse required");
      if (!Number.isFinite(quantity) || quantity === 0) return problem(400, "Quantity cannot be zero");
      if (Math.abs(quantity) > 1000000) return problem(400, "Quantity is too large. Please contact an administrator.");
      if (!findItem(itemId)) return problem(404, "Item not found or inactive");
      if (!warehouseRows.some((w) => w.id === warehouseId)) return problem(404, "Warehouse not found or inactive");
      let row = findStock(warehouseId, itemId);
      if (!row) {
        row = { warehouse_id: warehouseId, stock_item_id: itemId, quantity_on_hand: 0, quantity_reserved: 0, location: null };
        stock = [...stock, row];
      }
      row.quantity_on_hand = roundQ(row.quantity_on_hand + quantity);
      return ok({ success: true, movement_id: nextMovementId++, new_quantity: row.quantity_on_hand, message: "Stock adjustment recorded successfully" });
    }],
    ["POST", "/api/kiosk/transfer-stock", ({ body }) => {
      const input = body as { stock_item_id?: number; from_warehouse_id?: number; to_warehouse_id?: number; quantity?: number };
      const itemId = Number(input.stock_item_id ?? 0);
      const fromId = Number(input.from_warehouse_id ?? 0);
      const toId = Number(input.to_warehouse_id ?? 0);
      const quantity = Number(input.quantity ?? 0);
      if (!itemId || !fromId || !toId) return problem(400, "Item, source warehouse, and destination warehouse required");
      if (fromId === toId) return problem(400, "Source and destination warehouses must be different");
      if (!Number.isFinite(quantity) || quantity <= 0) return problem(400, "Quantity must be positive");
      if (quantity > 1000000) return problem(400, "Quantity is too large. Please contact an administrator.");
      if (!findItem(itemId)) return problem(404, "Item not found or inactive");
      if (!warehouseRows.some((w) => w.id === fromId)) return problem(404, "Source warehouse not found or inactive");
      if (!warehouseRows.some((w) => w.id === toId)) return problem(404, "Destination warehouse not found or inactive");
      const fromStock = findStock(fromId, itemId);
      if (!fromStock || roundQ(fromStock.quantity_on_hand - fromStock.quantity_reserved) < quantity) {
        return problem(400, "Insufficient stock available");
      }
      fromStock.quantity_on_hand = roundQ(fromStock.quantity_on_hand - quantity);
      let toStock = findStock(toId, itemId);
      if (!toStock) {
        toStock = { warehouse_id: toId, stock_item_id: itemId, quantity_on_hand: 0, quantity_reserved: 0, location: null };
        stock = [...stock, toStock];
      }
      toStock.quantity_on_hand = roundQ(toStock.quantity_on_hand + quantity);
      return ok({ success: true, from_quantity: fromStock.quantity_on_hand, to_quantity: toStock.quantity_on_hand, message: "Stock transfer completed successfully" });
    }],
    ["GET", "/api/kiosk/timer-status", () => ok(timerReply())],
    ["POST", "/api/kiosk/start-timer", ({ body }) => {
      const input = body as { project_id?: number; task_id?: number | null; notes?: string };
      const projectId = Number(input.project_id ?? 0);
      if (!projectId) return problem(400, "Project is required");
      const project = projects.find((p) => p.id === projectId);
      if (!project) return problem(400, "Invalid or inactive project");
      if (timer) return problem(400, "You already have an active timer");
      timer = {
        id: 100,
        project_id: projectId,
        project_name: project.name,
        task_id: input.task_id ?? null,
        task_name: input.task_id ? (tasks[input.task_id] ?? null) : null,
        start_time: iso(0),
        duration_formatted: "00:00:00",
      };
      return ok({ success: true, timer_id: timer.id, message: "Timer started successfully" });
    }],
    ["POST", "/api/kiosk/stop-timer", () => {
      if (!timer) return problem(400, "No active timer");
      timer = null;
      return ok({ success: true, message: "Timer stopped successfully" });
    }],
    ["GET", "/api/kiosk/workday-status", () => {
      const reply: WorkdayStatusReply = { active: session !== null, session };
      return ok(reply);
    }],
    ["POST", "/api/kiosk/start-workday", () => {
      if (session) return problem(400, "You already have an active workday session. End it before starting a new one.", { code: "workday_already_active" });
      session = {
        id: nextSessionId++,
        user_id: 1,
        start_time: iso(0),
        end_time: null,
        duration_seconds: null,
        duration_formatted: "0s",
        current_duration_seconds: 0,
        notes: "Kiosk",
        auto_closed: false,
        auto_close_confirmed_at: null,
        source: "kiosk",
        is_active: true,
        latitude: null,
        longitude: null,
        accuracy_m: null,
        geofence_id: null,
        geofence_status: null,
      };
      return ok({ success: true, session_id: session.id, message: "Workday started" });
    }],
    ["POST", "/api/kiosk/end-workday", () => {
      if (!session) return problem(400, "No active workday session", { code: "no_active_workday" });
      session = null;
      return ok({ success: true, message: "Workday ended" });
    }],
  ];
}
