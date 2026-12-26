import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { createMemoryRouter, RouterProvider } from "react-router";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { ToastProvider, type Me } from "../../kit";
import { MeContext } from "../../kit/me.ts";
import { mockFetch, type MockRoute } from "../../../mock/handle.ts";
import { mock as tasksMock } from "../tasks/mock.ts";
import { mock as timeMock } from "../time/mock.ts";
import KanbanBoard from "./Board.tsx";
import KanbanColumns from "./Columns.tsx";
import ColumnForm from "./ColumnForm.tsx";
import BoardTemplates from "./Templates.tsx";
import { mock } from "./mock.ts";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const me: Me = {
  user: { id: 1, username: "sam", name: "Sam Example", is_admin: true },
  permissions: ["manage_kanban"],
  modules: ["kanban", "tasks", "timer"],
  settings: { currency: "EUR", hours_format: "decimal" },
};

function show(element: React.ReactNode, path = "/", routes: MockRoute[] = mock()) {
  vi.stubGlobal("fetch", mockFetch(routes));
  const router = createMemoryRouter(
    [
      { path: "/kanban", element },
      { path: "/kanban/columns", element },
      { path: "/kanban/columns/new", element },
      { path: "/kanban/columns/:id/edit", element },
      { path: "/kanban/templates", element },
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

const allMocks = (): MockRoute[] => [...mock(), ...tasksMock(), ...timeMock()];

it("shows the board with columns, WIP limits and cards, and filters by project", async () => {
  show(<KanbanBoard />, "/kanban", allMocks());
  expect(await screen.findByRole("heading", { level: 1, name: "Kanban Board" })).toBeTruthy();
  expect(await screen.findByText("Build the form")).toBeTruthy();
  expect(screen.getByText("Launch checklist")).toBeTruthy();
  expect(screen.getByText(/WIP limit: 2/)).toBeTruthy();
  expect(screen.getByText("Sam Example, Ann Example")).toBeTruthy();
  // The running timer marks its task and offers to stop.
  expect(screen.getByRole("button", { name: "Stop Timer" })).toBeTruthy();

  fireEvent.click(screen.getByRole("button", { name: "Project: All Projects" }));
  fireEvent.click(await screen.findByRole("menuitemradio", { name: "Mobile app" }));
  await waitFor(() => expect(screen.queryByText("Build the form")).toBeNull());
  expect(await screen.findByText("Set up the shop")).toBeTruthy();
  expect(screen.queryByText("Launch checklist")).toBeTruthy();
});

it("moves a task to the next column with the arrow keys and starts and stops a timer", async () => {
  show(<KanbanBoard />, "/kanban", allMocks());
  await screen.findByText("Build the form");
  const handle = screen.getByRole("button", {
    name: "Move Build the form: drag it, or use the arrow keys",
  });
  fireEvent.keyDown(handle, { key: "ArrowRight" });
  expect(await screen.findByText("Task moved to {column}".replace("{column}", "Review"))).toBeTruthy();

  fireEvent.click(screen.getAllByRole("button", { name: "Start Timer" })[0]!);
  expect(await screen.findByText("Timer started")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Stop Timer" }));
  expect(await screen.findByText("Timer stopped")).toBeTruthy();
});

it("manages columns: toggles, reorders, applies and saves templates and deletes a free column", async () => {
  show(<KanbanColumns />, "/kanban/columns", allMocks());
  expect(await screen.findByRole("heading", { level: 1, name: "Manage Kanban Columns" })).toBeTruthy();
  expect(await screen.findByText("Testing")).toBeTruthy();
  expect(screen.getAllByText("System").length).toBe(3);

  fireEvent.click(screen.getAllByRole("button", { name: "Deactivate" })[0]!);
  expect(await screen.findByText("Column deactivated")).toBeTruthy();

  const handles = screen.getAllByRole("button", { name: /Move / });
  fireEvent.keyDown(handles[0]!, { key: "ArrowDown" });
  expect(await screen.findByText("Columns reordered successfully")).toBeTruthy();

  // Save the current columns as a template.
  fireEvent.click(screen.getByRole("button", { name: "Save as Template" }));
  const dialog = await screen.findByRole("dialog");
  fireEvent.change(dialog.querySelector("#name, input") as HTMLInputElement, {
    target: { value: "My board" },
  });
  fireEvent.click(screen.getByRole("button", { name: "Save Template" }));
  expect(await screen.findByText(/saved with 5 columns/)).toBeTruthy();

  // Delete the free custom column after asking.
  const row = (await screen.findByText("Testing")).closest("li") as HTMLElement;
  fireEvent.click(row.querySelector("button.btn.danger") as HTMLButtonElement);
  const confirm = await screen.findByRole("dialog");
  fireEvent.click(confirm.querySelector("button.btn.danger") as HTMLButtonElement);
  await waitFor(() => expect(screen.queryByText("Testing")).toBeNull());
});

it("applies a template to a project board and skips columns that already exist", async () => {
  show(<KanbanColumns />, "/kanban/columns?project_id=2", mock());
  await screen.findByRole("heading", { level: 1, name: "Manage Kanban Columns" });
  await screen.findByText("Backlog");
  fireEvent.change(screen.getByLabelText("Apply template", { exact: false }), {
    target: { value: "1" },
  });
  fireEvent.click(screen.getByRole("button", { name: "Apply" }));
  expect(await screen.findByText("Applied template: 1 columns added")).toBeTruthy();
  expect(await screen.findByText("Review")).toBeTruthy();
});

it("creates a column with the key made from the label", async () => {
  show(<ColumnForm />, "/kanban/columns/new", mock());
  expect(await screen.findByRole("heading", { level: 1, name: "Create Kanban Column" })).toBeTruthy();
  fireEvent.change(await screen.findByLabelText("Column Label", { exact: false }), {
    target: { value: "Blocked Work" },
  });
  fireEvent.change(screen.getByLabelText("WIP Limit", { exact: false }), { target: { value: "3" } });
  fireEvent.click(screen.getByRole("button", { name: "Create Column" }));
  expect(await screen.findByText("Column created successfully")).toBeTruthy();
});

it("edits a column and shows its fixed key and scope", async () => {
  show(<ColumnForm />, "/kanban/columns/1/edit", mock());
  expect(await screen.findByRole("heading", { level: 1, name: "Edit Kanban Column" })).toBeTruthy();
  expect(screen.getByText("The key cannot be changed after creation")).toBeTruthy();
  expect(screen.getByText("This is a global column (for all projects)")).toBeTruthy();
  fireEvent.change(screen.getByLabelText("Column Label", { exact: false }), {
    target: { value: "Ideas" },
  });
  fireEvent.change(screen.getByLabelText("WIP Limit", { exact: false }), { target: { value: "4" } });
  fireEvent.click(screen.getByRole("button", { name: "Save Changes" }));
  expect(await screen.findByText("Column updated successfully")).toBeTruthy();
});

it("lists board templates and deletes one after asking", async () => {
  show(<BoardTemplates />, "/kanban/templates", mock());
  expect(await screen.findByRole("heading", { level: 1, name: "Kanban Board Templates" })).toBeTruthy();
  expect(await screen.findByText("Standard Board")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Delete" }));
  const dialog = await screen.findByRole("dialog");
  fireEvent.click(dialog.querySelector("button.btn.danger") as HTMLButtonElement);
  await waitFor(() => expect(screen.queryByText("Standard Board")).toBeNull());
  expect(await screen.findByText(/Template "Standard Board" deleted/)).toBeTruthy();
});
