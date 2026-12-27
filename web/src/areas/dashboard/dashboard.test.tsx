import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { createMemoryRouter, RouterProvider } from "react-router";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MeContext, ToastProvider, WidgetsContext, type Me, type ShownWidget } from "../../kit";
import { mockFetch } from "../../../mock/handle.ts";
import { mock as dashboardMock } from "./mock.ts";
import { mock as timeMock } from "../time/mock.ts";
import { mock as workdayMock } from "../workday/mock.ts";
import { mock as tasksMock } from "../tasks/mock.ts";
import { mock as leaderboardMock } from "../leaderboard/mock.ts";
import Dashboard from "./Dashboard.tsx";
import {
  InsightsWidget,
  QuickLogWidget,
  RecentEntriesWidget,
  TasksDueWidget,
  TodayProgressWidget,
  TopProjectsWidget,
} from "./Widgets.tsx";

const me = {
  user: { id: 1, username: "sam", name: "Sam Example", is_admin: true },
  permissions: [],
  modules: ["workday", "gamification", "time", "tasks", "timer", "custom_reports", "invoices"],
  settings: { currency: "EUR", language: "en", theme: "light", timezone: "UTC", date_format: "YYYY-MM-DD", time_format: "24h" },
} as unknown as Me;

const routes = [...dashboardMock(), ...timeMock(), ...workdayMock(), ...tasksMock(), ...leaderboardMock()];

const widget = (id: string, label: string, component: ShownWidget["component"]): ShownWidget => ({
  id,
  slot: "dashboard",
  label,
  component,
  load: () => Promise.resolve({ default: component }),
});

const widgets: ShownWidget[] = [
  widget("today_progress", "Today's progress", TodayProgressWidget),
  widget("recent_entries", "Recent entries", RecentEntriesWidget),
  widget("quick_log", "Log time", QuickLogWidget),
  widget("tasks_due_today", "Tasks due today", TasksDueWidget),
  widget("insights", "Insights", InsightsWidget),
  widget("top_projects", "Top projects", TopProjectsWidget),
];

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

function show(element: React.ReactNode, route = "*", initial = "/", withWidgets = false) {
  vi.stubGlobal("fetch", mockFetch(routes));
  const body = (
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <MeContext.Provider value={me}>
        <ToastProvider>
          <RouterProvider router={createMemoryRouter([{ path: route, element }], { initialEntries: [initial] })} />
        </ToastProvider>
      </MeContext.Provider>
    </QueryClientProvider>
  );
  render(
    withWidgets ? (
      <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
        <MeContext.Provider value={me}>
          <ToastProvider>
            <WidgetsContext.Provider value={widgets}>
              <RouterProvider router={createMemoryRouter([{ path: route, element }], { initialEntries: [initial] })} />
            </WidgetsContext.Provider>
          </ToastProvider>
        </MeContext.Provider>
      </QueryClientProvider>
    ) : body,
  );
}

it("shows the timer, the alerts and the widgets, and starts a timer", async () => {
  show(<Dashboard />, "/", "/", true);
  expect(await screen.findByRole("heading", { name: "Dashboard", level: 1 })).toBeTruthy();
  expect(await screen.findByText("Overdue invoices")).toBeTruthy();
  expect(await screen.findByText("Working time limit exceeded")).toBeTruthy();
  expect(await screen.findByText("Today's progress")).toBeTruthy();
  expect(await screen.findByText("Recent Entries")).toBeTruthy();
  expect(await screen.findByText("Top Projects (30 days)")).toBeTruthy();
  // Start a new timer from the dialog.
  fireEvent.click(screen.getByRole("button", { name: "Start Timer" }));
  const dialog = await screen.findByRole("dialog", { name: "Start Timer" });
  fireEvent.change(within(dialog).getByLabelText("Project"), { target: { value: "1" } });
  fireEvent.click(within(dialog).getByRole("button", { name: "Start Timer" }));
  expect(await screen.findByText("Timer started successfully")).toBeTruthy();
});

it("customizes the layout: removes, adds back, saves and confirms a reset", async () => {
  show(<Dashboard />, "/", "/", true);
  await screen.findByRole("heading", { name: "Dashboard", level: 1 });
  fireEvent.click(await screen.findByRole("button", { name: "Customize layout" }));
  const toolbar = await screen.findByRole("toolbar", { name: "Dashboard layout" });
  expect(within(toolbar).getByText("Editing layout")).toBeTruthy();
  // Remove a widget, then add it back from the list.
  fireEvent.click(await screen.findByRole("button", { name: "Remove Top projects" }));
  expect(screen.queryByText("Top Projects (30 days)")).toBeNull();
  fireEvent.click(within(toolbar).getByRole("button", { name: "Add" }));
  fireEvent.click(await screen.findByRole("button", { name: "Add Top projects" }));
  expect(await screen.findByText("Top Projects (30 days)")).toBeTruthy();
  // Remove it again and save.
  fireEvent.click(await screen.findByRole("button", { name: "Remove Top projects" }));
  fireEvent.click(within(toolbar).getByRole("button", { name: "Save changes" }));
  expect(await screen.findByText("Dashboard layout saved")).toBeTruthy();
  // Reset from the edit bar and confirm.
  fireEvent.click(await screen.findByRole("button", { name: "Customize layout" }));
  const again = await screen.findByRole("toolbar", { name: "Dashboard layout" });
  fireEvent.click(within(again).getByRole("button", { name: "Reset" }));
  const confirm = await screen.findByRole("dialog", { name: "Reset dashboard layout to defaults?" });
  fireEvent.click(within(confirm).getByRole("button", { name: "Reset" }));
  expect(await screen.findByText("Dashboard layout reset")).toBeTruthy();
});

it("moves and resizes a widget with the keyboard", async () => {
  show(<Dashboard />, "/", "/", true);
  await screen.findByRole("heading", { name: "Dashboard", level: 1 });
  fireEvent.click(await screen.findByRole("button", { name: "Customize layout" }));
  const handle = await screen.findByRole("button", { name: /^Move Today's progress/ });
  fireEvent.keyDown(handle, { key: "ArrowRight" });
  expect(await screen.findByText(/Moved Today's progress to column 2, row \d+/)).toBeTruthy();
  fireEvent.keyDown(handle, { key: "ArrowLeft", shiftKey: true });
  expect(await screen.findByText(/Resized Today's progress to 7 columns/)).toBeTruthy();
});

it("logs time from the quick log widget", async () => {
  show(<QuickLogWidget />);
  expect(await screen.findByText("Record past hours without starting a timer")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Log Time" }));
  fireEvent.change(screen.getByLabelText("Duration", { exact: false }), { target: { value: "2:30" } });
  fireEvent.click(screen.getAllByRole("button", { name: "Log Time" }).at(-1)!);
  expect(await screen.findByText("Time entry created successfully")).toBeTruthy();
});

it("marks a task due today complete", async () => {
  show(<TasksDueWidget />);
  const box = await screen.findByLabelText("Mark complete: Review the lease");
  fireEvent.click(box);
  expect(await screen.findByText("Task marked complete")).toBeTruthy();
});

it("shows the insights with the value chart and badges", async () => {
  show(<InsightsWidget />);
  expect(await screen.findByText("Value insights")).toBeTruthy();
  expect((await screen.findAllByText(/Most productive day/)).length).toBeGreaterThan(0);
  expect((await screen.findAllByText(/Monday/)).length).toBeGreaterThan(0);
  expect((await screen.findAllByText(/Estimated value tracked/)).length).toBeGreaterThan(0);
  expect(await screen.findByText("This week vs last week")).toBeTruthy();
  expect(await screen.findByText("Leaderboard")).toBeTruthy();
});
