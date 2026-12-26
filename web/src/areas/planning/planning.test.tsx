import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { createMemoryRouter, RouterProvider } from "react-router";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MeContext, ToastProvider, type Me } from "../../kit";
import { mockFetch } from "../../../mock/handle.ts";
import Forecast from "./Forecast.tsx";
import Schedule from "./Schedule.tsx";
import Utilization from "./Utilization.tsx";
import { mock } from "./mock.ts";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const me: Me = {
  user: { id: 1, username: "sam", name: "Sam Example", is_admin: true },
  permissions: [],
  modules: ["projects", "tasks", "reports", "analytics"],
  settings: { currency: "EUR", timezone: "UTC", date_format: "YYYY-MM-DD", time_format: "24h", week_start_day: 1 },
};

const show = (element: React.ReactNode, path = "*", initial = "/") => {
  vi.stubGlobal("fetch", mockFetch(mock()));
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <MeContext.Provider value={me}>
        <ToastProvider>
          <RouterProvider router={createMemoryRouter([{ path, element }], { initialEntries: [initial] })} />
        </ToastProvider>
      </MeContext.Provider>
    </QueryClientProvider>,
  );
};

it("shows the utilization report, the capacity and the forecasts", async () => {
  show(<Utilization />);
  expect(await screen.findByText("Avg utilization")).toBeTruthy();
  expect((await screen.findAllByText("Sam Example")).length).toBeGreaterThan(0);
  expect(await screen.findByText("Historical billable ratio")).toBeTruthy();
});

it("shows the week board with open places and plans work from a cell", async () => {
  show(<Schedule />);
  expect(await screen.findByText("Team Schedule")).toBeTruthy();
  expect(await screen.findByText("Open places")).toBeTruthy();
  expect(await screen.findByText("Phase 1")).toBeTruthy();
  const add = (await screen.findAllByRole("button", { name: /Plan work on/ }))[0]!;
  fireEvent.click(add);
  expect(await screen.findByRole("heading", { name: "New assignment" })).toBeTruthy();
  fireEvent.change(screen.getByLabelText("Project", { exact: false }), { target: { value: "1" } });
  fireEvent.click(screen.getByRole("button", { name: "Save" }));
  expect(await screen.findByText("Work planned")).toBeTruthy();
});

it("shows the project forecast and loads the AI insights", async () => {
  show(<Forecast />, "/projects/:id/forecast", "/projects/1/forecast");
  expect(await screen.findByText("Harbour lease")).toBeTruthy();
  expect(await screen.findByText("Budget remaining")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "AI insights" }));
  expect(await screen.findByText("The project is on track. Hours are logged at a steady pace.")).toBeTruthy();
});
