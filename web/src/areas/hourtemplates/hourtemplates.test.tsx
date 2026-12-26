import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { createMemoryRouter, RouterProvider } from "react-router";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MeContext, ToastProvider, type Me } from "../../kit";
import { mockFetch } from "../../../mock/handle.ts";
import List from "./List.tsx";
import TemplateForm from "./TemplateForm.tsx";
import View from "./View.tsx";
import { mock } from "./mock.ts";
import { mock as projectsMock } from "../projects/mock.ts";
import { mock as tasksMock } from "../tasks/mock.ts";

const me: Me = {
  user: { id: 1, username: "sam", name: "Sam Example", is_admin: true },
  permissions: [],
  modules: ["time_entry_templates", "timer"],
  settings: { currency: "EUR", language: "en", theme: "light", timezone: "UTC" },
};

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

function show(element: React.ReactNode, route: string, initial: string, extra: { path: string; element: React.ReactNode }[] = []) {
  vi.stubGlobal("fetch", mockFetch([...mock(), ...projectsMock(), ...tasksMock()]));
  const router = createMemoryRouter([{ path: route, element }, ...extra, { path: "*", element: <p>left the page</p> }], { initialEntries: [initial] });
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

it("lists the templates of the person with their defaults", async () => {
  show(<List />, "/templates", "/templates");
  expect(await screen.findByRole("heading", { name: "Time Entry Templates", level: 1 })).toBeTruthy();
  expect(await screen.findByText("Daily standup")).toBeTruthy();
  expect((await screen.findAllByText("Harbour lease")).length).toBeGreaterThan(0);
  expect(await screen.findByRole("link", { name: "New Template" })).toBeTruthy();
  expect((await screen.findAllByRole("button", { name: "Use Template" })).length).toBe(2);
});

it("shows the details, the usage and the delete question of a template", async () => {
  show(<View />, "/templates/:id", "/templates/1");
  expect(await screen.findByRole("heading", { name: "Daily standup", level: 1 })).toBeTruthy();
  expect(await screen.findByText("Morning team call")).toBeTruthy();
  expect(await screen.findByText("Standup notes")).toBeTruthy();
  expect(await screen.findByRole("link", { name: "Edit" })).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Delete" }));
  expect(await screen.findByText(/Are you sure you want to delete this template/)).toBeTruthy();
});

it("needs a name and refuses a second template with the same name", async () => {
  show(<TemplateForm />, "/templates/new", "/templates/new", [
    { path: "/templates", element: <p>template list</p> },
  ]);
  expect(await screen.findByRole("heading", { name: "Create Time Entry Template", level: 1 })).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Create Template" }));
  expect((await screen.findAllByText("Please fill in this field.")).length).toBe(1);
  fireEvent.change(screen.getByLabelText("Template Name", { exact: false }), { target: { value: "Daily standup" } });
  fireEvent.click(screen.getByRole("button", { name: "Create Template" }));
  expect((await screen.findAllByText('Template "Daily standup" already exists')).length).toBeGreaterThan(0);
  fireEvent.change(screen.getByLabelText("Template Name", { exact: false }), { target: { value: "Morning review" } });
  fireEvent.change(screen.getByLabelText("Default Duration (hours)", { exact: false }), { target: { value: "1.5" } });
  fireEvent.click(screen.getByRole("button", { name: "Create Template" }));
  expect(await screen.findByText("template list")).toBeTruthy();
});

it("edits the template and keeps the values", async () => {
  show(<TemplateForm />, "/templates/:id/edit", "/templates/1/edit", [
    { path: "/templates/:id", element: <p>template details</p> },
  ]);
  expect(await screen.findByRole("heading", { name: "Edit Template", level: 1 })).toBeTruthy();
  const name = (await screen.findByLabelText("Template Name", { exact: false })) as HTMLInputElement;
  expect(name.value).toBe("Daily standup");
  fireEvent.change(name, { target: { value: "Daily standup call" } });
  fireEvent.click(screen.getByRole("button", { name: "Save Changes" }));
  expect(await screen.findByText("template details")).toBeTruthy();
});
