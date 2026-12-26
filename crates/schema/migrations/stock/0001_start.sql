CREATE TABLE stock_items (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    sku TEXT NOT NULL UNIQUE,
    name TEXT NOT NULL,
    description TEXT,
    category TEXT,
    unit TEXT NOT NULL DEFAULT 'pcs',
    default_cost INTEGER, -- dec4
    default_price INTEGER, -- dec4
    currency_code TEXT NOT NULL DEFAULT 'EUR',
    barcode TEXT,
    is_active INTEGER NOT NULL DEFAULT 1 CHECK (is_active IN (0,1)), -- bool
    is_trackable INTEGER NOT NULL DEFAULT 1 CHECK (is_trackable IN (0,1)), -- bool
    reorder_point INTEGER, -- dec4
    reorder_quantity INTEGER, -- dec4
    supplier TEXT,
    supplier_sku TEXT,
    image_url TEXT,
    notes TEXT,
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL, -- instant
    created_by INTEGER NOT NULL REFERENCES users(id)
) STRICT;
CREATE INDEX ix_stock_items_barcode ON stock_items (barcode);
CREATE INDEX ix_stock_items_category ON stock_items (category);
CREATE INDEX ix_stock_items_created_by ON stock_items (created_by);
CREATE UNIQUE INDEX ix_stock_items_sku ON stock_items (sku);

CREATE TABLE suppliers (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    code TEXT NOT NULL UNIQUE,
    name TEXT NOT NULL,
    description TEXT,
    contact_person TEXT,
    email TEXT,
    phone TEXT,
    address TEXT,
    website TEXT,
    tax_id TEXT,
    payment_terms TEXT,
    currency_code TEXT NOT NULL DEFAULT 'EUR',
    is_active INTEGER NOT NULL DEFAULT 1 CHECK (is_active IN (0,1)), -- bool
    notes TEXT,
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL, -- instant
    created_by INTEGER NOT NULL REFERENCES users(id)
) STRICT;
CREATE UNIQUE INDEX ix_suppliers_code ON suppliers (code);
CREATE INDEX ix_suppliers_created_by ON suppliers (created_by);

CREATE TABLE warehouses (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    code TEXT NOT NULL UNIQUE,
    address TEXT,
    contact_person TEXT,
    contact_email TEXT,
    contact_phone TEXT,
    is_active INTEGER NOT NULL DEFAULT 1 CHECK (is_active IN (0,1)), -- bool
    notes TEXT,
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL, -- instant
    created_by INTEGER NOT NULL REFERENCES users(id)
) STRICT;
CREATE UNIQUE INDEX ix_warehouses_code ON warehouses (code);
CREATE INDEX ix_warehouses_created_by ON warehouses (created_by);

CREATE TABLE project_stock_allocations (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    stock_item_id INTEGER NOT NULL REFERENCES stock_items(id) ON DELETE CASCADE,
    warehouse_id INTEGER NOT NULL REFERENCES warehouses(id),
    quantity_allocated INTEGER NOT NULL, -- dec4
    quantity_used INTEGER NOT NULL DEFAULT 0, -- dec4
    allocated_by INTEGER NOT NULL REFERENCES users(id),
    allocated_at TEXT NOT NULL, -- instant
    notes TEXT
) STRICT;
CREATE INDEX ix_project_stock_allocations_allocated_by ON project_stock_allocations (allocated_by);
CREATE INDEX ix_project_stock_allocations_project_id ON project_stock_allocations (project_id);
CREATE INDEX ix_project_stock_allocations_stock_item_id ON project_stock_allocations (stock_item_id);
CREATE INDEX ix_project_stock_allocations_warehouse_id ON project_stock_allocations (warehouse_id);

CREATE TABLE purchase_orders (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    po_number TEXT NOT NULL UNIQUE,
    supplier_id INTEGER NOT NULL REFERENCES suppliers(id),
    project_id INTEGER REFERENCES projects(id),
    status TEXT NOT NULL DEFAULT 'draft',
    order_date TEXT NOT NULL, -- date
    expected_delivery_date TEXT, -- date
    received_date TEXT, -- date
    subtotal INTEGER NOT NULL DEFAULT 0, -- dec4
    tax_amount INTEGER NOT NULL DEFAULT 0, -- dec4
    shipping_cost INTEGER NOT NULL DEFAULT 0, -- dec4
    total_amount INTEGER NOT NULL DEFAULT 0, -- dec4
    currency_code TEXT NOT NULL DEFAULT 'EUR',
    notes TEXT,
    internal_notes TEXT,
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL, -- instant
    created_by INTEGER NOT NULL REFERENCES users(id)
) STRICT;
CREATE INDEX ix_purchase_orders_created_by ON purchase_orders (created_by);
CREATE INDEX ix_purchase_orders_order_date ON purchase_orders (order_date);
CREATE UNIQUE INDEX ix_purchase_orders_po_number ON purchase_orders (po_number);
CREATE INDEX ix_purchase_orders_project_id ON purchase_orders (project_id);
CREATE INDEX ix_purchase_orders_status ON purchase_orders (status);
CREATE INDEX ix_purchase_orders_supplier_id ON purchase_orders (supplier_id);

CREATE TABLE stock_movements (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    movement_type TEXT NOT NULL,
    stock_item_id INTEGER NOT NULL REFERENCES stock_items(id),
    warehouse_id INTEGER NOT NULL REFERENCES warehouses(id),
    quantity INTEGER NOT NULL, -- dec4
    reference_type TEXT,
    reference_id INTEGER,
    unit_cost INTEGER, -- dec4
    reason TEXT,
    notes TEXT,
    moved_by INTEGER NOT NULL REFERENCES users(id),
    moved_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_stock_movements_item_date ON stock_movements (stock_item_id, moved_at);
CREATE INDEX ix_stock_movements_moved_at ON stock_movements (moved_at);
CREATE INDEX ix_stock_movements_moved_by ON stock_movements (moved_by);
CREATE INDEX ix_stock_movements_movement_type ON stock_movements (movement_type);
CREATE INDEX ix_stock_movements_reference ON stock_movements (reference_type, reference_id);
CREATE INDEX ix_stock_movements_reference_id ON stock_movements (reference_id);
CREATE INDEX ix_stock_movements_reference_type ON stock_movements (reference_type);
CREATE INDEX ix_stock_movements_stock_item_id ON stock_movements (stock_item_id);
CREATE INDEX ix_stock_movements_warehouse_id ON stock_movements (warehouse_id);

CREATE TABLE stock_reservations (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    stock_item_id INTEGER NOT NULL REFERENCES stock_items(id),
    warehouse_id INTEGER NOT NULL REFERENCES warehouses(id),
    quantity INTEGER NOT NULL, -- dec4
    reservation_type TEXT NOT NULL,
    reservation_id INTEGER NOT NULL,
    status TEXT NOT NULL DEFAULT 'reserved',
    expires_at TEXT, -- instant
    reserved_by INTEGER NOT NULL REFERENCES users(id),
    reserved_at TEXT NOT NULL, -- instant
    fulfilled_at TEXT, -- instant
    cancelled_at TEXT, -- instant
    notes TEXT
) STRICT;
CREATE INDEX ix_stock_reservations_expires_at ON stock_reservations (expires_at);
CREATE INDEX ix_stock_reservations_reservation ON stock_reservations (reservation_type, reservation_id);
CREATE INDEX ix_stock_reservations_reservation_id ON stock_reservations (reservation_id);
CREATE INDEX ix_stock_reservations_reservation_type ON stock_reservations (reservation_type);
CREATE INDEX ix_stock_reservations_reserved_by ON stock_reservations (reserved_by);
CREATE INDEX ix_stock_reservations_stock_item_id ON stock_reservations (stock_item_id);
CREATE INDEX ix_stock_reservations_warehouse_id ON stock_reservations (warehouse_id);

CREATE TABLE supplier_stock_items (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    supplier_id INTEGER NOT NULL REFERENCES suppliers(id),
    stock_item_id INTEGER NOT NULL REFERENCES stock_items(id),
    supplier_sku TEXT,
    supplier_name TEXT,
    unit_cost INTEGER, -- dec4
    currency_code TEXT NOT NULL DEFAULT 'EUR',
    minimum_order_quantity INTEGER, -- dec4
    lead_time_days INTEGER,
    is_preferred INTEGER NOT NULL DEFAULT 0 CHECK (is_preferred IN (0,1)), -- bool
    is_active INTEGER NOT NULL DEFAULT 1 CHECK (is_active IN (0,1)), -- bool
    notes TEXT,
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL, -- instant
    UNIQUE (supplier_id, stock_item_id)
) STRICT;
CREATE INDEX ix_supplier_stock_items_stock_item_id ON supplier_stock_items (stock_item_id);
CREATE INDEX ix_supplier_stock_items_supplier_id ON supplier_stock_items (supplier_id);

CREATE TABLE warehouse_stock (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    warehouse_id INTEGER NOT NULL REFERENCES warehouses(id) ON DELETE CASCADE,
    stock_item_id INTEGER NOT NULL REFERENCES stock_items(id) ON DELETE CASCADE,
    quantity_on_hand INTEGER NOT NULL DEFAULT 0, -- dec4
    quantity_reserved INTEGER NOT NULL DEFAULT 0, -- dec4
    location TEXT,
    last_counted_at TEXT, -- instant
    last_counted_by INTEGER REFERENCES users(id),
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL, -- instant
    UNIQUE (warehouse_id, stock_item_id)
) STRICT;
CREATE INDEX ix_warehouse_stock_stock_item_id ON warehouse_stock (stock_item_id);
CREATE INDEX ix_warehouse_stock_warehouse_id ON warehouse_stock (warehouse_id);

CREATE TABLE purchase_order_items (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    purchase_order_id INTEGER NOT NULL REFERENCES purchase_orders(id),
    stock_item_id INTEGER REFERENCES stock_items(id),
    supplier_stock_item_id INTEGER REFERENCES supplier_stock_items(id),
    description TEXT NOT NULL,
    supplier_sku TEXT,
    quantity_ordered INTEGER NOT NULL, -- dec4
    quantity_received INTEGER NOT NULL DEFAULT 0, -- dec4
    unit_cost INTEGER NOT NULL, -- dec4
    line_total INTEGER NOT NULL, -- dec4
    currency_code TEXT NOT NULL DEFAULT 'EUR',
    warehouse_id INTEGER REFERENCES warehouses(id),
    notes TEXT,
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_purchase_order_items_purchase_order_id ON purchase_order_items (purchase_order_id);
CREATE INDEX ix_purchase_order_items_stock_item_id ON purchase_order_items (stock_item_id);
CREATE INDEX ix_purchase_order_items_supplier_stock_item_id ON purchase_order_items (supplier_stock_item_id);
CREATE INDEX ix_purchase_order_items_warehouse_id ON purchase_order_items (warehouse_id);

CREATE TABLE stock_lots (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    stock_item_id INTEGER NOT NULL REFERENCES stock_items(id),
    warehouse_id INTEGER NOT NULL REFERENCES warehouses(id),
    lot_type TEXT NOT NULL DEFAULT 'normal',
    unit_cost INTEGER NOT NULL DEFAULT 0, -- dec4
    quantity_on_hand INTEGER NOT NULL DEFAULT 0, -- dec4
    created_at TEXT NOT NULL, -- instant
    created_by INTEGER REFERENCES users(id),
    source_movement_id INTEGER REFERENCES stock_movements(id),
    notes TEXT
) STRICT;
CREATE INDEX ix_stock_lots_created_at ON stock_lots (created_at);
CREATE INDEX ix_stock_lots_created_by ON stock_lots (created_by);
CREATE INDEX ix_stock_lots_item_wh_cost_type ON stock_lots (stock_item_id, warehouse_id, unit_cost, lot_type);
CREATE INDEX ix_stock_lots_lot_type ON stock_lots (lot_type);
CREATE INDEX ix_stock_lots_source_movement_id ON stock_lots (source_movement_id);
CREATE INDEX ix_stock_lots_stock_item_id ON stock_lots (stock_item_id);
CREATE INDEX ix_stock_lots_warehouse_id ON stock_lots (warehouse_id);

CREATE TABLE stock_lot_allocations (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    stock_movement_id INTEGER NOT NULL REFERENCES stock_movements(id),
    stock_lot_id INTEGER NOT NULL REFERENCES stock_lots(id),
    quantity INTEGER NOT NULL, -- dec4
    unit_cost INTEGER NOT NULL, -- dec4
    created_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_stock_lot_allocations_created_at ON stock_lot_allocations (created_at);
CREATE INDEX ix_stock_lot_allocations_move_lot ON stock_lot_allocations (stock_movement_id, stock_lot_id);
CREATE INDEX ix_stock_lot_allocations_stock_lot_id ON stock_lot_allocations (stock_lot_id);
CREATE INDEX ix_stock_lot_allocations_stock_movement_id ON stock_lot_allocations (stock_movement_id);
