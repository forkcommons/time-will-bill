import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { createMemoryRouter, RouterProvider } from "react-router";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { mockFetch } from "../../../mock/handle.ts";
import List from "./List.tsx";
import Detail from "./Detail.tsx";
import { mock } from "./mock.ts";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const show = (path: string, route: string, element: React.ReactNode) => {
  vi.stubGlobal("fetch", mockFetch(mock()));
  render(
    <QueryClientProvider client={new QueryClient()}>
      <RouterProvider router={createMemoryRouter([{ path: route, element }], { initialEntries: [path] })} />
    </QueryClientProvider>,
  );
};

it("lists the payments with their bills, dates and sums", async () => {
  show("/payments", "/payments", <List />);
  expect(await screen.findByText("INV-000002")).toBeTruthy();
  expect(await screen.findByText("INV-000004")).toBeTruthy();
  expect(await screen.findByText("Total amount")).toBeTruthy();
  expect(await screen.findByText("TX-100")).toBeTruthy();
});

it("shows one payment and refunds it after a reason", async () => {
  show("/payments/1", "/payments/:id", <Detail />);
  expect(await screen.findByText("Payment Details")).toBeTruthy();
  expect(screen.getByText("TX-100")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Refund Payment" }));
  fireEvent.change(await screen.findByLabelText("Reason", { exact: false }), { target: { value: "Returned" } });
  fireEvent.click(screen.getAllByRole("button", { name: "Refund Payment" }).at(-1)!);
  expect(await screen.findByText("Refunded")).toBeTruthy();
});
