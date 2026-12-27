// A warehouse, a supplier, an item with opening stock and a purchase order.
import type { WalkOffice } from "../../app/walk-kit.ts";

export async function seed(o: WalkOffice) {
  const warehouse = await o.make("the warehouse", "/api/v1/inventory/warehouses", { code: "WH1", name: "Main Warehouse" }, "warehouse", "id");
  const supplier = await o.make("the supplier", "/api/v1/inventory/suppliers", {
    code: "SUP-1",
    name: "Parts Ltd",
    email: "orders@example.test",
    contact_person: "Sam Example",
  }, "supplier", "id");
  if (!warehouse || !supplier) return o.fail("item, stock and order: skipped (no warehouse or supplier)");
  const item = await o.make("the item", "/api/v1/inventory/items", {
    sku: "LAP-001",
    name: "Laptop",
    description: "Office laptop",
    category: "Electronics",
    unit: "pcs",
    default_cost: "400",
    default_price: "900",
    barcode: "4006381333931",
    reorder_point: "5",
    reorder_quantity: "10",
    suppliers: [{ supplier_id: supplier, supplier_sku: "P-LAP", unit_cost: "390", minimum_order_quantity: "1", lead_time_days: 5, is_preferred: true }],
  }, "item", "id");
  if (!item) return;
  await o.make("the stock movement", "/api/v1/inventory/movements", {
    movement_type: "purchase",
    stock_item_id: item,
    warehouse_id: warehouse,
    quantity: 10,
    unit_cost: "400",
    reason: "Opening stock",
  });
  const order = await o.make("the purchase order", "/api/v1/inventory/purchase-orders", {
    supplier_id: supplier,
    order_date: "2026-03-04",
    expected_delivery_date: "2026-03-10",
    notes: "Deliver to the back door.",
    internal_notes: "Check the warranty.",
    items: [{ description: "Laptop", stock_item_id: item, quantity_ordered: 2, unit_cost: "400", warehouse_id: warehouse }],
  }, "purchase_order", "id");
  for (const page of ["", "/edit", "/history"]) o.sample(`/inventory/items/1${page}`, item);
  o.sample("/inventory/suppliers/1", supplier);
  o.sample("/inventory/suppliers/1/edit", supplier);
  o.sample("/inventory/warehouses/1", warehouse);
  o.sample("/inventory/warehouses/1/edit", warehouse);
  o.sample("/inventory/purchase-orders/1", order);
  o.sample("/inventory/purchase-orders/1/edit", order);
  o.sample("/inventory/stock-levels/item/1", item);
  o.sample("/inventory/stock-levels/warehouse/1", warehouse);
}
