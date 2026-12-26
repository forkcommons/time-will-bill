import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { createMemoryRouter, RouterProvider } from "react-router";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { mockFetch } from "../../../mock/handle.ts";
import Search from "./Search.tsx";
import { searchHits } from "./hits.ts";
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

it("asks for a query first and then lists the matching time entries", async () => {
  show(<Search />);
  expect(await screen.findByText("No results found")).toBeTruthy();
  const box = screen.getByRole("searchbox");
  fireEvent.change(box, { target: { value: "review" } });
  expect(await screen.findByText("Review the plan with the client")).toBeTruthy();
  expect(screen.getByText("Notes for the review meeting")).toBeTruthy();
  expect(screen.getAllByRole("link", { name: "Edit" }).some((link) => link.getAttribute("href") === "/time-entries/1/edit")).toBe(true);
});

it("gives the search box the hits of the global search", async () => {
  vi.stubGlobal("fetch", mockFetch(mock()));
  const hits = await searchHits("example");
  expect(hits[0]).toEqual({ label: "Example project · Project", to: "/projects/1" });
  expect(hits.some((h) => h.to === "/tasks/1")).toBe(true);
  expect(await searchHits("x")).toEqual([]);
});
