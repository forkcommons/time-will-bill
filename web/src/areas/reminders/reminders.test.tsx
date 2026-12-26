import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { createMemoryRouter, RouterProvider } from "react-router";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { mockFetch } from "../../../mock/handle.ts";
import { ToastProvider } from "../../kit";
import List from "./List.tsx";
import OverdueTasks from "./OverdueTasks.tsx";
import { mock } from "./mock.ts";
import { mock as tasksMock } from "../tasks/mock.ts";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const show = (element: React.ReactNode, path = "/", routes: Parameters<typeof mockFetch>[0] = mock()) => {
  vi.stubGlobal("fetch", mockFetch(routes));
  render(
    <QueryClientProvider client={new QueryClient()}>
      <ToastProvider>
        <RouterProvider router={createMemoryRouter([{ path: "*", element }], { initialEntries: [path] })} />
      </ToastProvider>
    </QueryClientProvider>,
  );
};

it("lists the reminder policies and asks before a delete", async () => {
  show(<List />, "/admin/reminder-policies");
  expect(await screen.findByText("Standard")).toBeTruthy();
  expect(await screen.findByText("Second reminder")).toBeTruthy();
  fireEvent.click(screen.getAllByRole("button", { name: "Delete" })[0]!);
  expect(await screen.findByText("Delete Reminder Policy")).toBeTruthy();
  expect(screen.getByText("The policy and its levels are removed. This cannot be undone.")).toBeTruthy();
});

it("shows overdue tasks and extends their due dates", async () => {
  show(<OverdueTasks />, "/tasks/overdue", [...mock(), ...tasksMock()]);
  expect(await screen.findByText("Draft the handover")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Extend Due Dates" }));
  const date = await screen.findByLabelText("New due date", { exact: false });
  fireEvent.change(date, { target: { value: "2026-04-01" } });
  fireEvent.click(screen.getAllByRole("button", { name: "Extend Due Dates" }).at(-1)!);
  expect(await screen.findByText("Successfully updated 1 task(s)")).toBeTruthy();
});
