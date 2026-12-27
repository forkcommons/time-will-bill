//! Area `stock`: stock items, warehouses, stock levels, movements with valuation layers (first in,
//! first out and devaluation), transfers, adjustments, reservations, suppliers, purchase orders,
//! reports and the stock helpers that bills and quotes call.

pub mod api;
pub mod items;
pub mod movements;
pub mod pdf;
pub mod purchase;
pub mod reports;
pub mod reservations;
pub mod suppliers;
pub mod util;
pub mod warehouses;

use twb_core::{Area, Job, Money, Need, Setting};

/// Costs that a person types on an order are taken, also when this person may not see costs. The
/// update keeps a saved cost when the line sends none or zero.
const TYPED: &[&str] = &["unit_cost"];
/// Prices and costs that a stock item form and its supplier links take from a person who may not
/// see them, and the cost of a stock movement.
const ITEM_MONEY: &[&str] = &["default_price", "default_cost", "unit_cost"];

const READ: Need = Need::perm("view_inventory").token("read:inventory");
const READ_HISTORY: Need = Need::perm("view_stock_history").token("read:inventory");
const READ_REPORTS: Need = Need::perm("view_inventory_reports").token("read:inventory");
const READ_SUPPLIER: Need = Need::perm("view_inventory").token("read:inventory");

/// The money of a purchase order: costs, shown with `see_costs` (also when `see_prices` is missing).
const PO_MONEY: &[&str] = &["subtotal", "tax_amount", "shipping_cost", "total_amount"];

const INVENTORY_OFFICE_SETTINGS: &[Setting] = &[
    Setting::bool(
        "inventory_auto_reserve_on_invoice",
        false,
        "Reserve stock automatically for the lines of a bill",
    ),
    Setting::bool(
        "inventory_require_approval_for_adjustments",
        false,
        "Stock adjustments need the permission to approve stock adjustments",
    ),
    Setting::bool(
        "inventory_auto_reserve_on_quote_sent",
        false,
        "Reserve stock when a quote is sent",
    ),
    Setting::int(
        "inventory_quote_reservation_expiry_days",
        "30",
        "Days until a stock reservation expires",
    )
    .range(1, 365),
    Setting::bool(
        "inventory_reduce_on_invoice_sent",
        true,
        "Reduce stock when a bill is sent",
    ),
    Setting::bool(
        "inventory_reduce_on_invoice_paid",
        false,
        "Reduce stock when a bill is paid",
    ),
];

const INVENTORY_OFFICE_KEYS: &[&str] = &[
    "inventory_auto_reserve_on_invoice",
    "inventory_require_approval_for_adjustments",
    "inventory_auto_reserve_on_quote_sent",
    "inventory_quote_reservation_expiry_days",
    "inventory_reduce_on_invoice_sent",
    "inventory_reduce_on_invoice_paid",
];

pub fn area() -> Area {
    Area::new("stock")
        .module("inventory")
        .settings(INVENTORY_OFFICE_SETTINGS)
        .settings(&[
            Setting::bool("ui_show_inventory", true, "Show Inventory in the menu").person(),
        ])
        .settings_page("inventory", &["ui_show_inventory"])
        .settings_page("inventory_settings", INVENTORY_OFFICE_KEYS)
        .price_keys(&[
            "default_price",
            "subtotal",
            "shipping_cost",
            "tax_amount",
            "total_amount",
        ])
        .cost_keys(&[
            "default_cost",
            "unit_cost",
            "average_cost",
            "total_value",
            "cost",
            "line_total",
        ])
        .events(&[
            "stock_item.created",
            "stock_item.updated",
            "stock_item.deleted",
            "warehouse.created",
            "warehouse.updated",
            "warehouse.deleted",
            "supplier.created",
            "supplier.updated",
            "supplier.deleted",
            "stock_movement.created",
            "stock_transfer.created",
            "purchase_order.created",
            "purchase_order.updated",
            "purchase_order.deleted",
            "purchase_order.sent",
            "purchase_order.received",
            "purchase_order.cancelled",
            "stock_reservation.created",
            "stock_reservation.fulfilled",
            "stock_reservation.cancelled",
            "stock_reservation.expired",
        ])
        .job(Job::every(
            "expire_stock_reservations",
            3600,
            api::expire_job,
        ))
        .project_delete("project.delete.stock", reservations::delete_for_project)
        .routes(|r| {
            // Stock items (old /api/v1/inventory/items and the old screens).
            r.get("/api/v1/inventory/items", READ, api::list_items)
                .get("/api/v1/inventory/items/{id}", READ, api::get_item)
                .post(
                    "/api/v1/inventory/items",
                    Need::perm("manage_stock_items")
                        .token("write:inventory")
                        .takes(ITEM_MONEY),
                    api::create_item,
                )
                .put(
                    "/api/v1/inventory/items/{id}",
                    Need::perm("manage_stock_items")
                        .token("write:inventory")
                        .takes(ITEM_MONEY),
                    api::update_item,
                )
                .patch(
                    "/api/v1/inventory/items/{id}",
                    Need::perm("manage_stock_items")
                        .token("write:inventory")
                        .takes(ITEM_MONEY),
                    api::update_item,
                )
                .delete(
                    "/api/v1/inventory/items/{id}",
                    Need::perm("manage_stock_items").token("write:inventory"),
                    api::delete_item,
                )
                .get(
                    "/api/v1/inventory/items/{id}/availability",
                    READ,
                    api::item_availability,
                )
                // The old screen doors for item selection.
                .get(
                    "/api/inventory/stock-items/search",
                    Need::admin_or("view_inventory"),
                    api::search_items,
                )
                .get(
                    "/api/inventory/stock-items/{id}/availability",
                    Need::admin_or("view_inventory"),
                    api::screen_item_availability,
                )
                .get("/api/v1/inventory/choices", READ, api::choices)
                // Warehouses.
                .get("/api/v1/inventory/warehouses", READ, api::list_warehouses)
                .get(
                    "/api/v1/inventory/warehouses/{id}",
                    READ,
                    api::get_warehouse,
                )
                .post(
                    "/api/v1/inventory/warehouses",
                    Need::perm("manage_warehouses").token("write:inventory"),
                    api::create_warehouse,
                )
                .put(
                    "/api/v1/inventory/warehouses/{id}",
                    Need::perm("manage_warehouses").token("write:inventory"),
                    api::update_warehouse,
                )
                .patch(
                    "/api/v1/inventory/warehouses/{id}",
                    Need::perm("manage_warehouses").token("write:inventory"),
                    api::update_warehouse,
                )
                .delete(
                    "/api/v1/inventory/warehouses/{id}",
                    Need::perm("manage_warehouses").token("write:inventory"),
                    api::delete_warehouse,
                )
                // Stock levels.
                .get(
                    "/api/v1/inventory/stock-levels",
                    Need::perm("view_stock_levels").token("read:inventory"),
                    api::stock_levels,
                )
                .get(
                    "/api/v1/inventory/stock-levels/export.csv",
                    Need::perm("view_stock_levels"),
                    api::export_stock_levels,
                )
                // Movements and adjustments.
                .get(
                    "/api/v1/inventory/movements",
                    READ_HISTORY,
                    api::list_movements,
                )
                .get(
                    "/api/v1/inventory/movements/export.csv",
                    Need::perm("view_stock_history"),
                    api::export_movements,
                )
                .post(
                    "/api/v1/inventory/movements",
                    Need::perm("manage_stock_movements")
                        .token("write:inventory")
                        .takes(TYPED),
                    api::create_movement,
                )
                .post(
                    "/api/v1/inventory/adjustments",
                    Need::perm("manage_stock_movements"),
                    api::create_adjustment,
                )
                // Transfers.
                .get(
                    "/api/v1/inventory/transfers",
                    Need::perm("transfer_stock").token("read:inventory"),
                    api::list_transfers,
                )
                .get(
                    "/api/v1/inventory/transfers/{reference_id}",
                    Need::perm("transfer_stock").token("read:inventory"),
                    api::get_transfer,
                )
                .post(
                    "/api/v1/inventory/transfers",
                    Need::perm("transfer_stock").token("write:inventory"),
                    api::create_transfer,
                )
                // Reports.
                .get(
                    "/api/v1/inventory/reports/valuation",
                    READ_REPORTS,
                    api::valuation_report,
                )
                .get(
                    "/api/v1/inventory/reports/valuation/export.csv",
                    Need::perm("view_inventory_reports"),
                    api::export_valuation,
                )
                .get(
                    "/api/v1/inventory/reports/movement-history",
                    READ_REPORTS,
                    api::movement_history_report,
                )
                .get(
                    "/api/v1/inventory/reports/turnover",
                    READ_REPORTS,
                    api::turnover_report,
                )
                .get(
                    "/api/v1/inventory/reports/low-stock",
                    READ_REPORTS,
                    api::low_stock_report,
                )
                .get(
                    "/api/v1/inventory/reports/dashboard",
                    Need::perm("view_inventory_reports"),
                    api::dashboard,
                )
                .get(
                    "/api/v1/inventory/low-stock",
                    Need::perm("view_inventory"),
                    api::low_stock_alerts,
                )
                // Suppliers.
                .get(
                    "/api/v1/inventory/suppliers",
                    READ_SUPPLIER,
                    api::list_suppliers,
                )
                .get(
                    "/api/v1/inventory/suppliers/{id}",
                    READ_SUPPLIER,
                    api::get_supplier,
                )
                .post(
                    "/api/v1/inventory/suppliers",
                    Need::perm("manage_suppliers").token("write:inventory"),
                    api::create_supplier,
                )
                .put(
                    "/api/v1/inventory/suppliers/{id}",
                    Need::perm("manage_suppliers").token("write:inventory"),
                    api::update_supplier,
                )
                .patch(
                    "/api/v1/inventory/suppliers/{id}",
                    Need::perm("manage_suppliers").token("write:inventory"),
                    api::update_supplier,
                )
                .delete(
                    "/api/v1/inventory/suppliers/{id}",
                    Need::perm("manage_suppliers").token("write:inventory"),
                    api::delete_supplier,
                )
                .get(
                    "/api/v1/inventory/suppliers/{id}/stock-items",
                    READ_SUPPLIER,
                    api::supplier_stock_items,
                )
                // Purchase orders.
                .get(
                    "/api/v1/inventory/purchase-orders",
                    READ.shows(PO_MONEY),
                    api::list_purchase_orders,
                )
                .get(
                    "/api/v1/inventory/purchase-orders/export.csv",
                    Need::perm("view_inventory").shows(PO_MONEY),
                    api::export_purchase_orders,
                )
                .get(
                    "/api/v1/inventory/purchase-orders/{id}",
                    READ.shows(PO_MONEY),
                    api::get_purchase_order,
                )
                .post(
                    "/api/v1/inventory/purchase-orders",
                    Need::perm("manage_purchase_orders")
                        .token("write:inventory")
                        .takes(TYPED)
                        .shows(PO_MONEY),
                    api::create_purchase_order,
                )
                .put(
                    "/api/v1/inventory/purchase-orders/{id}",
                    Need::perm("manage_purchase_orders")
                        .token("write:inventory")
                        .takes(TYPED)
                        .shows(PO_MONEY),
                    api::update_purchase_order,
                )
                .patch(
                    "/api/v1/inventory/purchase-orders/{id}",
                    Need::perm("manage_purchase_orders")
                        .token("write:inventory")
                        .takes(TYPED)
                        .shows(PO_MONEY),
                    api::update_purchase_order,
                )
                .delete(
                    "/api/v1/inventory/purchase-orders/{id}",
                    Need::perm("manage_purchase_orders").token("write:inventory"),
                    api::delete_purchase_order,
                )
                .post(
                    "/api/v1/inventory/purchase-orders/{id}/receive",
                    Need::perm("manage_purchase_orders")
                        .token("write:inventory")
                        .shows(PO_MONEY),
                    api::receive_purchase_order,
                )
                .post(
                    "/api/v1/inventory/purchase-orders/{id}/send",
                    Need::perm("manage_purchase_orders")
                        .token("write:inventory")
                        .shows(PO_MONEY),
                    api::send_purchase_order,
                )
                .post(
                    "/api/v1/inventory/purchase-orders/{id}/cancel",
                    Need::perm("manage_purchase_orders")
                        .token("write:inventory")
                        .shows(PO_MONEY),
                    api::cancel_purchase_order,
                )
                .get(
                    "/api/v1/inventory/purchase-orders/{id}/pdf",
                    READ.file_money(Money::Costs),
                    api::purchase_order_pdf,
                )
                .post(
                    "/api/v1/inventory/purchase-orders/{id}/email",
                    Need::perm("manage_purchase_orders").token("write:inventory"),
                    api::email_purchase_order,
                )
                // Reservations.
                .get(
                    "/api/v1/inventory/reservations",
                    READ_HISTORY,
                    api::list_reservations,
                )
                .get(
                    "/api/v1/inventory/reservations/{id}",
                    READ_HISTORY,
                    api::get_reservation,
                )
                .post(
                    "/api/v1/inventory/reservations/{id}/fulfill",
                    Need::perm("manage_stock_reservations").token("write:inventory"),
                    api::fulfill_reservation,
                )
                .post(
                    "/api/v1/inventory/reservations/{id}/cancel",
                    Need::perm("manage_stock_reservations").token("write:inventory"),
                    api::cancel_reservation,
                )
        })
}

twb_core::export_types!(
    "stock",
    items::StockItem,
    items::ItemDetail,
    items::AvailabilityRow,
    items::ItemSearchRow,
    items::LotGroup,
    items::LotRow,
    suppliers::Supplier,
    suppliers::SupplierStockItem,
    warehouses::Warehouse,
    warehouses::StockLevel,
    movements::Movement,
    movements::WarehouseStockRow,
    movements::TransferRow,
    movements::Pagination,
    reservations::Reservation,
    purchase::PurchaseOrder,
    purchase::PurchaseOrderItem,
    reports::ValuationReport,
    reports::ValuationItem,
    reports::WarehouseValue,
    reports::CategoryValue,
    reports::TurnoverReport,
    reports::TurnoverItem,
    reports::MovementHistoryReport,
    reports::MovementHistoryRow,
    reports::LowStockReport,
    reports::LowStockRow,
    reports::Dashboard,
    twb_core::Page<items::StockItem>,
    twb_core::Page<suppliers::Supplier>,
    twb_core::Page<warehouses::Warehouse>,
    twb_core::Page<movements::Movement>,
    twb_core::Page<reservations::Reservation>,
    twb_core::Page<purchase::PurchaseOrder>,
    twb_core::ListQuery,
);
