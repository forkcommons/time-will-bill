import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { createMemoryRouter, RouterProvider } from "react-router";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MeContext, ToastProvider, type Me } from "../../kit";
import { mockFetch, ok, type MockRoute } from "../../../mock/handle.ts";
import HarvestMoveIn from "./Harvest.tsx";
import { mock } from "./mock.ts";
import type { StatusReply } from "./types/index.ts";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const admin: Me = {
  user: { id: 1, username: "admin1", name: "Admin", is_admin: true },
  permissions: ["see_prices", "see_costs"],
  modules: [],
  settings: {},
};

const show = (routes: MockRoute[] = mock()) => {
  vi.stubGlobal("fetch", mockFetch(routes));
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


it("asks before Start over deletes the copied data", async () => {
  const stopped: StatusReply = {
    status: "stopped",
    state: "stopped",
    step: "fetch",
    message: "The job stopped before it finished.",
    started: "2026-03-04T10:00:00Z",
    finished: "2026-03-04T10:00:00Z",
    pid: null,
    heartbeat: null,
    alive: false,
    stopped: true,
    can_retry: false,
    export_id: "export-demo",
    export_folder: "export-demo",
    check_ok: false,
    saved: false,
    result_available: false,
    load_ok: false,
    load_unknown: false,
    done: false,
    copy_ready: true,
    can_check: true,
    can_load: false,
    can_retry_files: false,
    has_bill_pdfs: false,
    missing_files: null,
    check_report: null,
    done_report: null,
  };
  const idle: StatusReply = { ...stopped, status: "idle", state: "idle", step: null, message: "", stopped: false, export_id: null, export_folder: null, copy_ready: false, can_check: false };
  let started = 0;
  show([
    ["GET", "/api/v1/harvest-move-in/status", () => ok(stopped)],
    ["POST", "/api/v1/harvest-move-in/start-over", () => {
      started += 1;
      return ok({ ...idle, ok: true, started: false });
    }],
  ]);
  expect(await screen.findByText("The job stopped before it finished.")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Start over" }));
  const dialog = document.querySelector("dialog");
  expect(dialog).toBeTruthy();
  expect(within(dialog as HTMLElement).getByText("The copied Harvest data, bill PDFs and receipts on this computer are deleted. Nothing in Harvest changes.")).toBeTruthy();
  expect(started).toBe(0);
  fireEvent.click(within(dialog as HTMLElement).getByRole("button", { name: "Cancel" }));
  expect(started).toBe(0);
  fireEvent.click(screen.getByRole("button", { name: "Start over" }));
  const again = document.querySelector("dialog");
  fireEvent.click(within(again as HTMLElement).getByRole("button", { name: "Start over" }));
  await vi.waitFor(() => expect(started).toBe(1));
});
