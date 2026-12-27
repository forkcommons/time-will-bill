import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { createMemoryRouter, RouterProvider } from "react-router";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { mockFetch } from "../../../mock/handle.ts";
import { MeContext, ToastProvider, type Me } from "../../kit";
import ClientPrices from "./ClientPrices.tsx";
import Costs from "./Costs.tsx";
import Currencies from "./Currencies.tsx";
import Prices from "./Prices.tsx";
import ProjectCosts from "./ProjectCosts.tsx";
import { mock } from "./mock.ts";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const me = { user: { id: 1, is_admin: true }, permissions: ["see_prices", "see_costs"], modules: [], settings: { currency: "EUR" } } as unknown as Me;

const show = (element: React.ReactNode, path = "/", pattern = "*") => {
  vi.stubGlobal("fetch", mockFetch(mock()));
  render(
    <QueryClientProvider client={new QueryClient()}>
      <MeContext.Provider value={me}>
        <ToastProvider>
          <RouterProvider router={createMemoryRouter([{ path: pattern, element }], { initialEntries: [path] })} />
        </ToastProvider>
      </MeContext.Provider>
    </QueryClientProvider>,
  );
};

const click = (name: string, at = 0) => fireEvent.click(screen.getAllByRole("button", { name })[at]!);

it("shows the price per person and the client lists, and reprices only after a yes", async () => {
  show(<Prices />);
  expect(await screen.findByText("3 entries")).toBeTruthy();
  expect(await screen.findByRole("link", { name: "Example Client" })).toBeTruthy();
  click("Show what would change");
  expect(await screen.findByText("Entries on a bill, not changed")).toBeTruthy();
});

it("shows a client's price list with its prepaid hours", async () => {
  show(<ClientPrices />, "/prices/clients/1", "/prices/clients/:id");
  expect(await screen.findByRole("heading", { name: "Example Client" })).toBeTruthy();
  expect(await screen.findByText("Prepaid hours")).toBeTruthy();
  expect(await screen.findByText("2 entries")).toBeTruthy();
});

it("asks with the number of hours before a cost is saved", async () => {
  show(<Costs />);
  await screen.findByText("Always");
  fireEvent.change(screen.getByRole("textbox", { name: /Cost per hour/ }), { target: { value: "50" } });
  click("Show what would change");
  expect(await screen.findByText("Time entries")).toBeTruthy();
  click("Confirm");
  expect(await screen.findByText(/Cost rate saved/)).toBeTruthy();
});

it("lists the costs of a project and does not offer to delete a billed one", async () => {
  show(<ProjectCosts />, "/projects/1/costs", "/projects/:id/costs");
  expect(await screen.findByText("Sample boards")).toBeTruthy();
  expect(await screen.findByText("Costs by category")).toBeTruthy();
  const deletes = screen.getAllByRole("button", { name: "Delete" }) as HTMLButtonElement[];
  expect(deletes.map((b) => b.disabled)).toEqual([false, true, false]);
  fireEvent.change(screen.getByRole("combobox", { name: /Category/ }), { target: { value: "1" } });
  // The sum of the one travel cost, in its tile, its row and its category.
  await waitFor(() => expect(screen.getAllByText("€84.50").length).toBeGreaterThan(2));
  expect(screen.queryByText("€312.50")).toBeNull();
});

it("shows currencies and rates", async () => {
  show(<Currencies />);
  expect(await screen.findByText("Swiss franc")).toBeTruthy();
  click("Get today's rates");
  expect(await screen.findByText(/2 rates saved/)).toBeTruthy();
});
