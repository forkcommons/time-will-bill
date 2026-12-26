import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { createMemoryRouter, RouterProvider } from "react-router";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { mockFetch } from "../../../mock/handle.ts";
import Filters from "./List.tsx";
import { mock } from "./mock.ts";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const show = (element: React.ReactNode) => {
  vi.stubGlobal("fetch", mockFetch(mock()));
  render(
    <QueryClientProvider client={new QueryClient()}>
      <RouterProvider router={createMemoryRouter([{ path: "*", element }])} />
    </QueryClientProvider>,
  );
};

it("shows saved filters by scope and applies them to their page", async () => {
  show(<Filters />);
  expect(await screen.findByRole("heading", { level: 1, name: "Saved Filters" })).toBeTruthy();
  expect(await screen.findByText("Reports Filters")).toBeTruthy();
  expect(screen.getByText("Tasks Filters")).toBeTruthy();
  expect(screen.getByText("Time entries Filters")).toBeTruthy();
  expect(screen.getByText("Projects Filters")).toBeTruthy();
  expect(screen.getByText("Global Filters")).toBeTruthy();
  expect(screen.getByText("Billable travel")).toBeTruthy();
  expect(screen.getAllByText("Shared").length).toBe(2);
  expect(screen.getByText("No parameters")).toBeTruthy();
  const apply = screen.getAllByRole("link", { name: "Apply filter" });
  expect(apply.map((link) => link.getAttribute("href"))).toContain("/reports?billable=true&tag=travel");
  expect(apply.map((link) => link.getAttribute("href"))).toContain("/time-entries/new?project_id=1&tag=travel");
  expect(apply.map((link) => link.getAttribute("href"))).toContain("/");
});

it("creates, changes and deletes a filter", async () => {
  show(<Filters />);
  expect(await screen.findByText("Billable travel")).toBeTruthy();

  fireEvent.click(screen.getByRole("button", { name: "New Filter" }));
  expect(await screen.findByRole("heading", { name: "New Filter" })).toBeTruthy();
  fireEvent.change(screen.getByLabelText("Filter Name", { exact: false }), { target: { value: "Urgent tasks" } });
  fireEvent.change(screen.getByLabelText("Scope", { exact: false }), { target: { value: "tasks" } });
  fireEvent.change(screen.getByLabelText("Filter values", { exact: false }), { target: { value: "project_id = 7\ntag = urgent" } });
  fireEvent.click(screen.getByRole("button", { name: "Save" }));
  expect(await screen.findByText("Urgent tasks")).toBeTruthy();
  expect(screen.getAllByRole("link", { name: "Apply filter" }).map((link) => link.getAttribute("href"))).toContain(
    "/tasks?project_id=7&tag=urgent",
  );

  fireEvent.click(screen.getByLabelText("Edit Billable travel"));
  expect(await screen.findByRole("heading", { name: "Edit Filter" })).toBeTruthy();
  fireEvent.change(screen.getByLabelText("Filter Name", { exact: false }), { target: { value: "Renamed filter" } });
  fireEvent.click(screen.getByRole("button", { name: "Save" }));
  expect(await screen.findByText("Renamed filter")).toBeTruthy();

  fireEvent.click(screen.getByLabelText("Delete Renamed filter"));
  const dialog = await screen.findByRole("dialog");
  expect(within(dialog).getByText("Are you sure you want to delete this filter?")).toBeTruthy();
  fireEvent.click(within(dialog).getByRole("button", { name: "Delete" }));
  await waitFor(() => expect(screen.queryByText("Renamed filter")).toBeNull());
});
