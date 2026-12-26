import { afterEach, expect, it, vi } from "vitest";
import { cleanup, render, screen } from "@testing-library/react";
import { createMemoryRouter, RouterProvider } from "react-router";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { mockFetch } from "../../../mock/handle.ts";
import Feed from "./Feed.tsx";
import AuditList from "./AuditList.tsx";
import AuditDetail from "./AuditDetail.tsx";
import Widget from "./Widget.tsx";
import { mock } from "./mock.ts";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const show = (element: React.ReactNode, path = "/", routePath = "*") => {
  vi.stubGlobal("fetch", mockFetch(mock()));
  render(
    <QueryClientProvider client={new QueryClient()}>
      <RouterProvider router={createMemoryRouter([{ path: routePath, element }], { initialEntries: [path] })} />
    </QueryClientProvider>,
  );
};

it("shows the activity feed with its filters", async () => {
  show(<Feed />);
  expect(await screen.findByText("Activity Feed")).toBeTruthy();
  expect((await screen.findAllByText("Sam Example")).length).toBeGreaterThan(0);
  expect(await screen.findByText("Created project \"Harbour lease\"")).toBeTruthy();
  expect(await screen.findByText("7 entries")).toBeTruthy();
  expect(screen.getByLabelText("Entity Type")).toBeTruthy();
});

it("shows the audit logs and their detail", async () => {
  show(<AuditList />);
  expect(await screen.findByText("Audit Logs")).toBeTruthy();
  expect((await screen.findAllByText("Harbour lease")).length).toBeGreaterThan(0);
  expect(await screen.findByText("3 entries")).toBeTruthy();
});

it("shows the before and after states of one audit log", async () => {
  show(<AuditDetail />, "/audit-logs/2", "/audit-logs/:id");
  expect(await screen.findByText("Audit Log Details")).toBeTruthy();
  expect(await screen.findByText("Field Change Details")).toBeTruthy();
  expect(await screen.findByText("Harbour lease 2026")).toBeTruthy();
  expect(screen.getByText("Request Information")).toBeTruthy();
});

it("shows recent activity on the dashboard widget", async () => {
  show(<Widget />);
  expect(await screen.findByText("Recent Activity")).toBeTruthy();
  expect((await screen.findAllByText("Sam Example")).length).toBeGreaterThan(0);
});

it("keeps the feed setting switch", async () => {
  show(<Widget />);
  expect(await screen.findByLabelText("Filter")).toBeTruthy();
});
