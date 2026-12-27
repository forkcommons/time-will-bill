import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { createMemoryRouter, RouterProvider } from "react-router";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MeContext, ToastProvider, type Me } from "../../kit";
import { mockFetch } from "../../../mock/handle.ts";
import Kiosk from "./Kiosk.tsx";
import { mock } from "./mock.ts";
import { mock as tasksMock } from "../tasks/mock.ts";

const me: Me = {
  user: { id: 1, username: "sam", name: "Sam Example", is_admin: true },
  permissions: [],
  modules: ["kiosk", "timer"],
  settings: { currency: "EUR", language: "en", theme: "light", timezone: "UTC" },
};

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
  localStorage.clear();
});

function show() {
  vi.stubGlobal("fetch", mockFetch([...mock(), ...tasksMock()]));
  const router = createMemoryRouter([{ path: "/kiosk", element: <Kiosk /> }], { initialEntries: ["/kiosk"] });
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <MeContext.Provider value={me}>
        <ToastProvider>
          <RouterProvider router={router} />
        </ToastProvider>
      </MeContext.Provider>
    </QueryClientProvider>,
  );
}

it("shows the scan tab and looks up an item by its barcode", async () => {
  show();
  expect(await screen.findByRole("heading", { name: "Kiosk Mode", level: 1 })).toBeTruthy();
  const input = await screen.findByLabelText("Barcode or SKU", { exact: false });
  fireEvent.change(input, { target: { value: "4006381333931" } });
  fireEvent.keyDown(input, { key: "Enter" });
  expect((await screen.findAllByText("Network cable")).length).toBeGreaterThan(0);
  expect(await screen.findByText("Main store")).toBeTruthy();
  expect(await screen.findByText("Depot")).toBeTruthy();
  expect((await screen.findAllByText("Low stock")).length).toBeGreaterThan(0);
  expect(await screen.findByText("Recent Items")).toBeTruthy();
});

it("shows a clear message when the item is not found", async () => {
  show();
  const input = await screen.findByLabelText("Barcode or SKU", { exact: false });
  fireEvent.change(input, { target: { value: "nothing" } });
  fireEvent.keyDown(input, { key: "Enter" });
  expect((await screen.findAllByText("Item not found")).length).toBeGreaterThan(0);
});

it("adjusts the stock of a scanned item and undoes it", async () => {
  show();
  const input = await screen.findByLabelText("Barcode or SKU", { exact: false });
  fireEvent.change(input, { target: { value: "4006381333931" } });
  fireEvent.keyDown(input, { key: "Enter" });
  expect((await screen.findAllByText("Network cable")).length).toBeGreaterThan(0);
  fireEvent.click(screen.getByRole("tab", { name: "Adjust Stock" }));
  fireEvent.change(await screen.findByLabelText("Quantity", { exact: true }), { target: { value: "5" } });
  fireEvent.click(screen.getByRole("button", { name: "Apply Adjustment" }));
  expect(await screen.findByText("Stock adjustment recorded successfully")).toBeTruthy();
  expect(await screen.findByRole("button", { name: "Undo Last Adjustment" })).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Undo Last Adjustment" }));
  fireEvent.click(await screen.findByRole("button", { name: "Undo" }));
  expect(await screen.findByText("Adjustment undone successfully")).toBeTruthy();
});

it("needs an item before a stock adjustment", async () => {
  show();
  fireEvent.click(await screen.findByRole("tab", { name: "Adjust Stock" }));
  expect(await screen.findByText("Please scan an item first")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Apply Adjustment" }));
  expect((await screen.findAllByText("Please scan an item first")).length).toBeGreaterThan(0);
});

it("transfers stock between two warehouses", async () => {
  show();
  const input = await screen.findByLabelText("Barcode or SKU", { exact: false });
  fireEvent.change(input, { target: { value: "4006381333931" } });
  fireEvent.keyDown(input, { key: "Enter" });
  expect((await screen.findAllByText("Network cable")).length).toBeGreaterThan(0);
  fireEvent.click(screen.getByRole("tab", { name: "Transfer" }));
  fireEvent.change(await screen.findByLabelText("Quantity", { exact: false }), { target: { value: "2" } });
  fireEvent.click(screen.getByRole("button", { name: "Transfer Stock" }));
  expect(await screen.findByText("Stock transfer completed successfully")).toBeTruthy();
});

it("starts and stops the timer from the timer tab", async () => {
  show();
  fireEvent.click(await screen.findByRole("tab", { name: "Timer" }));
  fireEvent.change(await screen.findByLabelText("Project", { exact: false }), { target: { value: "1" } });
  fireEvent.click(screen.getByRole("button", { name: "Start Timer" }));
  expect(await screen.findByText("Timer started successfully")).toBeTruthy();
  expect(await screen.findByText("Active Timer")).toBeTruthy();
  waitFor(() => expect(screen.queryByText("Active Timer")).toBeTruthy());
  fireEvent.click(screen.getByRole("button", { name: "Stop Timer" }));
  fireEvent.click(await screen.findByRole("button", { name: "Stop" }));
  expect(await screen.findByText("Timer stopped successfully")).toBeTruthy();
});

it("opens the keyboard shortcuts help", async () => {
  show();
  fireEvent.click(await screen.findByRole("button", { name: "Keyboard Shortcuts" }));
  expect(await screen.findByText("Focus barcode input")).toBeTruthy();
  expect(await screen.findByText("1-4")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Close keyboard shortcuts" }));
  await waitFor(() => expect(screen.queryByText("Focus barcode input")).toBeNull());
});

it("switches to the timer tab with the 4 key", async () => {
  show();
  expect(await screen.findByRole("tab", { name: "Scan" })).toBeTruthy();
  fireEvent.keyDown(document, { key: "4" });
  await waitFor(() =>
    expect(screen.getByRole("tab", { name: "Timer" }).getAttribute("aria-selected")).toBe("true"),
  );
});
