import { msg, t } from "../../kit/t.ts";
import type { Area } from "../../kit/area.ts";

const module = "inventory";

export const routes: Area["routes"] = [
  { path: "/inventory", module, permission: "view_inventory", load: () => import("./Items.tsx") },
  { path: "/inventory/items", module, permission: "view_inventory", load: () => import("./Items.tsx") },
  { path: "/inventory/items/new", module, permission: "manage_stock_items", load: () => import("./ItemNew.tsx") },
  { path: "/inventory/items/:id", module, sample: "/inventory/items/1", permission: "view_inventory", load: () => import("./ItemDetail.tsx") },
  { path: "/inventory/items/:id/edit", module, sample: "/inventory/items/1/edit", permission: "manage_stock_items", load: () => import("./ItemEdit.tsx") },
  { path: "/inventory/items/:id/history", module, sample: "/inventory/items/1/history", permission: "view_stock_history", load: () => import("./ItemHistory.tsx") },
  { path: "/inventory/stock-levels", module, permission: "view_stock_levels", load: () => import("./StockLevels.tsx") },
  {
    path: "/inventory/stock-levels/warehouse/:warehouse_id",
    module,
    sample: "/inventory/stock-levels/warehouse/1",
    permission: "view_stock_levels",
    load: () => import("./StockLevels.tsx"),
  },
  {
    path: "/inventory/stock-levels/item/:item_id",
    module,
    sample: "/inventory/stock-levels/item/1",
    permission: "view_stock_levels",
    load: () => import("./StockLevels.tsx"),
  },
  { path: "/inventory/movements", module, permission: "view_stock_history", load: () => import("./Movements.tsx") },
  { path: "/inventory/movements/new", module, permission: "manage_stock_movements", load: () => import("./MovementNew.tsx") },
  { path: "/inventory/adjustments", module, permission: "view_stock_history", load: () => import("./Adjustments.tsx") },
  { path: "/inventory/adjustments/new", module, permission: "manage_stock_movements", load: () => import("./AdjustmentNew.tsx") },
  { path: "/inventory/transfers", module, permission: "transfer_stock", load: () => import("./Transfers.tsx") },
  { path: "/inventory/transfers/new", module, permission: "transfer_stock", load: () => import("./TransferNew.tsx") },
  { path: "/inventory/reservations", module, permission: "view_stock_history", load: () => import("./Reservations.tsx") },
  { path: "/inventory/suppliers", module, permission: "view_inventory", load: () => import("./Suppliers.tsx") },
  { path: "/inventory/suppliers/new", module, permission: "manage_suppliers", load: () => import("./SupplierNew.tsx") },
  { path: "/inventory/suppliers/:id", module, sample: "/inventory/suppliers/1", permission: "view_inventory", load: () => import("./SupplierDetail.tsx") },
  { path: "/inventory/suppliers/:id/edit", module, sample: "/inventory/suppliers/1/edit", permission: "manage_suppliers", load: () => import("./SupplierEdit.tsx") },
  { path: "/inventory/warehouses", module, permission: "view_inventory", load: () => import("./Warehouses.tsx") },
  { path: "/inventory/warehouses/new", module, permission: "manage_warehouses", load: () => import("./WarehouseNew.tsx") },
  { path: "/inventory/warehouses/:id", module, sample: "/inventory/warehouses/1", permission: "view_inventory", load: () => import("./WarehouseDetail.tsx") },
  { path: "/inventory/warehouses/:id/edit", module, sample: "/inventory/warehouses/1/edit", permission: "manage_warehouses", load: () => import("./WarehouseEdit.tsx") },
  { path: "/inventory/purchase-orders", module, permission: "view_inventory", load: () => import("./PurchaseOrders.tsx") },
  { path: "/inventory/purchase-orders/new", module, permission: "manage_purchase_orders", load: () => import("./PurchaseOrderNew.tsx") },
  { path: "/inventory/purchase-orders/:id", module, sample: "/inventory/purchase-orders/1", permission: "view_inventory", load: () => import("./PurchaseOrderDetail.tsx") },
  {
    path: "/inventory/purchase-orders/:id/edit",
    module,
    sample: "/inventory/purchase-orders/1/edit",
    permission: "manage_purchase_orders",
    load: () => import("./PurchaseOrderEdit.tsx"),
  },
  { path: "/inventory/low-stock", module, permission: "view_inventory", load: () => import("./LowStock.tsx") },
  { path: "/inventory/reports", module, permission: "view_inventory_reports", load: () => import("./Reports.tsx") },
  { path: "/inventory/reports/valuation", module, permission: "view_inventory_reports", load: () => import("./Valuation.tsx") },
  { path: "/inventory/reports/movement-history", module, permission: "view_inventory_reports", load: () => import("./MovementHistory.tsx") },
  { path: "/inventory/reports/turnover", module, permission: "view_inventory_reports", load: () => import("./Turnover.tsx") },
  { path: "/inventory/reports/low-stock", module, permission: "view_inventory_reports", load: () => import("./ReportLowStock.tsx") },
];

export const menu: Area["menu"] = [{ id: "inventory", group: "money", label: msg("Inventory"), to: "/inventory", module }];

export const commands: Area["commands"] = [
  { id: "stock.items", label: msg("Go to Stock Items"), keys: "g i", to: "/inventory", module },
  { id: "stock.new", label: msg("New Stock Item"), to: "/inventory/items/new", permission: "manage_stock_items", module },
];

export const settingsPages: Area["settingsPages"] = [
  {
    id: "inventory",
    title: msg("Inventory"),
    intro: msg("Choose what the inventory pages show you"),
    scope: "you",
    path: "/api/v1/settings/inventory",
    fields: () => [
      {
        name: "ui_show_inventory",
        label: t("Show Inventory in the menu"),
        type: "switch",
      },
    ],
  },
  {
    id: "inventory_settings",
    title: msg("Inventory rules"),
    intro: msg("How stock reservations and adjustments work."),
    scope: "office",
    path: "/api/v1/settings/inventory_settings",
    permission: "manage_settings",
    fields: () => [
      {
        name: "inventory_auto_reserve_on_invoice",
        label: t("Reserve stock automatically for the lines of a bill"),
        type: "switch",
      },
      {
        name: "inventory_require_approval_for_adjustments",
        label: t("Stock adjustments need the permission to approve stock adjustments"),
        type: "switch",
      },
      {
        name: "inventory_auto_reserve_on_quote_sent",
        label: t("Reserve stock when a quote is sent"),
        type: "switch",
      },
      {
        name: "inventory_quote_reservation_expiry_days",
        label: t("Days until a stock reservation expires"),
        type: "number",
        required: true,
      },
      {
        name: "inventory_reduce_on_invoice_sent",
        label: t("Reduce stock when a bill is sent"),
        type: "switch",
      },
      {
        name: "inventory_reduce_on_invoice_paid",
        label: t("Reduce stock when a bill is paid"),
        type: "switch",
      },
    ],
  },
];
