import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { createMemoryRouter, RouterProvider } from "react-router";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { mockFetch } from "../../../mock/handle.ts";
import Create from "./Create.tsx";
import List from "./List.tsx";
import { mock } from "./mock.ts";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const show = (element: React.ReactNode) => {
  vi.stubGlobal("fetch", mockFetch(mock()));
  render(
    <QueryClientProvider client={new QueryClient()}>
      <RouterProvider router={createMemoryRouter([{ path: "*", element }])} />
    </QueryClientProvider>,
  );
};

it("shows the statistics, the current week and the history", async () => {
  show(<List />);
  expect(await screen.findByText("Total Goals")).toBeTruthy();
  expect(await screen.findByText("Current Week Goal")).toBeTruthy();
  expect(await screen.findByText("4 entries")).toBeTruthy();
});

it("refuses a target of zero and a second goal for a week", async () => {
  show(<Create />);
  const hours = screen.getByLabelText("Target Hours", { exact: false });
  fireEvent.change(hours, { target: { value: "0" } });
  fireEvent.click(screen.getByRole("button", { name: "Create Goal" }));
  expect((await screen.findAllByText("Please enter a valid target hours (greater than 0)")).length).toBeGreaterThan(0);
  fireEvent.click(screen.getByRole("button", { name: "40 h" }));
  fireEvent.click(screen.getByRole("button", { name: "Create Goal" }));
  expect(await screen.findByRole("link", { name: "Edit Goal" })).toBeTruthy();
});
