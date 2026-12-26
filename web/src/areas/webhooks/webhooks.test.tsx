import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { createMemoryRouter, RouterProvider } from "react-router";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { mockFetch } from "../../../mock/handle.ts";
import { MeContext, ToastProvider, type Me } from "../../kit";
import Detail from "./Detail.tsx";
import Form from "./Form.tsx";
import List from "./List.tsx";
import { mock } from "./mock.ts";

const me: Me = {
  user: { id: 1, username: "sam", name: "Sam Example", is_admin: true },
  permissions: ["manage_webhooks"],
  modules: [],
  settings: {},
};

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const show = (element: React.ReactNode, path: string, initial: string) => {
  vi.stubGlobal("fetch", mockFetch(mock()));
  const router = createMemoryRouter(
    [
      { path, element },
      { path: "/admin/webhooks", element: <div>webhook list page</div> },
      { path: "/admin/webhooks/:id", element: <div>webhook detail page</div> },
      { path: "*", element: <div>fallback page</div> },
    ],
    { initialEntries: [initial] },
  );
  render(
    <QueryClientProvider client={new QueryClient()}>
      <MeContext.Provider value={me}>
        <ToastProvider>
          <RouterProvider router={router} />
        </ToastProvider>
      </MeContext.Provider>
    </QueryClientProvider>,
  );
};

it("lists webhooks with their events, status and statistics", async () => {
  show(<List />, "/admin/webhooks", "/admin/webhooks");
  expect(await screen.findByText("Project events")).toBeTruthy();
  expect(screen.getByText("Client sync")).toBeTruthy();
  expect(screen.getByText("Total: 2")).toBeTruthy();
  expect(screen.getByText("https://hooks.example.test/projects")).toBeTruthy();
  expect(screen.getByRole("link", { name: "Create Webhook" })).toBeTruthy();
  expect(screen.getAllByRole("link", { name: "Edit" }).length).toBe(2);
});

it("shows details, deliveries and sends a test event", async () => {
  show(<Detail />, "/admin/webhooks/:id", "/admin/webhooks/1");
  expect(await screen.findByRole("heading", { name: "Project events" })).toBeTruthy();
  expect(screen.getByText("https://hooks.example.test/projects")).toBeTruthy();
  expect(screen.getByText("(truncated)")).toBeTruthy();
  expect(await screen.findByText("HTTP 500: Server error")).toBeTruthy();
  expect(screen.getByText("Recent Deliveries")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Test" }));
  expect(await screen.findByText("Test Webhook")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Send Test Event" }));
  expect(await screen.findByText("Test webhook sent successfully")).toBeTruthy();
});

it("asks before deleting a webhook", async () => {
  show(<Detail />, "/admin/webhooks/:id", "/admin/webhooks/1");
  expect(await screen.findByRole("heading", { name: "Project events" })).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Delete" }));
  expect(await screen.findByText("Delete Webhook")).toBeTruthy();
  expect(screen.getByText(/Its delivery history is lost too/)).toBeTruthy();
  fireEvent.click(screen.getAllByRole("button", { name: "Delete" }).at(-1)!);
  expect(await screen.findByText("Webhook deleted successfully")).toBeTruthy();
});

it("creates a webhook from the form", async () => {
  show(<Form />, "/admin/webhooks/new", "/admin/webhooks/new");
  const name = await screen.findByLabelText("Name", { exact: false });
  fireEvent.change(name, { target: { value: "New hook" } });
  fireEvent.change(screen.getByLabelText("Webhook URL", { exact: false }), { target: { value: "https://example.test/new" } });
  fireEvent.click(screen.getByLabelText("project.created"));
  fireEvent.click(screen.getByRole("button", { name: "Save" }));
  expect(await screen.findByText("Webhook created successfully")).toBeTruthy();
});

it("edits a webhook and keeps the secret unless asked to change it", async () => {
  show(<Form />, "/admin/webhooks/:id/edit", "/admin/webhooks/1/edit");
  const name = await screen.findByLabelText("Name", { exact: false }) as HTMLInputElement;
  expect(name.value).toBe("Project events");
  fireEvent.change(name, { target: { value: "Project events 2" } });
  expect(screen.getByLabelText("Regenerate Secret")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Save" }));
  expect(await screen.findByText("Webhook updated successfully")).toBeTruthy();
});
