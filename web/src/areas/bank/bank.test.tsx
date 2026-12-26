import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { createMemoryRouter, RouterProvider } from "react-router";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { mockFetch } from "../../../mock/handle.ts";
import { ToastProvider } from "../../kit/overlay.tsx";
import Reconciliation from "./Reconciliation.tsx";
import Upload from "./Upload.tsx";
import { mock } from "./mock.ts";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const show = (element: React.ReactNode) => {
  vi.stubGlobal("fetch", mockFetch(mock()));
  render(
    <QueryClientProvider client={new QueryClient()}>
      <ToastProvider>
        <RouterProvider router={createMemoryRouter([{ path: "*", element }])} />
      </ToastProvider>
    </QueryClientProvider>,
  );
};

it("lists pending lines with suggestions and confirms a match", async () => {
  show(<Reconciliation />);
  expect(await screen.findByText("Acme")).toBeTruthy();
  expect(screen.getAllByText("INV-100").length).toBeGreaterThan(0);
  expect(screen.getByText("No matches")).toBeTruthy();
  const select = screen.getAllByLabelText("Select invoice")[0]!;
  fireEvent.change(select, { target: { value: "10" } });
  fireEvent.click(screen.getAllByRole("button", { name: "Confirm" })[0]!);
  expect(await screen.findByText("Payment recorded and transaction matched")).toBeTruthy();
  await vi.waitFor(() => expect(screen.queryByText("Acme")).toBeNull());
});

it("ignores a pending line and shows the matched tab", async () => {
  show(<Reconciliation />);
  expect(await screen.findByText("Corner shop")).toBeTruthy();
  fireEvent.click(screen.getAllByRole("button", { name: "Ignore" })[0]!);
  expect(await screen.findByText("Transaction ignored")).toBeTruthy();
  fireEvent.click(screen.getByRole("tab", { name: "Matched" }));
  expect(await screen.findByText("Bolt")).toBeTruthy();
  expect(screen.getByText("Invoice #12")).toBeTruthy();
});

it("uploads a statement file", async () => {
  let sent: FormData | null = null;
  vi.stubGlobal("fetch", async (_path: string, init?: RequestInit) => {
    if (init?.body instanceof FormData) sent = init.body;
    return new Response(
      JSON.stringify({ success: true, message: "1 transactions imported", imported: 1, transactions: [] }),
      { status: 201, headers: { "content-type": "application/json" } },
    );
  });
  render(
    <QueryClientProvider client={new QueryClient()}>
      <ToastProvider>
        <RouterProvider router={createMemoryRouter([{ path: "*", element: <Upload /> }])} />
      </ToastProvider>
    </QueryClientProvider>,
  );
  expect(await screen.findByLabelText(/Statement file/)).toBeTruthy();
  expect(screen.getByLabelText(/Account label/)).toBeTruthy();
  const file = new File(["date,amount\n2026-03-04,12.50\n"], "statement.csv", { type: "text/csv" });
  fireEvent.change(screen.getByLabelText(/Statement file/), { target: { files: [file] } });
  fireEvent.click(screen.getByRole("button", { name: "Import" }));
  expect(await screen.findByText("1 transactions imported")).toBeTruthy();
  expect(sent).not.toBeNull();
  expect((sent as unknown as FormData).get("statement")).toBeTruthy();
});
