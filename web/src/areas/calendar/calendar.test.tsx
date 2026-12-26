import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { createMemoryRouter, RouterProvider } from "react-router";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { mockFetch } from "../../../mock/handle.ts";
import EventDetail from "./EventDetail.tsx";
import EventForm from "./EventForm.tsx";
import View from "./View.tsx";
import { mock } from "./mock.ts";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const show = (element: React.ReactNode, path = "/calendar", route = "*") => {
  vi.stubGlobal("fetch", mockFetch(mock()));
  render(
    <QueryClientProvider client={new QueryClient()}>
      <RouterProvider router={createMemoryRouter([{ path: route, element }], { initialEntries: [path] })} />
    </QueryClientProvider>,
  );
};

it("shows the calendar with its event, filters and total hours", async () => {
  show(<View />);
  expect(await screen.findByText("Team meeting")).toBeTruthy();
  expect(screen.getByRole("heading", { name: "Calendar" })).toBeTruthy();
  expect(screen.getByText("Total Hours:")).toBeTruthy();
  expect(screen.getByText("Founders Day")).toBeTruthy();
  expect(screen.getByLabelText("Project")).toBeTruthy();
});

it("opens the details of an event from the calendar", async () => {
  show(<View />);
  fireEvent.click(await screen.findByText("Team meeting"));
  expect(await screen.findByText("Event Details")).toBeTruthy();
  expect(screen.getByText("15 minutes before")).toBeTruthy();
});

it("shows the detail page of an event", async () => {
  show(<EventDetail />, "/calendar/1", "/calendar/:id");
  expect(await screen.findByRole("heading", { name: "Team meeting" })).toBeTruthy();
  expect(screen.getAllByText("Room 2").length).toBeGreaterThan(0);
  expect(screen.getByText("15 minutes before")).toBeTruthy();
  expect(screen.getByRole("link", { name: "Edit" }).getAttribute("href")).toBe("/calendar/1/edit");
});

it("sends a new event to the program", async () => {
  const calls: { path: string; method: string; body: unknown }[] = [];
  const base = mockFetch(mock());
  vi.stubGlobal("fetch", async (path: string | URL, init?: RequestInit) => {
    calls.push({ path: String(path), method: init?.method ?? "GET", body: init?.body ? JSON.parse(String(init.body)) : null });
    return base(path, init);
  });
  render(
    <QueryClientProvider client={new QueryClient()}>
      <RouterProvider router={createMemoryRouter([{ path: "*", element: <EventForm /> }], { initialEntries: ["/calendar/new?date=2026-03-04"] })} />
    </QueryClientProvider>,
  );
  const title = await screen.findByLabelText("Title", { exact: false });
  fireEvent.change(title, { target: { value: "New event" } });
  fireEvent.click(screen.getByRole("button", { name: "Create Event" }));
  await vi.waitFor(() => expect(calls.some((c) => c.method === "POST" && c.path === "/api/calendar/events")).toBe(true));
  const sent = calls.find((c) => c.method === "POST" && c.path === "/api/calendar/events")!;
  const body = sent.body as Record<string, unknown>;
  expect(body.title).toBe("New event");
  expect(String(body.start)).toContain("T09:00:00");
});
