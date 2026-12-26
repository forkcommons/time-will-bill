import type { ReactNode } from "react";
import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { createMemoryRouter, RouterProvider, type RouteObject } from "react-router";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { mockFetch } from "../../../mock/handle.ts";
import Detail from "./Detail.tsx";
import List from "./List.tsx";
import MilestoneForm from "./MilestoneForm.tsx";
import { mock } from "./mock.ts";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const show = (routes: RouteObject[], at: string) => {
  vi.stubGlobal("fetch", mockFetch(mock()));
  render(
    <QueryClientProvider client={new QueryClient()}>
      <RouterProvider router={createMemoryRouter(routes, { initialEntries: [at] })} />
    </QueryClientProvider>,
  );
};

const Saved = (): ReactNode => <h1>Saved</h1>;

it("shows the summary tiles and the task list", async () => {
  show([{ path: "/tasks", element: <List /> }], "/tasks");
  expect(await screen.findByText("Review annexes")).toBeTruthy();
  expect(await screen.findByText("All Tasks")).toBeTruthy();
  expect(await screen.findByText("My Tasks")).toBeTruthy();
  expect(await screen.findByRole("link", { name: "Create Task" })).toBeTruthy();
});

it("shows a task with its checklist, dependencies and history", async () => {
  show([{ path: "/tasks/:id", element: <Detail /> }], "/tasks/1");
  expect(await screen.findByText("Review annexes")).toBeTruthy();
  expect(await screen.findByText("Read the schedule")).toBeTruthy();
  expect((await screen.findAllByText("Draft the handover")).length).toBeGreaterThan(0);
  expect(await screen.findByText("History")).toBeTruthy();
});

it("refuses a milestone without a name", async () => {
  show([
    { path: "/projects/:projectId/milestones/new", element: <MilestoneForm /> },
    { path: "/projects/:projectId/milestones", element: <Saved /> },
  ], "/projects/1/milestones/new");
  expect(await screen.findByRole("heading", { name: "New Milestone" })).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Save" }));
  expect((await screen.findAllByText("Please fill in this field.")).length).toBeGreaterThan(0);
  fireEvent.change(screen.getByLabelText("Name", { exact: false }), { target: { value: "Opening" } });
  fireEvent.click(screen.getByRole("button", { name: "Save" }));
  expect(await screen.findByRole("heading", { name: "Saved" })).toBeTruthy();
});

it("filters the task list by more than one project", async () => {
  show([{ path: "/tasks", element: <List /> }], "/tasks");
  expect(await screen.findByText("Review annexes")).toBeTruthy();
  fireEvent.click(screen.getByRole("checkbox", { name: "Pier works" }));
  await waitFor(() => expect(screen.queryByText("Review annexes")).toBeNull());
  expect(await screen.findByText("Order materials")).toBeTruthy();
});

it("starts and stops the timer from the task page", async () => {
  show([{ path: "/tasks/:id", element: <Detail /> }], "/tasks/1");
  expect(await screen.findByText("Review annexes")).toBeTruthy();
  fireEvent.click(await screen.findByRole("button", { name: "Start Timer" }));
  expect(await screen.findByRole("button", { name: "Stop Timer" })).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Stop Timer" }));
  expect(await screen.findByRole("button", { name: "Start Timer" })).toBeTruthy();
});

it("keeps every filter, the search and the sort in the export link", async () => {
  show(
    [{ path: "/tasks", element: <List /> }],
    "/tasks?priority=high&q=Review&sort=name&overdue=1&status=todo&project_ids=1&assigned_to_ids=2&tags=urgent",
  );
  const link = await screen.findByRole("link", { name: "Export" });
  const href = decodeURIComponent(link.getAttribute("href") ?? "");
  expect(href).toContain("priority=high");
  expect(href).toContain("q=Review");
  expect(href).toContain("sort=name");
  expect(href).toContain("overdue=1");
  expect(href).toContain("status=todo");
  expect(href).toContain("project_ids=1");
  expect(href).toContain("assigned_to_ids=2");
  expect(href).toContain("tags=urgent");
});
