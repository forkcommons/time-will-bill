import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { createMemoryRouter, RouterProvider } from "react-router";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MeContext, ToastProvider, type Me } from "../../kit";
import { mockFetch } from "../../../mock/handle.ts";
import Languages from "./Languages.tsx";
import { mock } from "./mock.ts";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const person = (permissions: string[], admin = false): Me => ({
  user: { id: 1, username: "sam", name: "Sam Example", is_admin: admin },
  permissions,
  modules: [],
  settings: { currency: "EUR", language: "en", theme: "light", timezone: "UTC" },
});

const show = (me: Me) => {
  vi.stubGlobal("fetch", mockFetch(mock()));
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <MeContext.Provider value={me}>
        <ToastProvider>
          <RouterProvider router={createMemoryRouter([{ path: "*", element: <Languages /> }])} />
        </ToastProvider>
      </MeContext.Provider>
    </QueryClientProvider>,
  );
};

it("lists the languages and sets the own language", async () => {
  show(person([]));
  expect(await screen.findByText("Your language")).toBeTruthy();
  expect(screen.getByText("All languages")).toBeTruthy();
  expect(screen.getAllByText("Deutsch").length).toBeGreaterThan(0);
  expect(screen.getAllByText("العربية").length).toBeGreaterThan(0);
  expect(screen.queryByText("Default language of the office")).toBeNull();
  fireEvent.change(screen.getByLabelText("Language"), { target: { value: "de" } });
  expect(await screen.findByText("Language updated successfully")).toBeTruthy();
  await waitFor(() => expect((screen.getByLabelText("Language") as HTMLSelectElement).value).toBe("de"));
});

it("lets an administrator save the default language and see the status", async () => {
  show(person(["manage_settings"]));
  expect(await screen.findByText("Default language of the office")).toBeTruthy();
  const select = await screen.findByLabelText(/Default language/);
  fireEvent.change(select, { target: { value: "fr" } });
  fireEvent.click(screen.getByRole("button", { name: "Save" }));
  expect(await screen.findByText("Saved")).toBeTruthy();
  expect((await screen.findAllByText("Français")).length).toBeGreaterThan(0);
});

it("shows the language status to an administrator", async () => {
  show(person([], true));
  expect(await screen.findByText("Language status")).toBeTruthy();
  expect(screen.getByText("Translation files")).toBeTruthy();
});
