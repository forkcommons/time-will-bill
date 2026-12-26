import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { createMemoryRouter, RouterProvider } from "react-router";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { mockFetch } from "../../../mock/handle.ts";
import Detail from "./Detail.tsx";
import List from "./List.tsx";
import New from "./New.tsx";
import { mock } from "./mock.ts";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const show = (path: string, at: string, element: React.ReactNode) => {
  vi.stubGlobal("fetch", mockFetch(mock()));
  render(
    <QueryClientProvider client={new QueryClient()}>
      <RouterProvider router={createMemoryRouter([{ path, element }], { initialEntries: [at] })} />
    </QueryClientProvider>,
  );
};

it("lists the invoices with their sums", async () => {
  show("/invoices", "/invoices", <List />);
  expect(await screen.findByText("Total Invoices")).toBeTruthy();
  expect(await screen.findByText("INV-000002")).toBeTruthy();
});

it("lets a draft be edited and keeps a sent one closed", async () => {
  show("/invoices/:id", "/invoices/1", <Detail />);
  expect(await screen.findByRole("button", { name: "Add line" })).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Mark sent" }));
  expect(await screen.findByRole("button", { name: "Make a link" }).catch(() => screen.findByRole("button", { name: "Copy link" }))).toBeTruthy();
  expect(screen.queryByRole("button", { name: "Add line" })).toBeNull();
});

it("offers the unbilled work of the client, ticked", async () => {
  show("/invoices/new", "/invoices/new?client_id=1", <New />);
  expect(await screen.findByRole("checkbox", { name: "Call with the port office" })).toBeTruthy();
});

it("asks before it sends a printed number the client already has", async () => {
  show("/invoices/:id", "/invoices/5", <Detail />);
  fireEvent.click(await screen.findByRole("button", { name: "Mark sent" }));
  expect(await screen.findByText("Number already used")).toBeTruthy();
  expect(screen.getByText(/Send it out with the same number anyway/)).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Use the number anyway" }));
  expect(await screen.findByText("Sent")).toBeTruthy();
});
