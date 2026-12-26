import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { createMemoryRouter, RouterProvider } from "react-router";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MeContext, ToastProvider, type Me } from "../../kit";
import { mockFetch } from "../../../mock/handle.ts";
import Items from "./Items.tsx";
import ItemDetail from "./ItemDetail.tsx";
import PurchaseOrderDetail from "./PurchaseOrderDetail.tsx";
import MovementNew from "./MovementNew.tsx";
import Reservations from "./Reservations.tsx";
import { mock } from "./mock.ts";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const me: Me = {
  user: { id: 1, username: "sam", name: "Sam Example", is_admin: true },
  permissions: [
    "view_inventory",
    "manage_stock_items",
    "manage_warehouses",
    "view_stock_levels",
    "manage_stock_movements",
    "transfer_stock",
    "view_stock_history",
    "manage_stock_reservations",
    "view_inventory_reports",
    "manage_suppliers",
    "manage_purchase_orders",
    "see_prices",
    "see_costs",
  ],
  modules: ["inventory"],
  settings: { currency: "EUR", timezone: "UTC", date_format: "YYYY-MM-DD", time_format: "24h", week_start_day: 1 },
};

const show = (element: React.ReactNode, path = "*", initial = "/") => {
  vi.stubGlobal("fetch", mockFetch(mock()));
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <MeContext.Provider value={me}>
        <ToastProvider>
          <RouterProvider router={createMemoryRouter([{ path, element }], { initialEntries: [initial] })} />
        </ToastProvider>
      </MeContext.Provider>
    </QueryClientProvider>,
  );
};

it("lists the stock items", async () => {
  show(<Items />);
  expect(await screen.findByRole("heading", { name: "Stock Items" })).toBeTruthy();
  expect((await screen.findAllByText("Laptop")).length).toBeGreaterThan(0);
  expect(await screen.findByText("LAP-001")).toBeTruthy();
});

it("shows an item with its suppliers, levels and lots", async () => {
  show(<ItemDetail />, "/inventory/items/:id", "/inventory/items/1");
  expect(await screen.findByText("Item Details")).toBeTruthy();
  expect(await screen.findByText("Parts Ltd")).toBeTruthy();
  expect(await screen.findByText("Stock Breakdown by Valuation")).toBeTruthy();
  expect(await screen.findByText("Stock Levels by Warehouse")).toBeTruthy();
});

it("shows a purchase order and lets a clerk receive it", async () => {
  show(<PurchaseOrderDetail />, "/inventory/purchase-orders/:id", "/inventory/purchase-orders/1");
  expect((await screen.findAllByText("PO-20260304-0001")).length).toBeGreaterThan(0);
  expect(await screen.findByRole("heading", { name: "Receive Purchase Order" })).toBeTruthy();
  expect(await screen.findByRole("button", { name: "Mark as Received" })).toBeTruthy();
});

it("shows the devaluation fields for a return movement", async () => {
  show(<MovementNew />);
  const type = await screen.findByLabelText("Movement Type", { exact: false });
  fireEvent.change(type, { target: { value: "return" } });
  expect(await screen.findByLabelText("Apply devaluation", { exact: false })).toBeTruthy();
  fireEvent.click(screen.getByLabelText("Apply devaluation", { exact: false }));
  expect(await screen.findByLabelText("Method", { exact: false })).toBeTruthy();
});

it("asks before it cancels a reservation", async () => {
  show(<Reservations />, "/inventory/reservations", "/inventory/reservations");
  fireEvent.click(await screen.findByRole("button", { name: "Cancel" }));
  let dialog = await screen.findByRole("dialog");
  expect(within(dialog).getByRole("heading", { name: "Cancel Reservation" })).toBeTruthy();
  expect(screen.queryByText("Reservation cancelled")).toBeNull();
  fireEvent.click(within(dialog).getByRole("button", { name: "Cancel" }));
  expect(screen.queryByRole("dialog")).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
  dialog = await screen.findByRole("dialog");
  fireEvent.click(within(dialog).getByRole("button", { name: "Cancel Reservation" }));
  expect(await screen.findByText("Reservation cancelled")).toBeTruthy();
});
