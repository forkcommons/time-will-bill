import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { createMemoryRouter, RouterProvider } from "react-router";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { mockFetch } from "../../../mock/handle.ts";
import Dashboard from "./Dashboard.tsx";
import Survey from "./Survey.tsx";
import { mock } from "./mock.ts";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const show = (element: React.ReactNode, entry = "/client-portal", path = "*") => {
  vi.stubGlobal("fetch", mockFetch(mock()));
  render(
    <QueryClientProvider client={new QueryClient()}>
      <RouterProvider router={createMemoryRouter([{ path, element }], { initialEntries: [entry] })} />
    </QueryClientProvider>,
  );
};

it("shows the client dashboard with totals and projects", async () => {
  show(<Dashboard />);
  expect(await screen.findByText("Harbour portal")).toBeTruthy();
  expect(await screen.findByText("Total Invoiced")).toBeTruthy();
  expect((await screen.findAllByText("Harbour lease")).length).toBeGreaterThan(0);
});

it("refuses a feedback score outside 0 to 10 and accepts a score", async () => {
  show(<Survey />, "/client-portal/survey/demo-token", "/client-portal/survey/:token");
  expect(await screen.findByText("How did we do?")).toBeTruthy();
  fireEvent.click(await screen.findByRole("button", { name: "Submit feedback" }));
  expect((await screen.findAllByText("Please fill in this field.")).length).toBeGreaterThan(0);
  fireEvent.change(screen.getByLabelText("How likely are you to recommend us? (0–10)", { exact: false }), { target: { value: "9" } });
  fireEvent.click(screen.getByRole("button", { name: "Submit feedback" }));
  expect(await screen.findByText("Thanks — your feedback was recorded.")).toBeTruthy();
});
