// The pretend program for this area: used by `npm run dev`, the walk and tests.
import { ok, paged, problem, type MockRoute } from "../../../mock/handle.ts";
import type {
  Dashboard,
  ItemDetail,
  ItemSearchRow,
  LotGroup,
  LowStockReport,
  Movement,
  MovementHistoryReport,
  Pagination,
  PurchaseOrder,
  PurchaseOrderItem,
  Reservation,
  StockItem,
  StockLevel,
  Supplier,
  SupplierStockItem,
  TransferRow,
  TurnoverReport,
  ValuationReport,
  Warehouse,
  WarehouseStockRow,
} from "./types/index.ts";

const now = "2026-03-04T10:00:00Z";

function dec(value: unknown, fallback = 0): number {
  if (typeof value === "number") return value;
  if (typeof value === "string" && value.trim() !== "") {
    const n = Number(value.replace(",", "."));
    return Number.isFinite(n) ? n : fallback;
  }
  return fallback;
}

function optDec(value: unknown): number | null {
  if (value === null || value === undefined || value === "") return null;
  const n = dec(value, NaN);
  return Number.isFinite(n) ? n : null;
}

function optId(value: unknown): number | null {
  if (value === null || value === undefined || value === "") return null;
  const n = Number(value);
  return Number.isFinite(n) ? n : null;
}

function text(value: unknown): string | null {
  if (typeof value !== "string") return null;
  const t = value.trim();
  return t === "" ? null : t;
}

function bodyOf(body: unknown): Record<string, unknown> {
  return body && typeof body === "object" ? (body as Record<string, unknown>) : {};
}

function pager(page: number, perPage: number, total: number): Pagination {
  const pages = Math.max(1, Math.ceil(total / Math.max(perPage, 1)));
  return {
    page,
    per_page: perPage,
    total,
    pages,
    has_next: page < pages,
    has_prev: page > 1,
    next_page: page < pages ? page + 1 : null,
    prev_page: page > 1 ? page - 1 : null,
  };
}

export function mock(): MockRoute[] {
  let warehouses: Warehouse[] = [
    { id: 1, name: "Main Warehouse", code: "WH1", address: "1 Dock Road", contact_person: "Sam Example", contact_email: "store@example.test", contact_phone: "555-0100", is_active: true, notes: null, created_at: now, updated_at: now, created_by: 1 },
    { id: 2, name: "Secondary Storage", code: "WH2", address: null, contact_person: null, contact_email: null, contact_phone: null, is_active: true, notes: null, created_at: now, updated_at: now, created_by: 1 },
  ];
  const baseItems: StockItem[] = [
    { id: 1, sku: "LAP-001", name: "Laptop", description: "Office laptop", category: "Electronics", unit: "pcs", default_cost: 400, default_price: 900, currency_code: "EUR", barcode: "4006381333931", is_active: true, is_trackable: true, reorder_point: 5, reorder_quantity: 10, supplier: null, supplier_sku: null, image_url: null, notes: null, created_at: now, updated_at: now, created_by: 1, total_quantity_on_hand: 0, total_quantity_reserved: 0, total_quantity_available: 0, is_low_stock: false },
    { id: 2, sku: "MON-01", name: "Monitor", description: null, category: "Electronics", unit: "pcs", default_cost: 120, default_price: 250, currency_code: "EUR", barcode: "4006381333932", is_active: true, is_trackable: true, reorder_point: 2, reorder_quantity: 5, supplier: null, supplier_sku: null, image_url: null, notes: null, created_at: now, updated_at: now, created_by: 1, total_quantity_on_hand: 0, total_quantity_reserved: 0, total_quantity_available: 0, is_low_stock: false },
    { id: 3, sku: "INSTALL", name: "Installation", description: "On-site installation", category: "Services", unit: "hour", default_cost: 30, default_price: 75, currency_code: "EUR", barcode: null, is_active: true, is_trackable: false, reorder_point: null, reorder_quantity: null, supplier: null, supplier_sku: null, image_url: null, notes: null, created_at: now, updated_at: now, created_by: 1, total_quantity_on_hand: null, total_quantity_reserved: null, total_quantity_available: null, is_low_stock: false },
  ];
  let items: StockItem[] = baseItems.map((item) => ({ ...item }));
  const levels: { warehouse_id: number; stock_item_id: number; quantity_on_hand: number; quantity_reserved: number; location: string | null }[] = [
    { warehouse_id: 1, stock_item_id: 1, quantity_on_hand: 12, quantity_reserved: 2, location: "A1" },
    { warehouse_id: 2, stock_item_id: 1, quantity_on_hand: 3, quantity_reserved: 0, location: null },
    { warehouse_id: 1, stock_item_id: 2, quantity_on_hand: 1, quantity_reserved: 0, location: "B2" },
  ];
  const suppliers: Supplier[] = [
    { id: 1, code: "SUP-1", name: "Parts Ltd", description: null, contact_person: "Alex Example", email: "orders@example.test", phone: "555-0110", address: "2 Supply Way", website: null, tax_id: "VAT1", payment_terms: "Net 30", currency_code: "EUR", is_active: true, notes: null, created_at: now, updated_at: now, created_by: 1 },
    { id: 2, code: "SUP-2", name: "Office Depot", description: null, contact_person: null, email: null, phone: null, address: null, website: null, tax_id: null, payment_terms: null, currency_code: "EUR", is_active: true, notes: null, created_at: now, updated_at: now, created_by: 1 },
  ];
  const links: SupplierStockItem[] = [
    { id: 1, supplier_id: 1, stock_item_id: 1, supplier_sku: "P-LAP", supplier_name: null, unit_cost: 390, currency_code: "EUR", minimum_order_quantity: 1, lead_time_days: 5, is_preferred: true, is_active: true, notes: null, created_at: now, updated_at: now, supplier_code: "SUP-1", supplier_company: "Parts Ltd", stock_item: null },
    { id: 2, supplier_id: 2, stock_item_id: 2, supplier_sku: "P-MON", supplier_name: null, unit_cost: 115, currency_code: "EUR", minimum_order_quantity: 2, lead_time_days: 3, is_preferred: true, is_active: true, notes: null, created_at: now, updated_at: now, supplier_code: "SUP-2", supplier_company: "Office Depot", stock_item: null },
  ];
  let movements: Movement[] = [
    { id: 1, movement_type: "purchase", stock_item_id: 1, warehouse_id: 1, quantity: 12, reference_type: "purchase_order", reference_id: 2, unit_cost: 400, reason: "Purchase Order PO-20260301-0002", notes: null, moved_by: 1, moved_at: "2026-03-01T09:00:00Z", stock_item_name: "Laptop", stock_item_sku: "LAP-001", warehouse_code: "WH1", warehouse_name: "Main Warehouse", moved_by_username: "sam", is_devalued: false, average_cost: 400 },
    { id: 2, movement_type: "purchase", stock_item_id: 2, warehouse_id: 1, quantity: 8, reference_type: null, reference_id: null, unit_cost: 120, reason: "Stock count", notes: null, moved_by: 1, moved_at: "2026-03-02T09:00:00Z", stock_item_name: "Monitor", stock_item_sku: "MON-01", warehouse_code: "WH1", warehouse_name: "Main Warehouse", moved_by_username: "sam", is_devalued: false, average_cost: 120 },
    { id: 3, movement_type: "sale", stock_item_id: 1, warehouse_id: 2, quantity: -2, reference_type: "invoice", reference_id: 7, unit_cost: null, reason: "Invoice INV-1001", notes: null, moved_by: 1, moved_at: "2026-03-03T11:00:00Z", stock_item_name: "Laptop", stock_item_sku: "LAP-001", warehouse_code: "WH2", warehouse_name: "Secondary Storage", moved_by_username: "sam", is_devalued: false, average_cost: 400 },
  ];
  const reservations: Reservation[] = [
    { id: 1, stock_item_id: 1, warehouse_id: 1, quantity: 2, reservation_type: "invoice", reservation_id: 8, status: "reserved", expires_at: "2026-04-03T10:00:00Z", reserved_by: 1, reserved_at: "2026-03-04T09:00:00Z", fulfilled_at: null, cancelled_at: null, notes: "Invoice line 1", is_expired: false, stock_item_name: "Laptop", stock_item_sku: "LAP-001", warehouse_code: "WH1", warehouse_name: "Main Warehouse" },
    { id: 2, stock_item_id: 2, warehouse_id: 1, quantity: 1, reservation_type: "quote", reservation_id: 3, status: "fulfilled", expires_at: null, reserved_by: 1, reserved_at: "2026-03-01T09:00:00Z", fulfilled_at: "2026-03-02T09:00:00Z", cancelled_at: null, notes: null, is_expired: false, stock_item_name: "Monitor", stock_item_sku: "MON-01", warehouse_code: "WH1", warehouse_name: "Main Warehouse" },
  ];
  const orderItem = (poId: number, id: number, description: string, stockItemId: number | null, ordered: number, received: number, cost: number): PurchaseOrderItem => ({
    id, purchase_order_id: poId, stock_item_id: stockItemId, supplier_stock_item_id: null, description, supplier_sku: null, quantity_ordered: ordered, quantity_received: received, unit_cost: cost, line_total: Math.round(ordered * cost * 100) / 100, currency_code: "EUR", warehouse_id: 1, notes: null, created_at: now, updated_at: now, stock_item_sku: stockItemId === 1 ? "LAP-001" : null, stock_item_name: stockItemId === 1 ? "Laptop" : null,
  });
  let orders: PurchaseOrder[] = [
    { id: 1, po_number: "PO-20260304-0001", supplier_id: 1, project_id: null, supplier_name: "Parts Ltd", supplier_code: "SUP-1", status: "draft", order_date: "2026-03-04", expected_delivery_date: "2026-03-10", received_date: null, subtotal: 800, tax_amount: 0, shipping_cost: 20, total_amount: 820, currency_code: "EUR", notes: "Deliver to the back door.", internal_notes: "Check the warranty.", created_at: now, updated_at: now, created_by: 1, items: [orderItem(1, 1, "Laptop", 1, 2, 0, 400)] },
    { id: 2, po_number: "PO-20260301-0002", supplier_id: 1, project_id: null, supplier_name: "Parts Ltd", supplier_code: "SUP-1", status: "received", order_date: "2026-03-01", expected_delivery_date: null, received_date: "2026-03-01", subtotal: 4800, tax_amount: 0, shipping_cost: 0, total_amount: 4800, currency_code: "EUR", notes: null, internal_notes: null, created_at: now, updated_at: now, created_by: 1, items: [orderItem(2, 2, "Laptop", 1, 12, 12, 400)] },
  ];
  let transfers: TransferRow[] = [
    { reference_id: 1001, moved_at: "2026-03-02T12:00:00Z", stock_item_id: 1, from_warehouse_id: 1, to_warehouse_id: 2, quantity: 3, notes: "Balance stock", movement_ids: [4, 5], stock_item_name: "Laptop", stock_item_sku: "LAP-001", from_warehouse_code: "WH1", from_warehouse_name: "Main Warehouse", to_warehouse_code: "WH2", to_warehouse_name: "Secondary Storage", moved_by_username: "sam" },
  ];
  const settings: Record<string, unknown> = {
    ui_show_inventory: true,
    inventory_auto_reserve_on_invoice: false,
    inventory_require_approval_for_adjustments: false,
    inventory_auto_reserve_on_quote_sent: false,
    inventory_quote_reservation_expiry_days: 30,
    inventory_reduce_on_invoice_sent: true,
    inventory_reduce_on_invoice_paid: false,
  };

  const totals = (item: StockItem): StockItem => {
    if (!item.is_trackable) return { ...item, total_quantity_on_hand: null, total_quantity_reserved: null, total_quantity_available: null, is_low_stock: false };
    const rows = levels.filter((l) => l.stock_item_id === item.id);
    const onHand = rows.reduce((sum, r) => sum + r.quantity_on_hand, 0);
    const reserved = rows.reduce((sum, r) => sum + r.quantity_reserved, 0);
    const low = item.reorder_point !== null && rows.some((r) => r.quantity_on_hand < (item.reorder_point ?? 0));
    return { ...item, total_quantity_on_hand: onHand, total_quantity_reserved: reserved, total_quantity_available: onHand - reserved, is_low_stock: low };
  };
  const itemById = (id: number) => items.find((i) => i.id === id);
  const warehouseById = (id: number) => warehouses.find((w) => w.id === id);
  const levelRows = (filter?: { warehouse_id?: number | null; stock_item_id?: number | null; category?: string | null; low_stock?: boolean }): StockLevel[] =>
    levels
      .filter((l) => !filter?.warehouse_id || l.warehouse_id === filter.warehouse_id)
      .filter((l) => !filter?.stock_item_id || l.stock_item_id === filter.stock_item_id)
      .filter((l) => {
        const item = itemById(l.stock_item_id);
        return item !== undefined && (!filter?.category || item.category === filter.category);
      })
      .filter((l) => {
        if (!filter?.low_stock) return true;
        const item = itemById(l.stock_item_id);
        return item !== undefined && item.reorder_point !== null && l.quantity_on_hand < item.reorder_point;
      })
      .map((l) => {
        const warehouse = warehouseById(l.warehouse_id) ?? warehouses[0]!;
        const item = totals(itemById(l.stock_item_id) ?? items[0]!);
        return {
          warehouse,
          stock_item: item,
          quantity_on_hand: l.quantity_on_hand,
          quantity_reserved: l.quantity_reserved,
          quantity_available: l.quantity_on_hand - l.quantity_reserved,
          location: l.location,
        };
      });
  const lowStock = (): LowStockReport => ({
    items: levels
      .flatMap((l) => {
        const item = itemById(l.stock_item_id);
        if (!item || !item.is_trackable || item.reorder_point === null || l.quantity_on_hand >= item.reorder_point) return [];
        const warehouse = warehouseById(l.warehouse_id);
        return [{ item_id: item.id, item_sku: item.sku, item_name: item.name, warehouse_id: l.warehouse_id, warehouse_code: warehouse?.code ?? null, warehouse_name: warehouse?.name ?? null, quantity_on_hand: l.quantity_on_hand, reorder_point: item.reorder_point, reorder_quantity: item.reorder_quantity ?? 0, shortfall: item.reorder_point - l.quantity_on_hand }];
      }),
  });
  const valuation = (query: URLSearchParams): ValuationReport => {
    const warehouseId = optId(query.get("warehouse_id"));
    const category = query.get("category") || null;
    const currency = query.get("currency_code") || null;
    const rows = levelRows({ warehouse_id: warehouseId, category }).filter((row) => row.quantity_on_hand > 0 && row.stock_item.is_trackable && (!currency || row.stock_item.currency_code === currency));
    const byWarehouse: ValuationReport["by_warehouse"] = {};
    const byCategory: ValuationReport["by_category"] = {};
    let total = 0;
    const itemDetails = rows.map((row) => {
      const value = Math.round(row.quantity_on_hand * (row.stock_item.default_cost ?? 0) * 100) / 100;
      total += value;
      const wk = `${row.warehouse.name} (${row.warehouse.code})`;
      byWarehouse[wk] = byWarehouse[wk] ?? { warehouse_id: row.warehouse.id, warehouse_name: row.warehouse.name, warehouse_code: row.warehouse.code, value: 0, currency: row.stock_item.currency_code };
      byWarehouse[wk].value += value;
      const ck = row.stock_item.category ?? "Uncategorized";
      byCategory[ck] = byCategory[ck] ?? { category: ck, value: 0, currency: row.stock_item.currency_code };
      byCategory[ck].value += value;
      return { item_id: row.stock_item.id, sku: row.stock_item.sku, name: row.stock_item.name, category: row.stock_item.category, warehouse_id: row.warehouse.id, warehouse_name: row.warehouse.name, warehouse_code: row.warehouse.code, quantity: row.quantity_on_hand, cost: row.stock_item.default_cost ?? 0, value, currency: row.stock_item.currency_code };
    });
    return { total_value: Math.round(total * 100) / 100, by_warehouse: byWarehouse, by_category: byCategory, item_details: itemDetails, currency: currency ?? "EUR", warehouse_id: warehouseId, category };
  };
  const itemDetail = (id: number): ItemDetail | null => {
    const item = itemById(id);
    if (!item) return null;
    const stock = levels.filter((l) => l.stock_item_id === id);
    const lots: LotGroup[] = item.is_trackable
      ? stock.filter((l) => l.quantity_on_hand > 0).map((l) => {
          const w = warehouseById(l.warehouse_id)!;
          const cost = item.default_cost ?? 0;
          return { warehouse_id: w.id, warehouse_code: w.code, warehouse_name: w.name, lots: [{ quantity: l.quantity_on_hand, unit_cost: cost, lot_type: "normal", devaluation_percentage: null, is_devalued: false, created_at: now }], total_quantity: l.quantity_on_hand, total_value: l.quantity_on_hand * cost };
        })
      : [];
    return {
      item: totals(item),
      suppliers: links.filter((l) => l.stock_item_id === id && l.is_active),
      stock_levels: levelRows({ stock_item_id: id }),
      lots,
      recent_movements: movements.filter((m) => m.stock_item_id === id).slice(0, 20),
      active_reservations: reservations.filter((r) => r.stock_item_id === id && r.status === "reserved"),
    };
  };
  const adjustLevel = (warehouseId: number, itemId: number, quantity: number, reservedChange = 0) => {
    let level = levels.find((l) => l.warehouse_id === warehouseId && l.stock_item_id === itemId);
    if (!level) {
      level = { warehouse_id: warehouseId, stock_item_id: itemId, quantity_on_hand: 0, quantity_reserved: 0, location: null };
      levels.push(level);
    }
    level.quantity_on_hand = Math.max(0, level.quantity_on_hand + quantity);
    level.quantity_reserved = Math.max(0, level.quantity_reserved + reservedChange);
    return level;
  };
  const stockRow = (warehouseId: number, itemId: number): WarehouseStockRow => {
    const level = levels.find((l) => l.warehouse_id === warehouseId && l.stock_item_id === itemId);
    const onHand = level?.quantity_on_hand ?? 0;
    const reserved = level?.quantity_reserved ?? 0;
    return { id: level ? levels.indexOf(level) + 1 : 99, warehouse_id: warehouseId, stock_item_id: itemId, quantity_on_hand: onHand, quantity_reserved: reserved, quantity_available: onHand - reserved, location: level?.location ?? null, last_counted_at: null, last_counted_by: null, created_at: now, updated_at: now };
  };
  function applyItemEdit(item: StockItem, input: Record<string, unknown>) {
    if (text(input.sku)) item.sku = String(input.sku).trim().toUpperCase();
    if (text(input.name)) item.name = String(input.name).trim();
    if ("description" in input) item.description = text(input.description);
    if ("category" in input) item.category = text(input.category);
    if ("unit" in input) item.unit = text(input.unit) ?? "pcs";
    if ("currency_code" in input) item.currency_code = String(input.currency_code ?? "EUR").toUpperCase();
    if ("barcode" in input) item.barcode = text(input.barcode);
    if ("default_cost" in input) item.default_cost = optDec(input.default_cost);
    if ("default_price" in input) item.default_price = optDec(input.default_price);
    if ("reorder_point" in input) item.reorder_point = optDec(input.reorder_point);
    if ("reorder_quantity" in input) item.reorder_quantity = optDec(input.reorder_quantity);
    if ("supplier" in input) item.supplier = text(input.supplier);
    if ("supplier_sku" in input) item.supplier_sku = text(input.supplier_sku);
    if ("image_url" in input) item.image_url = text(input.image_url);
    if ("notes" in input) item.notes = text(input.notes);
    if ("is_active" in input) item.is_active = Boolean(input.is_active);
    if ("is_trackable" in input) item.is_trackable = Boolean(input.is_trackable);
  }
  const movementFromBody = (body: Record<string, unknown>, forcedType?: string): Movement => {
    const itemId = Number(body.stock_item_id);
    const warehouseId = Number(body.warehouse_id);
    const movementType = forcedType ?? String(body.movement_type ?? "adjustment");
    const quantity = movementType === "devaluation" ? 0 : dec(body.quantity);
    const item = itemById(itemId);
    const warehouse = warehouseById(warehouseId);
    const id = Math.max(0, ...movements.map((m) => m.id)) + 1;
    const movement: Movement = {
      id,
      movement_type: movementType,
      stock_item_id: itemId,
      warehouse_id: warehouseId,
      quantity,
      reference_type: text(body.reference_type),
      reference_id: optId(body.reference_id),
      unit_cost: optDec(body.unit_cost),
      reason: text(body.reason) ?? (movementType === "adjustment" ? "Stock adjustment" : null),
      notes: text(body.notes),
      moved_by: 1,
      moved_at: now,
      stock_item_name: item?.name ?? null,
      stock_item_sku: item?.sku ?? null,
      warehouse_code: warehouse?.code ?? null,
      warehouse_name: warehouse?.name ?? null,
      moved_by_username: "sam",
      is_devalued: movementType === "devaluation",
      average_cost: optDec(body.unit_cost),
    };
    if (quantity !== 0) adjustLevel(warehouseId, itemId, quantity);
    movements = [movement, ...movements];
    return movement;
  };
  const nextId = <T extends { id: number }>(list: T[]) => Math.max(0, ...list.map((x) => x.id)) + 1;

  return [
    // Choices and settings.
    ["GET", "/api/v1/inventory/choices", () => {
      const itemRows: ItemSearchRow[] = items.filter((i) => i.is_active).map((i) => ({ id: i.id, sku: i.sku, name: i.name, default_price: i.default_price, default_cost: i.default_cost, unit: i.unit, description: i.description, is_trackable: i.is_trackable, currency_code: i.currency_code }));
      const categories = [...new Set(items.map((i) => i.category).filter((c): c is string => Boolean(c)))].sort();
      const currencies = [...new Set(items.map((i) => i.currency_code))].sort();
      return ok({ categories, currencies, items: itemRows, suppliers: suppliers.filter((s) => s.is_active).map((s) => ({ id: s.id, code: s.code, name: s.name })), warehouses: warehouses.filter((w) => w.is_active).map((w) => ({ id: w.id, code: w.code, name: w.name })), projects: [] });
    }],
    ["GET", "/api/v1/settings/inventory", () => ok({ ui_show_inventory: settings.ui_show_inventory })],
    ["PUT", "/api/v1/settings/inventory", ({ body }) => {
      Object.assign(settings, bodyOf(body));
      return ok({ ok: true });
    }],
    ["GET", "/api/v1/settings/inventory_settings", () => ok({ ...settings, ui_show_inventory: undefined })],
    ["PUT", "/api/v1/settings/inventory_settings", ({ body }) => {
      Object.assign(settings, bodyOf(body));
      return ok({ ok: true });
    }],

    // Stock items.
    ["GET", "/api/v1/inventory/items", ({ query }) => {
      const q = (query.get("q") ?? query.get("search") ?? "").toLowerCase();
      const category = query.get("category") ?? "";
      const includeInactive = query.get("active") === "false" || query.get("active_only") === "false";
      const lowOnly = query.get("low_stock") === "true";
      const rows = items
        .map(totals)
        .filter((item) => includeInactive || item.is_active)
        .filter((item) => !category || item.category === category)
        .filter((item) => !lowOnly || item.is_low_stock)
        .filter((item) => !q || item.name.toLowerCase().includes(q) || item.sku.toLowerCase().includes(q) || (item.barcode ?? "").toLowerCase().includes(q));
      return ok(paged(rows, query));
    }],
    ["GET", "/api/v1/inventory/items/:id", ({ params }) => {
      const detail = itemDetail(Number(params.id));
      return detail ? ok(detail) : problem(404, "Stock item not found");
    }],
    ["POST", "/api/v1/inventory/items", ({ body }) => {
      const input = bodyOf(body);
      const id = nextId(items);
      const item: StockItem = { id, sku: String(input.sku ?? "").trim().toUpperCase(), name: String(input.name ?? "").trim(), description: text(input.description), category: text(input.category), unit: text(input.unit) ?? "pcs", default_cost: optDec(input.default_cost), default_price: optDec(input.default_price), currency_code: String(input.currency_code ?? "EUR").toUpperCase(), barcode: text(input.barcode), is_active: input.is_active !== false, is_trackable: input.is_trackable !== false, reorder_point: optDec(input.reorder_point), reorder_quantity: optDec(input.reorder_quantity), supplier: text(input.supplier), supplier_sku: text(input.supplier_sku), image_url: text(input.image_url), notes: text(input.notes), created_at: now, updated_at: now, created_by: 1, total_quantity_on_hand: 0, total_quantity_reserved: 0, total_quantity_available: 0, is_low_stock: false };
      items.push(item);
      const inputLinks = Array.isArray(input.suppliers) ? (input.suppliers as Record<string, unknown>[]) : [];
      for (const l of inputLinks) {
        const sid = optId(l.supplier_id);
        if (sid === null) continue;
        const supplier = suppliers.find((s) => s.id === sid);
        links.push({ id: nextId(links), supplier_id: sid, stock_item_id: id, supplier_sku: text(l.supplier_sku), supplier_name: text(l.supplier_name), unit_cost: optDec(l.unit_cost), currency_code: item.currency_code, minimum_order_quantity: optDec(l.minimum_order_quantity), lead_time_days: optId(l.lead_time_days), is_preferred: Boolean(l.is_preferred), is_active: true, notes: text(l.notes), created_at: now, updated_at: now, supplier_code: supplier?.code ?? null, supplier_company: supplier?.name ?? null, stock_item: null });
      }
      return ok({ message: "Stock item created successfully", item: totals(item) }, 201);
    }],
    ["PUT", "/api/v1/inventory/items/:id", ({ params, body }) => {
      const item = itemById(Number(params.id));
      if (!item) return problem(404, "Stock item not found");
      applyItemEdit(item, bodyOf(body));
      const input = bodyOf(body);
      if (Array.isArray(input.suppliers)) {
        const keep = (input.suppliers as Record<string, unknown>[]).map((l) => optId(l.id)).filter((id): id is number => id !== null);
        for (const link of links) {
          if (link.stock_item_id === item.id && !keep.includes(link.id)) link.is_active = false;
        }
        for (const l of input.suppliers as Record<string, unknown>[]) {
          const sid = optId(l.supplier_id);
          if (sid === null) continue;
          const existing = links.find((x) => x.stock_item_id === item.id && x.id === optId(l.id));
          const supplier = suppliers.find((s) => s.id === sid);
          if (existing) {
            existing.supplier_id = sid;
            existing.supplier_sku = text(l.supplier_sku);
            existing.unit_cost = optDec(l.unit_cost);
            existing.minimum_order_quantity = optDec(l.minimum_order_quantity);
            existing.lead_time_days = optId(l.lead_time_days);
            existing.is_preferred = Boolean(l.is_preferred);
            existing.is_active = true;
            existing.supplier_company = supplier?.name ?? null;
          } else {
            links.push({ id: nextId(links), supplier_id: sid, stock_item_id: item.id, supplier_sku: text(l.supplier_sku), supplier_name: text(l.supplier_name), unit_cost: optDec(l.unit_cost), currency_code: item.currency_code, minimum_order_quantity: optDec(l.minimum_order_quantity), lead_time_days: optId(l.lead_time_days), is_preferred: Boolean(l.is_preferred), is_active: true, notes: text(l.notes), created_at: now, updated_at: now, supplier_code: supplier?.code ?? null, supplier_company: supplier?.name ?? null, stock_item: null });
          }
        }
      }
      return ok({ message: "Stock item updated successfully", item: totals(item) });
    }],
    ["PATCH", "/api/v1/inventory/items/:id", ({ params, body }) => {
      const item = itemById(Number(params.id));
      if (!item) return problem(404, "Stock item not found");
      applyItemEdit(item, bodyOf(body));
      return ok({ message: "Stock item updated successfully", item: totals(item) });
    }],
    ["DELETE", "/api/v1/inventory/items/:id", ({ params, query }) => {
      const id = Number(params.id);
      const hard = query.get("hard") === "true";
      if (hard) {
        items = items.filter((i) => i.id !== id);
        return ok({ message: "Stock item deleted successfully" });
      }
      const item = itemById(id);
      if (!item) return problem(404, "Stock item not found");
      item.is_active = false;
      return ok({ message: "Stock item deactivated successfully", item: totals(item) });
    }],

    // Warehouses.
    ["GET", "/api/v1/inventory/warehouses", ({ query }) => {
      const q = (query.get("q") ?? query.get("search") ?? "").toLowerCase();
      const includeInactive = query.get("active") === "false" || query.get("active_only") === "false";
      const rows = warehouses
        .filter((w) => includeInactive || w.is_active)
        .filter((w) => !q || w.name.toLowerCase().includes(q) || w.code.toLowerCase().includes(q));
      return ok(paged(rows, query));
    }],
    ["GET", "/api/v1/inventory/warehouses/:id", ({ params }) => {
      const warehouse = warehouseById(Number(params.id));
      return warehouse ? ok({ warehouse }) : problem(404, "Warehouse not found");
    }],
    ["POST", "/api/v1/inventory/warehouses", ({ body }) => {
      const input = bodyOf(body);
      const id = nextId(warehouses);
      const warehouse: Warehouse = { id, name: String(input.name ?? "").trim(), code: String(input.code ?? "").trim().toUpperCase(), address: text(input.address), contact_person: text(input.contact_person), contact_email: text(input.contact_email), contact_phone: text(input.contact_phone), is_active: input.is_active !== false, notes: text(input.notes), created_at: now, updated_at: now, created_by: 1 };
      warehouses.push(warehouse);
      return ok({ message: "Warehouse created successfully", warehouse }, 201);
    }],
    ["PUT", "/api/v1/inventory/warehouses/:id", ({ params, body }) => {
      const warehouse = warehouseById(Number(params.id));
      if (!warehouse) return problem(404, "Warehouse not found");
      const input = bodyOf(body);
      if (text(input.code)) warehouse.code = String(input.code).trim().toUpperCase();
      if (text(input.name)) warehouse.name = String(input.name).trim();
      if ("address" in input) warehouse.address = text(input.address);
      if ("contact_person" in input) warehouse.contact_person = text(input.contact_person);
      if ("contact_email" in input) warehouse.contact_email = text(input.contact_email);
      if ("contact_phone" in input) warehouse.contact_phone = text(input.contact_phone);
      if ("notes" in input) warehouse.notes = text(input.notes);
      if ("is_active" in input) warehouse.is_active = Boolean(input.is_active);
      return ok({ message: "Warehouse updated successfully", warehouse });
    }],
    ["DELETE", "/api/v1/inventory/warehouses/:id", ({ params, query }) => {
      const id = Number(params.id);
      if (query.get("hard") === "true") {
        if (levels.some((l) => l.warehouse_id === id)) return problem(400, "Cannot delete warehouse with existing stock. Transfer or remove stock first, or omit hard=true to deactivate.");
        warehouses = warehouses.filter((w) => w.id !== id);
        return ok({ message: "Warehouse deleted successfully" });
      }
      const warehouse = warehouseById(id);
      if (!warehouse) return problem(404, "Warehouse not found");
      warehouse.is_active = false;
      return ok({ message: "Warehouse deactivated successfully", warehouse });
    }],

    // Stock levels.
    ["GET", "/api/v1/inventory/stock-levels", ({ query }) => {
      const rows = levelRows({
        warehouse_id: optId(query.get("warehouse_id")),
        stock_item_id: optId(query.get("stock_item_id") ?? query.get("item_id")),
        category: query.get("category") || null,
        low_stock: query.get("low_stock") === "true",
      });
      const result = paged(rows, query);
      return ok({ ...result, stock_levels: result.items });
    }],

    // Movements.
    ["GET", "/api/v1/inventory/movements", ({ query }) => {
      const rows = movements
        .filter((m) => !query.get("warehouse_id") || m.warehouse_id === Number(query.get("warehouse_id")))
        .filter((m) => !(query.get("item_id") ?? query.get("stock_item_id")) || m.stock_item_id === Number(query.get("item_id") ?? query.get("stock_item_id")))
        .filter((m) => !(query.get("type") ?? query.get("movement_type")) || m.movement_type === (query.get("type") ?? query.get("movement_type")))
        .filter((m) => !query.get("reference_type") || m.reference_type === query.get("reference_type"))
        .filter((m) => !query.get("date_from") || m.moved_at.slice(0, 10) >= query.get("date_from")!)
        .filter((m) => !query.get("date_to") || m.moved_at.slice(0, 10) <= query.get("date_to")!);
      return ok(paged(rows, query));
    }],
    ["POST", "/api/v1/inventory/movements", ({ body }) => {
      const input = bodyOf(body);
      const movement = movementFromBody(input);
      const warehouseId = Number(input.warehouse_id);
      const itemId = Number(input.stock_item_id);
      const message = movement.movement_type === "return" && input.devalue_enabled ? "Return movement recorded successfully with devaluation applied" : movement.movement_type === "waste" && input.devalue_enabled ? "Waste movement recorded successfully with devaluation applied" : movement.movement_type === "devaluation" ? "Stock devaluation recorded successfully" : "Stock movement recorded successfully";
      return ok({ message, movement, updated_stock: stockRow(warehouseId, itemId) }, 201);
    }],
    ["POST", "/api/v1/inventory/adjustments", ({ body }) => {
      const movement = movementFromBody(bodyOf(body), "adjustment");
      return ok({ message: "Stock adjustment recorded successfully", movement }, 201);
    }],

    // Transfers.
    ["GET", "/api/v1/inventory/transfers", ({ query }) => {
      const rows = transfers
        .filter((t) => !query.get("date_from") || (t.moved_at ?? "").slice(0, 10) >= query.get("date_from")!)
        .filter((t) => !query.get("date_to") || (t.moved_at ?? "").slice(0, 10) <= query.get("date_to")!);
      const result = paged(rows, query);
      return ok({ ...result, transfers: result.items });
    }],
    ["GET", "/api/v1/inventory/transfers/:reference_id", ({ params }) => {
      const row = transfers.find((t) => t.reference_id === Number(params.reference_id));
      if (!row) return problem(404, "Transfer not found");
      return ok({ transfer: { ...row, movements: [] } });
    }],
    ["POST", "/api/v1/inventory/transfers", ({ body }) => {
      const input = bodyOf(body);
      const itemId = Number(input.stock_item_id);
      const fromId = Number(input.from_warehouse_id);
      const toId = Number(input.to_warehouse_id);
      const quantity = dec(input.quantity);
      if (fromId === toId) return problem(400, "Source and destination warehouses must be different");
      const source = levels.find((l) => l.warehouse_id === fromId && l.stock_item_id === itemId);
      if (!source || source.quantity_on_hand - source.quantity_reserved < quantity) return problem(400, "Insufficient stock available in source warehouse");
      adjustLevel(fromId, itemId, -quantity);
      adjustLevel(toId, itemId, quantity);
      const item = itemById(itemId);
      const from = warehouseById(fromId);
      const to = warehouseById(toId);
      const referenceId = Math.max(1000, ...transfers.map((t) => t.reference_id)) + 1;
      transfers = [{ reference_id: referenceId, moved_at: now, stock_item_id: itemId, from_warehouse_id: fromId, to_warehouse_id: toId, quantity, notes: text(input.notes), movement_ids: [], stock_item_name: item?.name ?? null, stock_item_sku: item?.sku ?? null, from_warehouse_code: from?.code ?? null, from_warehouse_name: from?.name ?? null, to_warehouse_code: to?.code ?? null, to_warehouse_name: to?.name ?? null, moved_by_username: "sam" }, ...transfers];
      return ok({ message: "Stock transfer completed successfully", reference_id: referenceId, transfers: [] }, 201);
    }],

    // Reports.
    ["GET", "/api/v1/inventory/reports/valuation", ({ query }) => ok(valuation(query))],
    ["GET", "/api/v1/inventory/reports/movement-history", ({ query }) => {
      const rows = movements
        .filter((m) => !query.get("warehouse_id") || m.warehouse_id === Number(query.get("warehouse_id")))
        .filter((m) => !query.get("item_id") || m.stock_item_id === Number(query.get("item_id")))
        .filter((m) => !query.get("movement_type") || m.movement_type === query.get("movement_type"))
        .filter((m) => !query.get("date_from") || m.moved_at.slice(0, 10) >= query.get("date_from")!)
        .filter((m) => !query.get("date_to") || m.moved_at.slice(0, 10) <= query.get("date_to")!)
        .map((m) => ({ id: m.id, date: m.moved_at, item_id: m.stock_item_id, item_sku: m.stock_item_sku, item_name: m.stock_item_name, warehouse_id: m.warehouse_id, warehouse_name: m.warehouse_name, quantity: m.quantity, type: m.movement_type, reference: m.reference_type && m.reference_id ? `${m.reference_type}#${m.reference_id}` : m.reference_type, notes: m.notes, unit_cost: m.unit_cost, reason: m.reason, moved_by_username: m.moved_by_username, is_devalued: m.is_devalued }));
      const page = Number(query.get("page") ?? 1);
      const perPage = Number(query.get("per_page") ?? 25);
      const total = rows.length;
      const slice = rows.slice((page - 1) * perPage, page * perPage);
      const report: MovementHistoryReport = { movements: slice, total_movements: total, pagination: pager(page, perPage, total) };
      return ok(report);
    }],
    ["GET", "/api/v1/inventory/reports/turnover", ({ query }) => {
      const start = query.get("start_date") ? `${query.get("start_date")}T00:00:00Z` : "2026-01-01T00:00:00Z";
      const end = query.get("end_date") ? `${query.get("end_date")}T23:59:59Z` : now;
      const sold = movements.filter((m) => m.movement_type === "sale" && (!query.get("item_id") || m.stock_item_id === Number(query.get("item_id"))));
      const byItem = new Map<number, number>();
      for (const m of sold) byItem.set(m.stock_item_id, (byItem.get(m.stock_item_id) ?? 0) + Math.abs(m.quantity));
      const rows = [...byItem.entries()].map(([itemId, quantity]) => {
        const item = itemById(itemId);
        const avg = levels.find((l) => l.stock_item_id === itemId)?.quantity_on_hand ?? 0;
        const rate = avg > 0 ? Math.round((quantity / avg) * 10000) / 10000 : 0;
        return { item_id: itemId, sku: item?.sku ?? "", name: item?.name ?? "", quantity_sold: quantity, avg_stock: avg, turnover_rate: rate, days_on_hand: rate > 0 ? Math.round((30 / rate) * 100) / 100 : 0 };
      });
      const report: TurnoverReport = { start_date: start, end_date: end, items: rows };
      return ok(report);
    }],
    ["GET", "/api/v1/inventory/reports/low-stock", () => ok(lowStock())],
    ["GET", "/api/v1/inventory/low-stock", () => ok(lowStock())],
    ["GET", "/api/v1/inventory/reports/dashboard", () => {
      const report = valuation(new URLSearchParams());
      const board: Dashboard = { total_items: items.filter((i) => i.is_active).length, total_warehouses: warehouses.filter((w) => w.is_active).length, total_value: report.total_value, low_stock_count: new Set(lowStock().items.map((r) => r.item_id)).size, currency: "EUR" };
      return ok(board);
    }],

    // Suppliers.
    ["GET", "/api/v1/inventory/suppliers", ({ query }) => {
      const q = (query.get("q") ?? query.get("search") ?? "").toLowerCase();
      const includeInactive = query.get("active") === "false" || query.get("active_only") === "false";
      const rows = suppliers
        .filter((s) => includeInactive || s.is_active)
        .filter((s) => !q || s.name.toLowerCase().includes(q) || s.code.toLowerCase().includes(q));
      return ok(paged(rows, query));
    }],
    ["GET", "/api/v1/inventory/suppliers/:id", ({ params }) => {
      const supplier = suppliers.find((s) => s.id === Number(params.id));
      return supplier ? ok({ supplier }) : problem(404, "Supplier not found");
    }],
    ["POST", "/api/v1/inventory/suppliers", ({ body }) => {
      const input = bodyOf(body);
      const id = nextId(suppliers);
      const supplier: Supplier = { id, code: String(input.code ?? "").trim().toUpperCase(), name: String(input.name ?? "").trim(), description: text(input.description), contact_person: text(input.contact_person), email: text(input.email), phone: text(input.phone), address: text(input.address), website: text(input.website), tax_id: text(input.tax_id), payment_terms: text(input.payment_terms), currency_code: String(input.currency_code ?? "EUR").toUpperCase(), is_active: input.is_active !== false, notes: text(input.notes), created_at: now, updated_at: now, created_by: 1 };
      suppliers.push(supplier);
      return ok({ message: "Supplier created successfully", supplier }, 201);
    }],
    ["PUT", "/api/v1/inventory/suppliers/:id", ({ params, body }) => {
      const supplier = suppliers.find((s) => s.id === Number(params.id));
      if (!supplier) return problem(404, "Supplier not found");
      const input = bodyOf(body);
      if (text(input.code)) supplier.code = String(input.code).trim().toUpperCase();
      if (text(input.name)) supplier.name = String(input.name).trim();
      if ("description" in input) supplier.description = text(input.description);
      if ("contact_person" in input) supplier.contact_person = text(input.contact_person);
      if ("email" in input) supplier.email = text(input.email);
      if ("phone" in input) supplier.phone = text(input.phone);
      if ("address" in input) supplier.address = text(input.address);
      if ("website" in input) supplier.website = text(input.website);
      if ("tax_id" in input) supplier.tax_id = text(input.tax_id);
      if ("payment_terms" in input) supplier.payment_terms = text(input.payment_terms);
      if (text(input.currency_code)) supplier.currency_code = String(input.currency_code).toUpperCase();
      if ("notes" in input) supplier.notes = text(input.notes);
      if ("is_active" in input) supplier.is_active = Boolean(input.is_active);
      return ok({ message: "Supplier updated successfully", supplier });
    }],
    ["DELETE", "/api/v1/inventory/suppliers/:id", ({ params }) => {
      const supplier = suppliers.find((s) => s.id === Number(params.id));
      if (!supplier) return problem(404, "Supplier not found");
      supplier.is_active = false;
      return ok({ message: "Supplier deactivated successfully" });
    }],
    ["GET", "/api/v1/inventory/suppliers/:id/stock-items", ({ params }) => {
      const id = Number(params.id);
      const rows = links.filter((l) => l.supplier_id === id && l.is_active).map((l) => ({ ...l, stock_item: totals(itemById(l.stock_item_id) ?? items[0]!) }));
      return ok({ items: rows });
    }],

    // Purchase orders.
    ["GET", "/api/v1/inventory/purchase-orders", ({ query }) => {
      const rows = orders
        .filter((o) => !query.get("status") || o.status === query.get("status"))
        .filter((o) => !query.get("supplier_id") || o.supplier_id === Number(query.get("supplier_id")));
      return ok(paged(rows, query));
    }],
    ["GET", "/api/v1/inventory/purchase-orders/:id", ({ params }) => {
      const order = orders.find((o) => o.id === Number(params.id));
      return order ? ok({ purchase_order: order }) : problem(404, "Purchase order not found");
    }],
    ["POST", "/api/v1/inventory/purchase-orders", ({ body }) => {
      const input = bodyOf(body);
      const id = nextId(orders);
      const supplierId = Number(input.supplier_id);
      const supplier = suppliers.find((s) => s.id === supplierId);
      const orderDate = typeof input.order_date === "string" && input.order_date ? input.order_date : "2026-03-04";
      const rawItems = Array.isArray(input.items) ? (input.items as Record<string, unknown>[]) : [];
      const orderItems: PurchaseOrderItem[] = rawItems.map((line, index) => {
        const ordered = dec(line.quantity_ordered, 1);
        const cost = dec(line.unit_cost, 0);
        const stockId = optId(line.stock_item_id);
        const item = stockId === null ? undefined : itemById(stockId);
        return { id: id * 100 + index + 1, purchase_order_id: id, stock_item_id: stockId, supplier_stock_item_id: optId(line.supplier_stock_item_id), description: String(line.description ?? ""), supplier_sku: text(line.supplier_sku), quantity_ordered: ordered, quantity_received: 0, unit_cost: cost, line_total: Math.round(ordered * cost * 100) / 100, currency_code: String(input.currency_code ?? "EUR").toUpperCase(), warehouse_id: optId(line.warehouse_id), notes: null, created_at: now, updated_at: now, stock_item_sku: item?.sku ?? null, stock_item_name: item?.name ?? null };
      });
      const subtotal = Math.round(orderItems.reduce((sum, line) => sum + line.line_total, 0) * 100) / 100;
      const order: PurchaseOrder = { id, po_number: `PO-${orderDate.replaceAll("-", "")}-${String(id).padStart(4, "0")}`, supplier_id: supplierId, project_id: optId(input.project_id), supplier_name: supplier?.name ?? null, supplier_code: supplier?.code ?? null, status: "draft", order_date: orderDate, expected_delivery_date: text(input.expected_delivery_date), received_date: null, subtotal, tax_amount: 0, shipping_cost: 0, total_amount: subtotal, currency_code: String(input.currency_code ?? "EUR").toUpperCase(), notes: text(input.notes), internal_notes: text(input.internal_notes), created_at: now, updated_at: now, created_by: 1, items: orderItems };
      orders.push(order);
      return ok({ message: "Purchase order created successfully", purchase_order: order }, 201);
    }],
    ["PUT", "/api/v1/inventory/purchase-orders/:id", ({ params, body }) => {
      const order = orders.find((o) => o.id === Number(params.id));
      if (!order) return problem(404, "Purchase order not found");
      if (order.status !== "draft") return problem(400, `Cannot update purchase order with status '${order.status}'. Only draft orders can be updated.`);
      const input = bodyOf(body);
      if (typeof input.order_date === "string" && input.order_date) order.order_date = input.order_date;
      if ("expected_delivery_date" in input) order.expected_delivery_date = text(input.expected_delivery_date);
      if ("notes" in input) order.notes = text(input.notes);
      if ("internal_notes" in input) order.internal_notes = text(input.internal_notes);
      if (text(input.currency_code)) order.currency_code = String(input.currency_code).toUpperCase();
      if ("project_id" in input) order.project_id = optId(input.project_id);
      if (Array.isArray(input.items)) {
        const rawItems = input.items as Record<string, unknown>[];
        order.items = rawItems.map((line, index) => {
          const ordered = dec(line.quantity_ordered, 1);
          const cost = dec(line.unit_cost, 0);
          const stockId = optId(line.stock_item_id);
          const item = stockId === null ? undefined : itemById(stockId);
          return { id: order.id * 100 + index + 1, purchase_order_id: order.id, stock_item_id: stockId, supplier_stock_item_id: optId(line.supplier_stock_item_id), description: String(line.description ?? ""), supplier_sku: text(line.supplier_sku), quantity_ordered: ordered, quantity_received: 0, unit_cost: cost, line_total: Math.round(ordered * cost * 100) / 100, currency_code: order.currency_code, warehouse_id: optId(line.warehouse_id), notes: null, created_at: now, updated_at: now, stock_item_sku: item?.sku ?? null, stock_item_name: item?.name ?? null };
        });
        order.subtotal = Math.round(order.items.reduce((sum, line) => sum + line.line_total, 0) * 100) / 100;
        order.total_amount = order.subtotal;
      }
      return ok({ message: "Purchase order updated successfully", purchase_order: order });
    }],
    ["PATCH", "/api/v1/inventory/purchase-orders/:id", ({ params, body }) => {
      const order = orders.find((o) => o.id === Number(params.id));
      if (!order) return problem(404, "Purchase order not found");
      const input = bodyOf(body);
      if (text(input.notes)) order.notes = text(input.notes);
      return ok({ message: "Purchase order updated successfully", purchase_order: order });
    }],
    ["DELETE", "/api/v1/inventory/purchase-orders/:id", ({ params }) => {
      const order = orders.find((o) => o.id === Number(params.id));
      if (!order) return problem(404, "Purchase order not found");
      if (order.status !== "draft") return problem(400, `Cannot delete purchase order with status '${order.status}'. Only draft orders can be deleted.`);
      orders = orders.filter((o) => o.id !== order.id);
      return ok({ message: "Purchase order deleted successfully" });
    }],
    ["POST", "/api/v1/inventory/purchase-orders/:id/send", ({ params }) => {
      const order = orders.find((o) => o.id === Number(params.id));
      if (!order) return problem(404, "Purchase order not found");
      if (order.status !== "draft") return problem(400, `Cannot send purchase order with status '${order.status}'`);
      order.status = "sent";
      return ok({ message: "Purchase order marked as sent", purchase_order: order });
    }],
    ["POST", "/api/v1/inventory/purchase-orders/:id/cancel", ({ params }) => {
      const order = orders.find((o) => o.id === Number(params.id));
      if (!order) return problem(404, "Purchase order not found");
      if (order.status === "received" || order.status === "cancelled") return problem(400, `Cannot cancel purchase order with status '${order.status}'`);
      order.status = "cancelled";
      return ok({ message: "Purchase order cancelled", purchase_order: order });
    }],
    ["POST", "/api/v1/inventory/purchase-orders/:id/receive", ({ params, body }) => {
      const order = orders.find((o) => o.id === Number(params.id));
      if (!order) return problem(404, "Purchase order not found");
      const input = bodyOf(body);
      const receivedDate = text(input.received_date) ?? "2026-03-04";
      if (Array.isArray(input.items)) {
        for (const line of input.items as Record<string, unknown>[]) {
          const item = order.items.find((x) => x.id === Number(line.item_id));
          if (item && line.quantity_received !== null && line.quantity_received !== undefined) item.quantity_received = dec(line.quantity_received);
        }
      }
      const warehouseId = optId(input.warehouse_id);
      if (warehouseId !== null) for (const item of order.items) { item.warehouse_id = warehouseId; if (item.stock_item_id !== null && item.quantity_received > 0) adjustLevel(warehouseId, item.stock_item_id, item.quantity_received); }
      order.status = "received";
      order.received_date = receivedDate;
      return ok({ message: "Purchase order received successfully", purchase_order: order });
    }],
    ["POST", "/api/v1/inventory/purchase-orders/:id/email", ({ params, body }) => {
      const order = orders.find((o) => o.id === Number(params.id));
      if (!order) return problem(404, "Purchase order not found");
      const input = bodyOf(body);
      const supplier = suppliers.find((s) => s.id === order.supplier_id);
      const recipient = text(input.recipient) ?? supplier?.email ?? "";
      if (!recipient) return problem(400, "Supplier has no email address; provide recipient in the request body");
      return ok({ message: "Purchase order emailed successfully", recipient });
    }],

    // Reservations.
    ["GET", "/api/v1/inventory/reservations", ({ query }) => {
      const status = query.get("status");
      const rows = reservations
        .filter((r) => !status || status === "all" || r.status === status)
        .filter((r) => !query.get("stock_item_id") || r.stock_item_id === Number(query.get("stock_item_id")))
        .filter((r) => !query.get("warehouse_id") || r.warehouse_id === Number(query.get("warehouse_id")));
      return ok(paged(rows, query));
    }],
    ["GET", "/api/v1/inventory/reservations/:id", ({ params }) => {
      const reservation = reservations.find((r) => r.id === Number(params.id));
      return reservation ? ok({ reservation }) : problem(404, "Reservation not found");
    }],
    ["POST", "/api/v1/inventory/reservations/:id/fulfill", ({ params }) => {
      const reservation = reservations.find((r) => r.id === Number(params.id));
      if (!reservation) return problem(404, "Reservation not found");
      if (reservation.status !== "reserved") return problem(400, "Reservation cannot be fulfilled in its current state");
      reservation.status = "fulfilled";
      reservation.fulfilled_at = now;
      adjustLevel(reservation.warehouse_id, reservation.stock_item_id, 0, -reservation.quantity);
      return ok({ message: "Reservation fulfilled", reservation });
    }],
    ["POST", "/api/v1/inventory/reservations/:id/cancel", ({ params }) => {
      const reservation = reservations.find((r) => r.id === Number(params.id));
      if (!reservation) return problem(404, "Reservation not found");
      if (reservation.status !== "reserved" && reservation.status !== "expired") return problem(400, "Reservation cannot be cancelled in its current state");
      const wasReserved = reservation.status === "reserved";
      reservation.status = "cancelled";
      reservation.cancelled_at = now;
      if (wasReserved) adjustLevel(reservation.warehouse_id, reservation.stock_item_id, 0, -reservation.quantity);
      return ok({ message: "Reservation cancelled", reservation });
    }],
  ];
}
