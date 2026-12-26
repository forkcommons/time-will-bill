// For `npm run walk` against a running program: the rows behind the sample addresses
// (/inventory/items/1, /inventory/suppliers/1, /inventory/warehouses/1, /inventory/purchase-orders/1).
export async function seed(post: (path: string, body: unknown) => Promise<{ status(): number }>) {
  const allowed = [200, 201, 400, 409];
  const send = async (path: string, body: unknown) => {
    const reply = await post(path, body);
    if (!allowed.includes(reply.status())) throw new Error(`stock: seeding ${path} failed with ${reply.status()}`);
  };
  await send("/api/v1/inventory/warehouses", { code: "WH1", name: "Main Warehouse" });
  await send("/api/v1/inventory/suppliers", { code: "SUP-1", name: "Parts Ltd", email: "orders@example.test", contact_person: "Sam Example" });
  await send("/api/v1/inventory/items", {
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
    suppliers: [{ supplier_id: 1, supplier_sku: "P-LAP", unit_cost: "390", minimum_order_quantity: "1", lead_time_days: 5, is_preferred: true }],
  });
  await send("/api/v1/inventory/movements", {
    movement_type: "purchase",
    stock_item_id: 1,
    warehouse_id: 1,
    quantity: 10,
    unit_cost: "400",
    reason: "Opening stock",
  });
  await send("/api/v1/inventory/purchase-orders", {
    supplier_id: 1,
    order_date: "2026-03-04",
    expected_delivery_date: "2026-03-10",
    notes: "Deliver to the back door.",
    internal_notes: "Check the warranty.",
    items: [{ description: "Laptop", stock_item_id: 1, quantity_ordered: 2, unit_cost: "400", warehouse_id: 1 }],
  });
}
