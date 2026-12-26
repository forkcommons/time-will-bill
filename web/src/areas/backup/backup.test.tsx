import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { createMemoryRouter, RouterProvider } from "react-router";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { mockFetch } from "../../../mock/handle.ts";
import Backups from "./Backups.tsx";
import Restore from "./Restore.tsx";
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

it("lists the backups and asks before a delete", async () => {
  show(<Backups />);
  expect(await screen.findByText("Backups")).toBeTruthy();
  expect(await screen.findByText("timewillbill_backup_20260304_020000.zip")).toBeTruthy();
  expect(screen.getByText("Important Information")).toBeTruthy();
  fireEvent.click(screen.getAllByRole("button", { name: "Delete" })[0]!);
  expect(await screen.findByText("Confirm Deletion")).toBeTruthy();
  expect(screen.getByRole("button", { name: "Delete Backup" })).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
});

it("creates a backup and shows it in the list", async () => {
  const click = vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(() => {});
  show(<Backups />);
  expect(await screen.findByText("timewillbill_backup_20260304_020000.zip")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Create & Download Backup" }));
  expect(await screen.findByText("timewillbill_backup_20260304_100000.zip")).toBeTruthy();
  expect(click).toHaveBeenCalled();
  click.mockRestore();
});

it("asks for a file before restoring", async () => {
  show(<Restore />);
  expect(await screen.findByText("Restore Backup")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Restore Database" }));
  expect((await screen.findAllByText("Please fill in this field.")).length).toBeGreaterThan(0);
  expect(screen.getByText("Critical Warning")).toBeTruthy();
});
