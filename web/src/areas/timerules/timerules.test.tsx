import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { createMemoryRouter, RouterProvider } from "react-router";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { ToastProvider, type Me } from "../../kit";
import { MeContext } from "../../kit/me.ts";
import { mockFetch } from "../../../mock/handle.ts";
import Overtime from "./Overtime.tsx";
import RecurringList from "./RecurringList.tsx";
import RecurringEdit from "./RecurringEdit.tsx";
import { mock } from "./mock.ts";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const me: Me = {
  user: { id: 1, username: "sam", name: "Sam Example", is_admin: false },
  permissions: [],
  modules: ["analytics"],
  settings: { currency: "EUR", hours_format: "decimal" },
};

function show(element: React.ReactNode, path = "/") {
  vi.stubGlobal("fetch", mockFetch(mock()));
  const router = createMemoryRouter([{ path: "*", element }], { initialEntries: [path] });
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

it("shows the overtime of the period with the three levels", async () => {
  show(<Overtime />);
  expect(await screen.findByRole("heading", { level: 1, name: "Overtime" })).toBeTruthy();
  expect(await screen.findByText("Double Time Hours")).toBeTruthy();
  expect(screen.getByText("Daily Breakdown")).toBeTruthy();
  expect(screen.getByText("Sam Example")).toBeTruthy();
});

it("lists recurring blocks and makes entries now", async () => {
  show(<RecurringList />);
  expect(await screen.findByRole("heading", { level: 1, name: "Recurring Time Blocks" })).toBeTruthy();
  expect(await screen.findByText("Morning standup")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Generate now" }));
  expect(await screen.findByText("Created 2 entries")).toBeTruthy();
});

it("creates a recurring block from the form", async () => {
  show(<RecurringEdit />, "/recurring-blocks/new");
  expect(await screen.findByRole("heading", { level: 1, name: "New Recurring Block" })).toBeTruthy();
  fireEvent.change(await screen.findByLabelText("Name", { exact: false }), { target: { value: "New block" } });
  fireEvent.change(screen.getByLabelText("Project", { exact: false }), { target: { value: "1" } });
  fireEvent.click(screen.getByRole("button", { name: "Save" }));
  expect(await screen.findByText("Recurring block saved")).toBeTruthy();
});

it("removes a recurring block after asking", async () => {
  show(<RecurringList />);
  await screen.findByText("Morning standup");
  fireEvent.click(screen.getByRole("button", { name: "Delete" }));
  const dialog = await screen.findByRole("dialog");
  fireEvent.click(dialog.querySelector("button.btn.danger") as HTMLButtonElement);
  await waitFor(() => expect(screen.queryByText("Morning standup")).toBeNull());
});
