import { afterEach, expect, it, vi } from "vitest";
import { cleanup, render, screen } from "@testing-library/react";
import { createMemoryRouter, RouterProvider } from "react-router";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { mockFetch } from "../../../mock/handle.ts";
import Detail from "./Detail.tsx";
import List from "./List.tsx";
import { mock } from "./mock.ts";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const show = (element: React.ReactNode) => {
  vi.stubGlobal("fetch", mockFetch(mock()));
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <RouterProvider router={createMemoryRouter([{ path: "*", element }])} />
    </QueryClientProvider>,
  );
};

it("shows the project list with its types and statuses", async () => {
  show(<List />);
  expect(await screen.findByText("Website rebuild")).toBeTruthy();
  expect((await screen.findAllByText("Fixed fee")).length).toBeGreaterThan(0);
  expect((await screen.findAllByText("Archived")).length).toBeGreaterThan(0);
});

it("shows the project page with entries, fees and attachments", async () => {
  vi.stubGlobal("fetch", mockFetch(mock()));
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <RouterProvider router={createMemoryRouter([{ path: "/projects/:id", element: <Detail /> }], { initialEntries: ["/projects/1"] })} />
    </QueryClientProvider>,
  );
  expect((await screen.findAllByText("Fixed Fees")).length).toBeGreaterThan(0);
  expect((await screen.findAllByText("Milestones (2)")).length).toBeGreaterThan(0);
  expect((await screen.findAllByText("spec.pdf")).length).toBeGreaterThan(0);
  expect((await screen.findAllByText("Design stage")).length).toBeGreaterThan(0);
});
