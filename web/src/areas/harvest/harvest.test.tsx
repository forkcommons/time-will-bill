import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { createMemoryRouter, RouterProvider } from "react-router";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MeContext, ToastProvider, type Me } from "../../kit";
import { mockFetch } from "../../../mock/handle.ts";
import HarvestMoveIn from "./Harvest.tsx";
import { mock } from "./mock.ts";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const admin: Me = {
  user: { id: 1, username: "admin1", name: "Admin", is_admin: true },
  permissions: [],
  modules: [],
  settings: {},
};

const show = () => {
  vi.stubGlobal("fetch", mockFetch(mock()));
  render(
    <QueryClientProvider client={new QueryClient()}>
      <MeContext.Provider value={admin}>
        <ToastProvider>
          <RouterProvider router={createMemoryRouter([{ path: "*", element: <HarvestMoveIn /> }])} />
        </ToastProvider>
      </MeContext.Provider>
    </QueryClientProvider>,
  );
};

it("shows the four steps and the check numbers side by side", async () => {
  show();
  expect(await screen.findByRole("heading", { name: "Move in from Harvest" })).toBeTruthy();
  expect(await screen.findByText("Check passed. Nothing is saved yet.")).toBeTruthy();
  expect(screen.getByRole("heading", { name: "Copy" })).toBeTruthy();
  expect(screen.getByRole("heading", { name: "Check" })).toBeTruthy();
  expect(screen.getByRole("heading", { name: "Bring it in" })).toBeTruthy();
  expect(screen.getByRole("heading", { name: "Done" })).toBeTruthy();
  expect(await screen.findByText("All checks passed. Nothing is saved yet.")).toBeTruthy();
  expect(screen.getByRole("heading", { name: "Bills" })).toBeTruthy();
  expect(screen.getAllByText("USD").length).toBeGreaterThan(0);
});

it("copies, checks and brings the data in with a confirmation", async () => {
  show();
  await screen.findByText("All checks passed. Nothing is saved yet.");
  fireEvent.change(screen.getByLabelText(/Account ID/), { target: { value: "acct-demo-001" } });
  fireEvent.change(screen.getByLabelText(/Token/), { target: { value: "made-up-token" } });
  fireEvent.click(screen.getByRole("button", { name: "Copy my data" }));
  expect(await screen.findByText("Copy finished. Run Check next.")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Check" }));
  expect(await screen.findByText("Check passed. Nothing is saved yet.")).toBeTruthy();
  expect(await screen.findByText("All checks passed. Nothing is saved yet.")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Bring it in" }));
  const dialog = document.querySelector("dialog");
  expect(dialog).toBeTruthy();
  fireEvent.click(within(dialog as HTMLElement).getByRole("button", { name: "Bring it in" }));
  expect(await screen.findByText("Your Harvest data is in.")).toBeTruthy();
  expect(await screen.findByText("All checks passed.")).toBeTruthy();
  const download = screen.getByRole("link", { name: "Download old bill PDFs (ZIP)" });
  expect(download.getAttribute("href")).toBe("/api/v1/harvest-move-in/bill-pdfs.zip");
});

it("asks for the account number and token", async () => {
  show();
  await screen.findByText("All checks passed. Nothing is saved yet.");
  fireEvent.click(screen.getByRole("button", { name: "Copy my data" }));
  expect((await screen.findAllByText("Please fill in this field.")).length).toBe(2);
});
