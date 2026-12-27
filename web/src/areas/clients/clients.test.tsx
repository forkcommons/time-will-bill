import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { createMemoryRouter, RouterProvider } from "react-router";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MeContext, ToastProvider, type Me } from "../../kit";
import { mockFetch } from "../../../mock/handle.ts";
import Create from "./Create.tsx";
import Detail from "./Detail.tsx";
import List from "./List.tsx";
import Messages from "./Messages.tsx";
import ContactPage from "./Contact.tsx";
import Templates from "./Templates.tsx";
import { mock } from "./mock.ts";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const me: Me = {
  user: { id: 1, username: "sam", name: "Sam Example", is_admin: true },
  permissions: [],
  modules: ["clients", "contacts"],
  settings: { currency: "EUR", language: "en", theme: "light" },
};

function show(element: React.ReactNode, path = "/", route = "*") {
  vi.stubGlobal("fetch", mockFetch(mock()));
  const router = createMemoryRouter([{ path: route, element }], { initialEntries: [path] });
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

it("lists clients and filters by status", async () => {
  show(<List />, "/clients");
  expect(await screen.findByText("Example Client")).toBeTruthy();
  expect(await screen.findByText("Northwind Traders")).toBeTruthy();
  fireEvent.change(screen.getAllByLabelText("Status")[0]!, { target: { value: "inactive" } });
  expect(await screen.findByText("Old Archive")).toBeTruthy();
  await waitFor(() => expect(screen.queryByText("Northwind Traders")).toBeNull());
});

it("shows the client with contacts, projects, notes and attachments", async () => {
  show(<Detail />, "/clients/1", "/clients/:id");
  expect(await screen.findByRole("heading", { name: "Example Client", level: 1 })).toBeTruthy();
  expect((await screen.findAllByText("Ada Lovelace")).length).toBeGreaterThan(0);
  expect(await screen.findByText("Called about the invoice layout. Sent the updated sample.")).toBeTruthy();
  expect((await screen.findAllByText("Website rebuild")).length).toBeGreaterThan(0);
  expect(await screen.findByText("Signed contract.pdf")).toBeTruthy();
  expect(await screen.findByText("Internal Notes")).toBeTruthy();
  expect(screen.getByRole("button", { name: "Add Note" })).toBeTruthy();
  // The Legal entities card links to the client's legal entities page.
  expect(await screen.findByText("Legal entities")).toBeTruthy();
  expect(screen.getByRole("link", { name: "Acme Ltd" }).getAttribute("href")).toBe("/clients/1/legal-entities/1");
});

it("shows the synced email threads on the client page", async () => {
  show(<Detail />, "/clients/1", "/clients/:id");
  expect(await screen.findByText("Synced Emails")).toBeTruthy();
  expect(await screen.findByText("Invoice question")).toBeTruthy();
  expect(await screen.findByText("gmail")).toBeTruthy();
});

it("adds a note on the client page", async () => {
  show(<Detail />, "/clients/1", "/clients/:id");
  fireEvent.click(await screen.findByRole("button", { name: "Add Note" }));
  const content = await screen.findByLabelText("Note Content", { exact: false });
  fireEvent.change(content, { target: { value: "  A fresh note  " } });
  fireEvent.click(screen.getByRole("button", { name: "Save Note" }));
  expect(await screen.findByText("A fresh note")).toBeTruthy();
});

it("refuses a client with an existing name", async () => {
  show(<Create />, "/clients/new");
  const name = await screen.findByLabelText("Client Name", { exact: false });
  fireEvent.change(name, { target: { value: "Example Client" } });
  fireEvent.click(screen.getByRole("button", { name: "Create Client" }));
  expect((await screen.findAllByText("A client with this name already exists")).length).toBeGreaterThan(0);
});

it("shows a contact with communications and adds one", async () => {
  show(<ContactPage />, "/contacts/1", "/contacts/:id");
  expect(await screen.findByRole("heading", { name: "Ada Lovelace", level: 1 })).toBeTruthy();
  expect(await screen.findByText("Project kickoff")).toBeTruthy();
  fireEvent.click(screen.getAllByRole("button", { name: "Add Communication" })[0]!);
  const subject = await screen.findByLabelText("Subject");
  fireEvent.change(subject, { target: { value: "Follow-up call" } });
  fireEvent.click(screen.getByRole("button", { name: "Save Communication" }));
  expect(await screen.findByText("Follow-up call")).toBeTruthy();
});

it("makes a communication template", async () => {
  show(<Templates />, "/communication-templates");
  expect(await screen.findByText("Kickoff follow-up")).toBeTruthy();
  fireEvent.click(screen.getAllByRole("button", { name: "New Template" })[0]!);
  const name = await screen.findByLabelText("Name", { exact: false });
  fireEvent.change(name, { target: { value: "Follow up later" } });
  fireEvent.click(screen.getByRole("button", { name: "Save" }));
  expect(await screen.findByText("Follow up later")).toBeTruthy();
});

it("sends a message in the client hub", async () => {
  show(<Messages />, "/clients/1/messages", "/clients/:id/messages");
  expect(await screen.findByText("Hello! The draft is ready for your review.")).toBeTruthy();
  const body = await screen.findByLabelText("Message", { exact: false });
  fireEvent.change(body, { target: { value: "New message from the team" } });
  fireEvent.click(screen.getByRole("button", { name: "Send" }));
  expect(await screen.findByText("New message from the team")).toBeTruthy();
});
