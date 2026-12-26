import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { createMemoryRouter, RouterProvider } from "react-router";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { mockFetch } from "../../../mock/handle.ts";
import { MeContext, ToastProvider, type Me } from "../../kit";
import { mock as frameMock } from "../frame/mock.ts";
import TimesheetDay from "./TimesheetDay.tsx";
import TimerPage from "./Timer.tsx";
import TimerWidget from "./TimerWidget.tsx";
import { mock } from "./mock.ts";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
  document.title = "Time Will Bill";
});

const me = {
  user: { id: 1, username: "sam", name: "Sam Example", is_admin: true },
  permissions: ["view_all_time_entries"],
  modules: ["timer", "timesheet", "time_approvals"],
  settings: { currency: "EUR", timezone: "UTC" },
} as unknown as Me;

const show = (element: React.ReactNode, path = "/", pattern = "*", routes = mock()) => {
  vi.stubGlobal("fetch", mockFetch(routes));
  render(
    <QueryClientProvider client={new QueryClient()}>
      <MeContext.Provider value={me}>
        <ToastProvider>
          <RouterProvider router={createMemoryRouter([{ path: pattern, element }], { initialEntries: [path] })} />
        </ToastProvider>
      </MeContext.Provider>
    </QueryClientProvider>,
  );
};

it("shows the day of the timesheet with entries, totals and the copy button", async () => {
  show(<TimesheetDay />, "/timesheet", "/timesheet");
  expect(await screen.findByText("First pass through the annexes")).toBeTruthy();
  expect((await screen.findAllByRole("button", { name: "Track time" })).length).toBeGreaterThan(0);
  expect(await screen.findByText("Copy yesterday")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Copy yesterday" }));
  expect(await screen.findByText("Copied 1 entries from yesterday.")).toBeTruthy();
});

it("shows the timer page with its start form, favourites and focus panel", async () => {
  show(<TimerPage />, "/timer", "/timer");
  expect(await screen.findByRole("heading", { name: "Start New Timer" })).toBeTruthy();
  expect((await screen.findAllByText("Example project")).length).toBeGreaterThan(0);
  expect(await screen.findByText("Focus / Pomodoro")).toBeTruthy();
});

it("puts the running time in the browser tab title", async () => {
  show(<TimerWidget />, "/timer", "/timer", [...frameMock(), ...mock()]);
  expect(await screen.findByText(/^\d\d:\d\d:\d\d$/)).toBeTruthy();
  expect(document.title).toMatch(/^\d\d:\d\d:\d\d · Example project — Time Will Bill$/);
});

it("creates a new task from the day entry dialog", async () => {
  show(<TimesheetDay />, "/timesheet", "/timesheet");
  await screen.findByText("First pass through the annexes");
  fireEvent.click(screen.getAllByRole("button", { name: "Track time" })[0]!);
  const dialog = await screen.findByRole("dialog");
  fireEvent.change(within(dialog).getByLabelText("Project"), { target: { value: "1" } });
  fireEvent.click(within(dialog).getByRole("button", { name: "+ New task" }));
  const taskDialog = await screen.findByRole("dialog", { name: "Create Task" });
  fireEvent.change(within(taskDialog).getByLabelText(/Task Name/), { target: { value: "Fresh task" } });
  fireEvent.click(within(taskDialog).getByRole("button", { name: "Create Task" }));
  await waitFor(() => expect(screen.queryByRole("dialog", { name: "Create Task" })).toBeNull());
});
