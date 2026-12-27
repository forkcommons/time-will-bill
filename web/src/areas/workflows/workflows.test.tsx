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
  expect(screen.getByText("Enabled")).toBeTruthy();
  expect(screen.getByText("Disabled")).toBeTruthy();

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
  expect(screen.getByText("status == done")).toBeTruthy();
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
  expect(screen.getByText("status == done")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Add Condition" }));
  const dialog = await screen.findByRole("dialog");
  fireEvent.change(within(dialog).getByLabelText(/^Field/), { target: { value: "priority" } });
  fireEvent.change(within(dialog).getByLabelText(/^Operator/), { target: { value: "==" } });
  fireEvent.change(within(dialog).getByLabelText(/^Value/), { target: { value: "high" } });
  fireEvent.click(within(dialog).getByRole("button", { name: "Add Condition" }));
  expect(await screen.findByText("priority == high")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Save" }));
  expect(await screen.findByText("Saved successfully")).toBeTruthy();
});
