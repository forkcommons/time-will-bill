import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { createMemoryRouter, RouterProvider } from "react-router";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MeContext, ToastProvider, type Me } from "../../kit";
import { mockFetch } from "../../../mock/handle.ts";
import Admin from "./Admin.tsx";
import Leaderboard from "./Leaderboard.tsx";
import { mock } from "./mock.ts";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const me: Me = {
  user: { id: 1, username: "sam", name: "Sam Example", is_admin: true },
  permissions: [],
  modules: ["gamification"],
  settings: { currency: "EUR", language: "en", theme: "light" },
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

it("shows the stats, the badges and the board", async () => {
  show(<Leaderboard />, "/leaderboard");
  expect(await screen.findByRole("heading", { name: "Leaderboard", level: 1 })).toBeTruthy();
  expect(await screen.findByText("Your points")).toBeTruthy();
  expect(await screen.findByText("Current streak")).toBeTruthy();
  expect(await screen.findByText("Badges earned")).toBeTruthy();
  expect(await screen.findByText("Your rank")).toBeTruthy();
  expect((await screen.findAllByText("#2")).length).toBeGreaterThan(0);
  expect((await screen.findAllByText("First Entry")).length).toBeGreaterThan(0);
  expect(await screen.findByText("10 Hours Tracked")).toBeTruthy();
  expect(await screen.findByText("4 / 10 hours")).toBeTruthy();
  expect(await screen.findByText("40%")).toBeTruthy();
  expect((await screen.findAllByText("Weekly Hours")).length).toBeGreaterThan(0);
  expect(await screen.findByText("Ann Example")).toBeTruthy();
  expect(await screen.findByText("(you)")).toBeTruthy();
});

it("adds a badge, switches one off and adds a leaderboard", async () => {
  show(<Admin />, "/admin/gamification");
  expect(await screen.findByRole("heading", { name: "Leaderboard Admin", level: 1 })).toBeTruthy();
  expect(await screen.findByText("First Entry")).toBeTruthy();
  const names = await screen.findAllByLabelText("Name", { exact: false });
  fireEvent.change(names[0]!, { target: { value: "Test badge" } });
  fireEvent.click(screen.getByRole("button", { name: "Add badge" }));
  expect(await screen.findByText("Badge created")).toBeTruthy();
  expect(await screen.findByText("Test badge")).toBeTruthy();

  const deactivate = await screen.findAllByRole("button", { name: "Deactivate" });
  fireEvent.click(deactivate[0]!);
  expect(await screen.findByText("Badge deactivated")).toBeTruthy();
  expect(await screen.findByText("inactive")).toBeTruthy();

  const boardNames = await screen.findAllByLabelText("Name", { exact: false });
  fireEvent.change(boardNames[1]!, { target: { value: "Test board" } });
  fireEvent.click(screen.getByRole("button", { name: "Add leaderboard" }));
  expect(await screen.findByText("Leaderboard created")).toBeTruthy();
  expect(await screen.findByText("Test board")).toBeTruthy();
  await waitFor(() => expect(screen.getAllByRole("button", { name: "Activate" }).length).toBeGreaterThan(0));
});
