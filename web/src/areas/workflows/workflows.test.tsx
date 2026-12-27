import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { createMemoryRouter, RouterProvider } from "react-router";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MeContext, ToastProvider, type Me } from "../../kit";
import { mockFetch } from "../../../mock/handle.ts";
import List from "./List.tsx";
import View from "./View.tsx";
import Templates from "./Templates.tsx";
import Builder from "./Builder.tsx";
import Form from "./Form.tsx";
import { mock } from "./mock.ts";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const me: Me = {
  user: { id: 1, username: "sam", name: "Sam Example", is_admin: true },
  permissions: [],
  modules: [],
  settings: { currency: "EUR", language: "en", theme: "light" },
};

function show(path: string, pattern: string, element: React.ReactNode) {
  vi.stubGlobal("fetch", mockFetch(mock()));
  const router = createMemoryRouter([{ path: pattern, element }], { initialEntries: [path] });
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

it("lists workflows with their last run, toggles and deletes after asking", async () => {
  show("/workflows", "/workflows", <List />);
  expect(await screen.findByText("Notify on task completion")).toBeTruthy();
  expect(screen.getByText("Log time on invoice paid")).toBeTruthy();
  expect(screen.getByText("OK")).toBeTruthy();
  expect(screen.getAllByText("Enabled").length).toBeGreaterThan(0);
  expect(screen.getAllByText("Disabled").length).toBeGreaterThan(0);

  const row = screen.getByText("Notify on task completion").closest("tr")!;
  fireEvent.click(within(row).getByRole("button", { name: "Disable" }));
  await waitFor(() => expect(within(row).getByRole("button", { name: "Enable" })).toBeTruthy());

  fireEvent.click(within(row).getByRole("button", { name: "Delete" }));
  const dialog = await screen.findByRole("dialog");
  expect(within(dialog).getByText(/The rule and its run history are lost\./)).toBeTruthy();
  fireEvent.click(within(dialog).getByRole("button", { name: "Delete" }));
  await waitFor(() => expect(screen.queryByText("Notify on task completion")).toBeNull());
});

it("shows a workflow, its conditions and history, and runs a test", async () => {
  show("/workflows/1", "/workflows/:id", <View />);
  expect(await screen.findByRole("heading", { name: "Notify on task completion" })).toBeTruthy();
  expect(screen.getByText("status is done")).toBeTruthy();
  expect(screen.getByText("Send Notification")).toBeTruthy();
  expect(screen.getAllByText("Success").length).toBeGreaterThan(0);
  expect(screen.getByText("Some actions failed")).toBeTruthy();

  fireEvent.click(screen.getByRole("button", { name: "Test Workflow" }));
  expect((await screen.findAllByText("Workflow executed successfully")).length).toBeGreaterThan(0);
  expect(screen.getAllByText("Success").length).toBeGreaterThan(1);
});

it("lists templates and creates a rule from a public one", async () => {
  show("/workflows/templates", "/workflows/templates", <Templates />);
  expect(await screen.findByText("Welcome task")).toBeTruthy();
  expect(screen.getByText("Monthly reminder")).toBeTruthy();
  expect(screen.getByText("Used 2 times")).toBeTruthy();
  fireEvent.click(screen.getAllByRole("button", { name: "Use Template" })[0]!);
  expect(await screen.findByText("Workflow created from template")).toBeTruthy();
});

it("adds a condition in the visual builder and saves the graph", async () => {
  show("/workflows/1/builder", "/workflows/:id/builder", <Builder />);
  expect(await screen.findByRole("heading", { name: "Visual Builder" })).toBeTruthy();
  expect(screen.getByText("status is done")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Add Condition" }));
  const dialog = await screen.findByRole("dialog");
  fireEvent.change(within(dialog).getByLabelText(/^Field/), { target: { value: "new_status" } });
  fireEvent.change(within(dialog).getByLabelText(/^Comparison/), { target: { value: "==" } });
  fireEvent.change(within(dialog).getByLabelText(/^Value/), { target: { value: "high" } });
  fireEvent.click(within(dialog).getByRole("button", { name: "Add Condition" }));
  expect((await screen.findAllByText(/New status is high/)).length).toBeGreaterThan(0);
  fireEvent.click(screen.getByRole("button", { name: "Save" }));
  expect(await screen.findByText("Saved successfully")).toBeTruthy();
});

function showForm(path: string, id: string, onRequest?: (path: string, init?: RequestInit) => void) {
  const base = mockFetch(mock());
  vi.stubGlobal("fetch", async (input: string | URL, init?: RequestInit) => {
    onRequest?.(String(input), init);
    return base(input, init);
  });
  const router = createMemoryRouter(
    [
      { path: "/workflows/new", element: <Form /> },
      { path: "/workflows/:id/edit", element: <Form /> },
      { path: "/workflows/:id", element: <div>Rule page</div> },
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
  return id;
}

it("edits an old rule with lists and fields, a plain sentence and a dry try", async () => {
  showForm("/workflows/1/edit", "1");
  expect(await screen.findByRole("heading", { name: "Edit Workflow" })).toBeTruthy();
  // No JSON box: the old condition and action open as normal fields.
  expect(screen.queryByLabelText(/JSON/i)).toBeNull();
  expect((await screen.findAllByText(/status is done/)).length).toBeGreaterThan(0);
  expect((await screen.findAllByText(/send a notification/)).length).toBeGreaterThan(0);
  expect(screen.getByDisplayValue("Task done")).toBeTruthy();
  expect(screen.getByDisplayValue("{{task.name}} is complete")).toBeTruthy();
  // Try it checks the draft and changes nothing.
  fireEvent.click(screen.getByRole("button", { name: "Try it" }));
  const dialog = await screen.findByRole("dialog", { name: "Try it" });
  fireEvent.click(within(dialog).getByRole("button", { name: "Try it" }));
  expect(await within(dialog).findByText("These conditions match. These actions would run:")).toBeTruthy();
  expect(within(dialog).getByText("Nothing was changed by this try.")).toBeTruthy();
  fireEvent.click(within(dialog).getByRole("button", { name: "Done" }));
  // Add a condition with the lists and fields and save.
  fireEvent.click(screen.getByRole("button", { name: "Add Condition" }));
  fireEvent.change(screen.getAllByLabelText("Field").at(-1)!, { target: { value: "new_status" } });
  fireEvent.change(screen.getAllByLabelText("Value").at(-1)!, { target: { value: "done" } });
  expect((await screen.findAllByText(/New status is done/)).length).toBeGreaterThan(0);
  fireEvent.click(screen.getByRole("button", { name: "Save" }));
  expect(await screen.findByText("Workflow updated successfully")).toBeTruthy();
  expect(await screen.findByText("Rule page")).toBeTruthy();
});

it("names the saved fields, comparisons and actions that the form cannot show", async () => {
  let saved: Record<string, unknown> | null = null;
  showForm("/workflows/3/edit", "3", (path, init) => {
    if (path === "/api/workflows/3" && init?.method === "PUT") saved = JSON.parse(String(init.body)) as Record<string, unknown>;
  });
  expect(await screen.findByRole("heading", { name: "Edit Workflow" })).toBeTruthy();
  expect(await screen.findByRole("option", { name: "Saved field: status" })).toBeTruthy();
  expect(screen.getByRole("option", { name: "Saved comparison: custom_op" })).toBeTruthy();
  expect(screen.getByText("Kept as saved: extra_key")).toBeTruthy();
  expect(screen.getByText("Saved action")).toBeTruthy();
  expect(screen.getByText("is kept as it was saved.")).toBeTruthy();
  expect(screen.getByText("Kept as saved: extra_flag")).toBeTruthy();
  // Saving keeps what the form cannot show exactly as it was.
  fireEvent.click(screen.getByRole("button", { name: "Save" }));
  expect(await screen.findByText("Workflow updated successfully")).toBeTruthy();
  const body = saved as Record<string, unknown> | null;
  expect(body).toBeTruthy();
  const conditions = (body?.trigger_conditions ?? []) as Record<string, unknown>[];
  expect(conditions[0]?.extra_key).toBe("keep");
  expect(conditions[0]?.operator).toBe("custom_op");
  const actions = (body?.actions ?? []) as Record<string, unknown>[];
  expect(actions[0]?.type).toBe("mystery_action");
  expect(actions[0]?.foo).toBe("bar");
  expect(actions[1]?.extra_flag).toBe("keep");
});

it("keeps a numeric condition value as a number in the editor", async () => {
  const { ConditionRowEditor } = await import("./RuleEditor.tsx");
  let changed: Record<string, unknown> | null = null;
  render(
    <ConditionRowEditor
      condition={{ field: "duration_seconds", operator: ">", value: 0 }}
      trigger="time_logged"
      onChange={(next) => {
        changed = next as unknown as Record<string, unknown>;
      }}
    />,
  );
  fireEvent.change(screen.getByLabelText("Value"), { target: { value: "60" } });
  expect(changed).toBeTruthy();
  expect((changed as unknown as Record<string, unknown>).value).toBe(60);
});
