import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { createMemoryRouter, RouterProvider } from "react-router";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { ToastProvider, type Me } from "../../kit";
import { MeContext } from "../../kit/me.ts";
import { mockFetch } from "../../../mock/handle.ts";
import RecurringTaskList from "./List.tsx";
import RecurringTaskDetail from "./Detail.tsx";
import RecurringTaskForm from "./Form.tsx";
import { mock } from "./mock.ts";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const me: Me = {
  user: { id: 1, username: "sam", name: "Sam Example", is_admin: false },
  permissions: [],
  modules: ["recurring_tasks"],
  settings: { currency: "EUR", hours_format: "decimal" },
};

function show(element: React.ReactNode, path = "/") {
  vi.stubGlobal("fetch", mockFetch(mock()));
  const router = createMemoryRouter(
    [
      { path: "/recurring-tasks", element },
      { path: "/recurring-tasks/new", element },
      { path: "/recurring-tasks/:id", element },
      { path: "/recurring-tasks/:id/edit", element },
      { path: "*", element },
    ],
    { initialEntries: [path] },
  );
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

it("lists recurring tasks with their schedule and runs one now", async () => {
  show(<RecurringTaskList />);
  expect(await screen.findByRole("heading", { level: 1, name: "Recurring Tasks" })).toBeTruthy();
  expect(await screen.findByText("Weekly team meeting")).toBeTruthy();
  expect(screen.getByText("Monthly report")).toBeTruthy();
  // The default filter is All, so the inactive template is shown too.
  expect(screen.getByText("Old checklist")).toBeTruthy();
  fireEvent.click(screen.getAllByRole("button", { name: "Actions" })[0]!);
  fireEvent.click(await screen.findByRole("menuitem", { name: "Run now" }));
  expect(await screen.findByText("Task created successfully")).toBeTruthy();
});

it("shows the detail of a recurring task", async () => {
  show(<RecurringTaskDetail />, "/recurring-tasks/1");
  expect(await screen.findByRole("heading", { level: 1, name: "Weekly team meeting" })).toBeTruthy();
  expect(screen.getByText("Template Details")).toBeTruthy();
  expect(screen.getByText("Task Settings")).toBeTruthy();
  expect(screen.getAllByText("Sam Example, Ann Example").length).toBeGreaterThan(0);
  expect(screen.getByRole("link", { name: "Edit" })).toBeTruthy();
  expect(screen.getByRole("button", { name: "Delete" })).toBeTruthy();
});

it("creates a recurring task from the form", async () => {
  show(<RecurringTaskForm />, "/recurring-tasks/new");
  expect(await screen.findByRole("heading", { level: 1, name: "Create Recurring Task" })).toBeTruthy();
  fireEvent.change(await screen.findByLabelText("Task Name Template", { exact: false }), {
    target: { value: "Daily check" },
  });
  await waitFor(() => expect(screen.getByLabelText("Project", { exact: false })).toBeTruthy());
  fireEvent.change(screen.getByLabelText("Project", { exact: false }), { target: { value: "1" } });
  fireEvent.change(screen.getByLabelText("Next Run Date", { exact: false }), {
    target: { value: "2026-03-05" },
  });
  fireEvent.click(screen.getByRole("button", { name: "Save" }));
  expect(await screen.findByText("Recurring task created successfully")).toBeTruthy();
});

it("removes a recurring task after asking", async () => {
  show(<RecurringTaskList />);
  await screen.findByText("Weekly team meeting");
  fireEvent.click(screen.getAllByRole("button", { name: "Actions" })[0]!);
  fireEvent.click(await screen.findByRole("menuitem", { name: "Delete" }));
  const dialog = await screen.findByRole("dialog");
  fireEvent.click(dialog.querySelector("button.btn.danger") as HTMLButtonElement);
  await waitFor(() => expect(screen.queryByText("Weekly team meeting")).toBeNull());
  expect(await screen.findByText("Recurring task deleted")).toBeTruthy();
});
