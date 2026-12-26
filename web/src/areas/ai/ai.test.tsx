import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { createMemoryRouter, RouterProvider } from "react-router";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { mockFetch } from "../../../mock/handle.ts";
import { MeContext, type Me } from "../../kit/me.ts";
import { ToastProvider } from "../../kit/overlay.tsx";
import Assistant from "./Assistant.tsx";
import Settings from "./Settings.tsx";
import { mock } from "./mock.ts";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const me: Me = {
  user: { id: 1, username: "sam", name: "Sam Example", is_admin: true },
  permissions: [],
  modules: ["payments", "timer", "expenses"],
  settings: { currency: "EUR", timezone: "UTC" },
};

const show = (element: React.ReactNode) => {
  vi.stubGlobal("fetch", mockFetch(mock()));
  render(
    <QueryClientProvider client={new QueryClient()}>
      <MeContext.Provider value={me}>
        <ToastProvider>
          <RouterProvider router={createMemoryRouter([{ path: "*", element }])} />
        </ToastProvider>
      </MeContext.Provider>
    </QueryClientProvider>,
  );
};

it("shows the context, suggestions and a working chat with a confirmed action", async () => {
  show(<Assistant />);
  expect(await screen.findByText("Where your text goes")).toBeTruthy();
  expect((await screen.findAllByText("Website rebuild")).length).toBeGreaterThan(0);
  const question = screen.getByLabelText("Your question");
  fireEvent.change(question, { target: { value: "What did I work on this week?" } });
  fireEvent.click(screen.getByRole("button", { name: "Send" }));
  expect(await screen.findByText("Here is a suggested next step. Check the action before you confirm it.")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Confirm" }));
  expect(await screen.findByText("Action completed: start_timer")).toBeTruthy();
});

it("reads a receipt text and shows the guess before saving", async () => {
  show(<Assistant />);
  const text = await screen.findByLabelText("Receipt text");
  fireEvent.change(text, { target: { value: "Example Shop\nTOTAL 42.50" } });
  fireEvent.click(screen.getByRole("button", { name: "Read Receipt" }));
  expect(await screen.findByText("Receipt guess")).toBeTruthy();
  expect(await screen.findByText("Example Shop")).toBeTruthy();
  expect(await screen.findByText("Create Expense")).toBeTruthy();
});

it("saves the AI settings and tests the connection", async () => {
  show(<Settings />);
  expect(await screen.findByText("What leaves this computer")).toBeTruthy();
  expect(await screen.findByLabelText(/AI provider/)).toBeTruthy();
  expect(screen.queryByLabelText("Allow addresses in your own network")).toBeNull();
  const network = screen.getByRole("link", { name: "Network access" });
  expect(network.getAttribute("href")).toBe("/settings/network");
  expect(screen.getByRole("button", { name: "Clear AI API key" })).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Test AI connection" }));
  expect(await screen.findByText("Connected.")).toBeTruthy();
});
