import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { createMemoryRouter, RouterProvider } from "react-router";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MeContext, ToastProvider, type Me } from "../../kit";
import { mockFetch } from "../../../mock/handle.ts";
import DealDetail from "./DealDetail.tsx";
import DealForecast from "./DealForecast.tsx";
import DealPipeline from "./DealPipeline.tsx";
import LeadCreate from "./LeadCreate.tsx";
import LeadDetail from "./LeadDetail.tsx";
import LeadList from "./LeadList.tsx";
import { mock } from "./mock.ts";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const me: Me = {
  user: { id: 1, username: "sam", name: "Sam Example", is_admin: true },
  permissions: ["view_audit_logs"],
  modules: ["leads", "deals", "gamification"],
  settings: { currency: "EUR", language: "en", theme: "light", timezone: "UTC" },
};

function show(element: React.ReactNode, path = "/", route = "*") {
  vi.stubGlobal("fetch", mockFetch(mock()));
  const router = createMemoryRouter(
    [
      { path: route, element },
      { path: "/leads/:id", element: <div>lead saved</div> },
      { path: "/leads/new", element: <LeadCreate /> },
      { path: "/leads", element: <LeadList /> },
      { path: "/deals/:id", element: <DealDetail /> },
      { path: "/deals", element: <div>deal list</div> },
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

it("lists the active leads and filters by status", async () => {
  show(<LeadList />, "/leads", "/leads");
  expect(await screen.findByText("Ada Lovelace")).toBeTruthy();
  expect(await screen.findByText("Grace Hopper")).toBeTruthy();
  expect(screen.queryByText("Alan Turing")).toBeNull();
  fireEvent.change(screen.getByRole("combobox", { name: "Status" }), { target: { value: "lost" } });
  expect(await screen.findByText("Alan Turing")).toBeTruthy();
  await waitFor(() => expect(screen.queryByText("Ada Lovelace")).toBeNull());
});

it("shows a lead with its activities and synced emails", async () => {
  show(<LeadDetail />, "/leads/1", "/leads/:id");
  expect(await screen.findByRole("heading", { name: "Ada Lovelace", level: 1 })).toBeTruthy();
  expect(await screen.findByText("Intro call")).toBeTruthy();
  expect(await screen.findByText("Score changed from 40 to 70")).toBeTruthy();
  expect(await screen.findByText("Question about the quote")).toBeTruthy();
  expect(screen.getAllByRole("button", { name: "Add Activity" }).length).toBeGreaterThan(0);
  expect(screen.getByRole("button", { name: "Convert to Client" })).toBeTruthy();
  expect(screen.getByRole("button", { name: "Convert to Deal" })).toBeTruthy();
  expect(screen.getByRole("button", { name: "Mark Lost" })).toBeTruthy();
});

it("refuses a lead without a first and last name and saves a good one", async () => {
  show(<LeadCreate />, "/leads/new", "/leads/new");
  fireEvent.click(await screen.findByRole("button", { name: "Save Lead" }));
  expect((await screen.findAllByText("Please fill in this field.")).length).toBeGreaterThan(0);
  fireEvent.change(screen.getByLabelText("First Name", { exact: false }), { target: { value: "Linus" } });
  fireEvent.change(screen.getByLabelText("Last Name", { exact: false }), { target: { value: "Torvalds" } });
  fireEvent.click(screen.getByRole("button", { name: "Save Lead" }));
  expect(await screen.findByText("lead saved")).toBeTruthy();
});

it("shows a deal with its activities, close actions and synced emails", async () => {
  show(<DealDetail />, "/deals/1", "/deals/:id");
  expect(await screen.findByRole("heading", { name: "Website rebuild", level: 1 })).toBeTruthy();
  expect(await screen.findByText("First call")).toBeTruthy();
  expect(await screen.findByText("Contract draft")).toBeTruthy();
  expect(screen.getByRole("button", { name: "Close Won" })).toBeTruthy();
  expect(screen.getByRole("button", { name: "Close Lost" })).toBeTruthy();
  expect(screen.getByRole("link", { name: "View full history" })).toBeTruthy();
});

it("moves a deal to the next stage with the keyboard on the pipeline", async () => {
  show(<DealPipeline />, "/deals/pipeline", "/deals/pipeline");
  expect(await screen.findByText("Website rebuild")).toBeTruthy();
  const handle = screen.getByRole("button", { name: /Move Website rebuild/ });
  fireEvent.keyDown(handle, { key: "ArrowLeft" });
  await waitFor(() =>
    expect(within(screen.getByRole("region", { name: "Qualification" })).getByText("Website rebuild")).toBeTruthy(),
  );
});

it("shows the forecast totals by stage", async () => {
  show(<DealForecast />, "/deals/forecast", "/deals/forecast");
  expect(await screen.findByText("Open deals")).toBeTruthy();
  expect(await screen.findByText("Weighted forecast")).toBeTruthy();
  expect(screen.getByText("Proposal")).toBeTruthy();
  expect(screen.getByText("Negotiation")).toBeTruthy();
});
