import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { createMemoryRouter, RouterProvider } from "react-router";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { mockFetch } from "../../../mock/handle.ts";
import { ToastProvider } from "../../kit";
import Detail from "./Detail.tsx";
import List from "./List.tsx";
import New from "./New.tsx";
import { mock } from "./mock.ts";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const show = (path: string, at: string, element: React.ReactNode) => {
  vi.stubGlobal("fetch", mockFetch(mock()));
  render(
    <QueryClientProvider client={new QueryClient()}>
      <ToastProvider>
        <RouterProvider router={createMemoryRouter([{ path, element }], { initialEntries: [at] })} />
      </ToastProvider>
    </QueryClientProvider>,
  );
};

it("lists the invoices with their sums", async () => {
  show("/invoices", "/invoices", <List />);
  expect(await screen.findByText("Total Invoices")).toBeTruthy();
  expect(await screen.findByText("INV-000002")).toBeTruthy();
});

it("lets a draft be edited and keeps a sent one closed", async () => {
  show("/invoices/:id", "/invoices/1", <Detail />);
  expect(await screen.findByRole("button", { name: "Add line" })).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Mark sent" }));
  expect(await screen.findByRole("button", { name: "Make a link" }).catch(() => screen.findByRole("button", { name: "Copy link" }))).toBeTruthy();
  expect(screen.queryByRole("button", { name: "Add line" })).toBeNull();
});

it("offers the unbilled work of the client, ticked", async () => {
  show("/invoices/new", "/invoices/new?client_id=1", <New />);
  expect(await screen.findByRole("checkbox", { name: "Call with the port office" })).toBeTruthy();
});

it("asks before it sends a printed number the client already has", async () => {
  show("/invoices/:id", "/invoices/5", <Detail />);
  fireEvent.click(await screen.findByRole("button", { name: "Mark sent" }));
  expect(await screen.findByText("Number already used")).toBeTruthy();
  expect(screen.getByText(/Send it out with the same number anyway/)).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Use the number anyway" }));
  expect(await screen.findByText("Sent")).toBeTruthy();
});

it("puts the line text back to the layout default with Reset", async () => {
  show("/invoices/new", "/invoices/new?client_id=1", <New />);
  const field = (await screen.findByLabelText("Text of the lines")) as HTMLInputElement;
  fireEvent.change(field, { target: { value: "my own {note}" } });
  fireEvent.click(screen.getByRole("button", { name: "Reset" }));
  expect(field.value).toBe("{task}");
});

it("asks before a draft goes back to step 1 and can stay on the draft", async () => {
  show("/invoices/:id", "/invoices/1", <Detail />);
  fireEvent.click(await screen.findByRole("button", { name: "Back to step 1" }));
  expect(await screen.findByText("Back to step 1?")).toBeTruthy();
  expect(screen.getByText(/go back to Unbilled/)).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Stay on the draft" }));
  expect(screen.queryByText("Back to step 1?")).toBeNull();
});

it("offers the next free number when the typed one is taken", async () => {
  vi.stubGlobal("fetch", mockFetch(mock()));
  const router = createMemoryRouter(
    [
      { path: "/invoices/new", element: <New /> },
      { path: "/invoices/:id", element: <div>Opened bill</div> },
    ],
    { initialEntries: ["/invoices/new?client_id=1"] },
  );
  render(
    <QueryClientProvider client={new QueryClient()}>
      <ToastProvider>
        <RouterProvider router={router} />
      </ToastProvider>
    </QueryClientProvider>,
  );
  const number = (await screen.findByLabelText("Invoice number")) as HTMLInputElement;
  fireEvent.change(number, { target: { value: "TAKEN-1" } });
  fireEvent.click(screen.getByRole("button", { name: "Create Invoice" }));
  expect(await screen.findByText(/Number already taken by INV-000001/)).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Use next free: TAKEN-1-2" }));
  expect(await screen.findByText("Opened bill")).toBeTruthy();
});

it("shows the new entries of the period and adds them to matching lines", async () => {
  show("/invoices/:id", "/invoices/1", <Detail />);
  expect(await screen.findByText("1 new entry in this invoice's period")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Show" }));
  expect(await screen.findByText("Call with the port office")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Add to matching lines" }));
  expect(await screen.findByText("Added to the invoice")).toBeTruthy();
});
