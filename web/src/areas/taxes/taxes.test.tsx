import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { createMemoryRouter, RouterProvider } from "react-router";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { mockFetch } from "../../../mock/handle.ts";
import Edit from "./Edit.tsx";
import List from "./List.tsx";
import { mock } from "./mock.ts";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const show = (path: string, pattern: string, element: React.ReactNode) => {
  vi.stubGlobal("fetch", mockFetch(mock()));
  render(
    <QueryClientProvider client={new QueryClient()}>
      <RouterProvider router={createMemoryRouter([{ path: pattern, element }, { path: "*", element: <p>left the page</p> }], { initialEntries: [path] })} />
    </QueryClientProvider>,
  );
};

it("lists the rules with their rates", async () => {
  show("/tax-rules", "/tax-rules", <List />);
  expect(await screen.findByText("VAT standard rate")).toBeTruthy();
  expect(await screen.findByText("8.875%")).toBeTruthy();
});

it("opens a rule and saves it", async () => {
  show("/tax-rules/1", "/tax-rules/:id", <Edit />);
  const rate = await screen.findByLabelText("Rate (%)", { exact: false });
  expect((rate as HTMLInputElement).value).toBe("21");
  fireEvent.change(rate, { target: { value: "19,5" } });
  fireEvent.click(screen.getByRole("button", { name: "Save changes" }));
  expect(await screen.findByText("left the page")).toBeTruthy();
});

it("asks for a name and a rate", async () => {
  show("/tax-rules/new", "/tax-rules/new", <Edit />);
  fireEvent.click(await screen.findByRole("button", { name: "Create rule" }));
  expect((await screen.findAllByText("Please fill in this field.")).length).toBe(2);
});
