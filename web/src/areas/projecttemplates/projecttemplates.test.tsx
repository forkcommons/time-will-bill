import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { createMemoryRouter, RouterProvider } from "react-router";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { mockFetch } from "../../../mock/handle.ts";
import { MeContext, type Me } from "../../kit";
import Create from "./Create.tsx";
import List from "./List.tsx";
import { mock } from "./mock.ts";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const me: Me = {
  user: { id: 1, username: "sam", name: "Sam Example", is_admin: true },
  permissions: [],
  modules: ["projects", "project_templates"],
  settings: { currency: "EUR", timezone: "UTC", week_start_day: 1, time_format: "24h" },
};

const show = (element: React.ReactNode) => {
  vi.stubGlobal("fetch", mockFetch(mock()));
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <MeContext.Provider value={me}>
        <RouterProvider router={createMemoryRouter([{ path: "*", element }])} />
      </MeContext.Provider>
    </QueryClientProvider>,
  );
};

it("shows the templates with visibility and uses", async () => {
  show(<List />);
  expect((await screen.findAllByText("Web development")).length).toBeGreaterThan(0);
  expect((await screen.findAllByText("Monthly retainer")).length).toBeGreaterThan(0);
  expect((await screen.findAllByText("Public")).length).toBeGreaterThan(0);
});

it("adds a task row in the template form", async () => {
  show(<Create />);
  expect((await screen.findAllByLabelText("Task Name", { exact: false })).length).toBe(1);
  fireEvent.click(screen.getByRole("button", { name: "Add Task" }));
  expect((await screen.findAllByLabelText("Task Name", { exact: false })).length).toBe(2);
});
