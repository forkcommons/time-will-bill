import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { createMemoryRouter, RouterProvider } from "react-router";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MeContext, ToastProvider, type Me } from "../../kit";
import { mockFetch } from "../../../mock/handle.ts";
import List from "./List.tsx";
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

function show() {
  vi.stubGlobal("fetch", mockFetch(mock()));
  const router = createMemoryRouter([{ path: "/admin/salesman-email-mappings", element: <List /> }], {
    initialEntries: ["/admin/salesman-email-mappings"],
  });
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

it("lists the salesman email mappings with their resolved address", async () => {
  show();
  expect(await screen.findByText("MM")).toBeTruthy();
  expect(screen.getByText("MM@example.test")).toBeTruthy();
  expect(screen.getAllByText("pb@example.test").length).toBeGreaterThan(0);
  expect(screen.getByText("ZI")).toBeTruthy();
  expect(screen.getByText("Inactive")).toBeTruthy();
});

it("adds a mapping with a pattern and shows its preview", async () => {
  show();
  await screen.findByText("MM");
  fireEvent.click(screen.getByRole("button", { name: "Add Mapping" }));
  const dialog = await screen.findByRole("dialog");
  fireEvent.change(within(dialog).getByLabelText("Salesman Initial", { exact: false }), { target: { value: "jd" } });
  fireEvent.change(within(dialog).getByLabelText("Email Configuration", { exact: false }), { target: { value: "pattern" } });
  fireEvent.change(within(dialog).getByLabelText("Pattern", { exact: false }), { target: { value: "{value}@{value}" } });
  expect(await within(dialog).findByText("JD@JD")).toBeTruthy();
  fireEvent.click(within(dialog).getByRole("button", { name: "Save" }));
  expect(await screen.findByText("JD")).toBeTruthy();
  expect(screen.getByText("JD@JD")).toBeTruthy();
});

it("refuses a mapping for an initial that exists already", async () => {
  show();
  await screen.findByText("MM");
  fireEvent.click(screen.getByRole("button", { name: "Add Mapping" }));
  const dialog = await screen.findByRole("dialog");
  fireEvent.change(within(dialog).getByLabelText("Salesman Initial", { exact: false }), { target: { value: "mm" } });
  fireEvent.change(within(dialog).getByLabelText("Email Address", { exact: false }), { target: { value: "x@example.test" } });
  fireEvent.click(within(dialog).getByRole("button", { name: "Save" }));
  expect((await within(dialog).findAllByText("Mapping for this initial already exists")).length).toBeGreaterThan(0);
});

it("edits a mapping and deletes one after asking", async () => {
  show();
  await screen.findByText("MM");
  fireEvent.click(screen.getAllByRole("button", { name: "Edit" })[0]!);
  const editDialog = await screen.findByRole("dialog");
  expect(within(editDialog).getByLabelText("Salesman Initial", { exact: false })).toHaveProperty("value", "MM");
  fireEvent.click(within(editDialog).getByRole("button", { name: "Cancel" }));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());

  fireEvent.click(screen.getAllByRole("button", { name: "Delete" })[0]!);
  const confirm = await screen.findByRole("dialog");
  expect(within(confirm).getByText("Are you sure you want to delete this mapping?")).toBeTruthy();
  fireEvent.click(within(confirm).getByRole("button", { name: "Delete" }));
  await waitFor(() => expect(screen.queryByText("MM")).toBeNull());
});
