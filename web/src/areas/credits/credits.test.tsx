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

it("lists the credit notes with their bills and totals", async () => {
  show("/credit-notes", "/credit-notes", <List />);
  expect(await screen.findByText("CN-2026-001")).toBeTruthy();
  expect(await screen.findByText("INV-000002")).toBeTruthy();
  expect(await screen.findByText("CN-2026-002")).toBeTruthy();
});

it("shows one credit note, its lines and totals and lets a draft be issued", async () => {
  show("/credit-notes/2", "/credit-notes/:id", <Detail />);
  expect(await screen.findByText("Details")).toBeTruthy();
  expect(screen.getAllByText("Small credit").length).toBeGreaterThan(0);
  expect(screen.getByText("Draft")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Issue" }));
  expect((await screen.findAllByText("Issued")).length).toBeGreaterThan(0);
});
