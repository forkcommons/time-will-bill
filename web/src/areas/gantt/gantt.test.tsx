import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { createMemoryRouter, RouterProvider } from "react-router";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { ToastProvider, type Me } from "../../kit";
import { MeContext } from "../../kit/me.ts";
import { mockFetch } from "../../../mock/handle.ts";
import GanttPage from "./Gantt.tsx";
import { mock } from "./mock.ts";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const me: Me = {
  user: { id: 1, username: "sam", name: "Sam Example", is_admin: true },
  permissions: [],
  modules: ["gantt"],
  settings: { currency: "EUR", hours_format: "decimal", timezone: "UTC" },
};

function show() {
  vi.stubGlobal("fetch", mockFetch(mock()));
  const router = createMemoryRouter([{ path: "*", element: <GanttPage /> }], { initialEntries: ["/gantt"] });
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

it("shows the projects and tasks of the timeline with their progress", async () => {
  show();
  expect(await screen.findByRole("heading", { level: 1, name: "Gantt Chart" })).toBeTruthy();
  expect(await screen.findByRole("link", { name: "Open Website rebuild" })).toBeTruthy();
  expect(screen.getByRole("link", { name: "Open Design" })).toBeTruthy();
  expect(screen.getByRole("link", { name: "Open Build" })).toBeTruthy();
  expect(screen.getByRole("link", { name: "Open Mobile app" })).toBeTruthy();
  expect(screen.getByRole("link", { name: "Open Empty project" })).toBeTruthy();
  expect(screen.getAllByText("50%").length).toBeGreaterThan(0);
  expect(screen.getByRole("button", { name: "Refresh" })).toBeTruthy();
  expect(screen.getByRole("link", { name: "Add task" })).toBeTruthy();
});

it("filters by project and by date range", async () => {
  show();
  await screen.findByRole("link", { name: "Open Mobile app" });
  fireEvent.change(screen.getByLabelText("Project"), { target: { value: "2" } });
  await waitFor(() => expect(screen.queryByRole("link", { name: "Open Website rebuild" })).toBeNull());
  expect(await screen.findByRole("link", { name: "Open Set up" })).toBeTruthy();
  expect(screen.queryByRole("link", { name: "Open Design" })).toBeNull();
  // The project list keeps all projects after filtering.
  expect(screen.getByRole("option", { name: "Website rebuild" })).toBeTruthy();

  fireEvent.change(screen.getByLabelText("Project"), { target: { value: "" } });
  await screen.findByRole("link", { name: "Open Design" });
  const tomorrow = new Date(Date.now() + 86_400_000).toISOString().slice(0, 10);
  fireEvent.change(screen.getByLabelText("Start Date"), {
    target: { value: tomorrow },
  });
  await waitFor(() => expect(screen.queryByRole("link", { name: "Open Design" })).toBeNull());
  expect(await screen.findByRole("link", { name: "Open Build" })).toBeTruthy();
  expect(screen.getByRole("link", { name: "Open Launch" })).toBeTruthy();
});
