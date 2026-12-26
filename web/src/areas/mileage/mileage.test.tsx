import type { ReactNode } from "react";
import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { createMemoryRouter, RouterProvider } from "react-router";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { mockFetch } from "../../../mock/handle.ts";
import { MeContext, type Me } from "../../kit";
import Create from "./Create.tsx";
import List from "./List.tsx";
import PerDiemList from "./PerDiemList.tsx";
import RatesList from "./RatesList.tsx";
import { mock } from "./mock.ts";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const me: Me = {
  user: { id: 1, username: "admin1", name: "Admin", is_admin: true },
  permissions: [],
  modules: ["mileage", "per_diem"],
  settings: { currency: "EUR", timezone: "UTC" },
};

function show(element: ReactNode, paths: { path: string; element: ReactNode }[] = [{ path: "*", element }]) {
  vi.stubGlobal("fetch", mockFetch(mock()));
  render(
    <MeContext.Provider value={me}>
      <QueryClientProvider client={new QueryClient()}>
        <RouterProvider router={createMemoryRouter(paths, { initialEntries: ["/mileage/new"] })} />
      </QueryClientProvider>
    </MeContext.Provider>,
  );
}

it("shows the mileage summary and the entries", async () => {
  show(<List />);
  expect(await screen.findByText("Mileage Tracking")).toBeTruthy();
  expect(await screen.findByText("Total Distance")).toBeTruthy();
  expect((await screen.findAllByText("Site visit")).length).toBeGreaterThan(0);
});

it("refuses empty required fields and creates a mileage entry", async () => {
  show(<Create />, [
    { path: "/mileage/new", element: <Create /> },
    { path: "/mileage/:id", element: <p>detail page</p> },
  ]);
  fireEvent.click(screen.getByRole("button", { name: "Create Mileage Entry" }));
  expect((await screen.findAllByText("Please fill in this field.")).length).toBeGreaterThan(0);
  fireEvent.change(screen.getByLabelText("Purpose", { exact: false }), { target: { value: "Client visit" } });
  fireEvent.change(screen.getByLabelText("Start Location", { exact: false }), { target: { value: "Office" } });
  fireEvent.change(screen.getByLabelText("End Location", { exact: false }), { target: { value: "Site" } });
  fireEvent.change(screen.getByLabelText("Distance (km)", { exact: false }), { target: { value: "10" } });
  fireEvent.click(screen.getByRole("button", { name: "Create Mileage Entry" }));
  expect(await screen.findByText("detail page")).toBeTruthy();
});

it("shows the per diem claims and the rates", async () => {
  show(<PerDiemList />);
  expect(await screen.findByText("Per Diem Claims")).toBeTruthy();
  expect((await screen.findAllByText("Brussels trip")).length).toBeGreaterThan(0);
  cleanup();
  show(<RatesList />);
  expect(await screen.findByText("Per Diem Rates")).toBeTruthy();
  expect((await screen.findAllByText("Brussels, BE")).length).toBeGreaterThan(0);
});
