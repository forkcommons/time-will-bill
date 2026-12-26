import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { createMemoryRouter, RouterProvider } from "react-router";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { mockFetch } from "../../../mock/handle.ts";
import Create from "./Create.tsx";
import List from "./List.tsx";
import PdfLayout from "./PdfLayout.tsx";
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

it("shows the statistics and the quote list", async () => {
  show(<List />);
  expect(await screen.findByText("Total Quotes")).toBeTruthy();
  expect(await screen.findByText("Total Value")).toBeTruthy();
  expect(await screen.findByText("QUO-20260304-001")).toBeTruthy();
  expect(await screen.findByText("4 entries")).toBeTruthy();
  expect((await screen.findAllByText("Draft")).length).toBeGreaterThan(0);
});

it("creates a quote with its lines", async () => {
  show(<Create />);
  expect((await screen.findAllByText("Create Quote")).length).toBeGreaterThan(0);
  const addLine = (await screen.findAllByRole("button", { name: "Add line" }))[0];
  fireEvent.click(addLine!);
  const description = await screen.findByPlaceholderText("Item description");
  fireEvent.change(description, { target: { value: "Consulting" } });
  fireEvent.click(screen.getByRole("button", { name: "Save line" }));
  expect((await screen.findAllByText("Consulting")).length).toBeGreaterThan(0);
});

it("edits the quote PDF layout", async () => {
  show(<PdfLayout />);
  expect(await screen.findByText("Quote PDF Layout")).toBeTruthy();
  expect(await screen.findByText("Elements")).toBeTruthy();
  const textPart = await screen.findByRole("button", { name: "Text" });
  fireEvent.click(textPart);
  expect(await screen.findByText("text: Text")).toBeTruthy();
  expect(await screen.findByRole("button", { name: "Save Design" })).toBeTruthy();
  expect(await screen.findByText("Layers")).toBeTruthy();
});
