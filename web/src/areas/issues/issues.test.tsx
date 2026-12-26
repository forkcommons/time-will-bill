import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { createMemoryRouter, RouterProvider } from "react-router";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MeContext, ToastProvider, type Me } from "../../kit";
import { mockFetch } from "../../../mock/handle.ts";
import Create from "./Create.tsx";
import Detail from "./Detail.tsx";
import Edit from "./Edit.tsx";
import List from "./List.tsx";
import { mock } from "./mock.ts";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const me: Me = {
  user: { id: 1, username: "sam", name: "Sam Example", is_admin: true },
  permissions: ["view_all_issues", "create_issues", "edit_all_issues"],
  modules: ["issues", "tasks", "clients"],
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

it("lists the issues with the four count cards and filters by status", async () => {
  show(<List />, "/issues");
  expect(await screen.findByText("Broken gate")).toBeTruthy();
  expect(await screen.findByText("Leaking roof")).toBeTruthy();
  expect(await screen.findByText("Total Issues")).toBeTruthy();
  expect(await screen.findByText("Open Issues")).toBeTruthy();
  expect((await screen.findAllByText("Resolved")).length).toBeGreaterThan(0);
  expect(await screen.findByText("2 entries")).toBeTruthy();
  fireEvent.change(screen.getAllByLabelText("Status")[0]!, { target: { value: "resolved" } });
  await waitFor(() => expect(screen.queryByText("Broken gate")).toBeNull());
  expect(await screen.findByText("Leaking roof")).toBeTruthy();
});

it("refuses an issue without a title and creates one with a client", async () => {
  show(<Create />, "/issues/new");
  expect(await screen.findByRole("heading", { name: "Create New Issue" })).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Create Issue" }));
  expect((await screen.findAllByText("Please fill in this field.")).length).toBeGreaterThan(0);
  fireEvent.change(screen.getByLabelText("Title", { exact: false }), {
    target: { value: "New problem" },
  });
  fireEvent.change(screen.getByLabelText("Client", { exact: false }), {
    target: { value: "1" },
  });
  fireEvent.click(screen.getByRole("button", { name: "Create Issue" }));
  expect(await screen.findByText("Issue created successfully.")).toBeTruthy();
});

it("shows the issue with its description, task forms and selects", async () => {
  show(<Detail />, "/issues/1", "/issues/:id");
  expect(await screen.findByRole("heading", { name: "Broken gate", level: 1 })).toBeTruthy();
  expect(await screen.findByText("The gate sticks and the latch is loose.")).toBeTruthy();
  expect(await screen.findByText("Task Management")).toBeTruthy();
  expect(await screen.findByText("Link to existing task:")).toBeTruthy();
  expect(await screen.findByText("Create new task from this issue:")).toBeTruthy();
  const status = screen.getByLabelText("Status") as HTMLSelectElement;
  fireEvent.change(status, { target: { value: "in_progress" } });
  expect(await screen.findByText("Issue status updated successfully.")).toBeTruthy();
  await waitFor(() => expect((screen.getByLabelText("Status") as HTMLSelectElement).value).toBe("in_progress"));
  const priority = screen.getByLabelText("Priority") as HTMLSelectElement;
  fireEvent.change(priority, { target: { value: "urgent" } });
  expect(await screen.findByText("Issue priority updated successfully.")).toBeTruthy();
  await waitFor(() => expect((screen.getByLabelText("Priority") as HTMLSelectElement).value).toBe("urgent"));
  const assign = screen.getAllByLabelText("Assigned To").at(-1) as HTMLSelectElement;
  fireEvent.change(assign, { target: { value: "" } });
  expect(await screen.findByText("Issue assigned successfully.")).toBeTruthy();
  await waitFor(() =>
    expect((screen.getAllByLabelText("Assigned To").at(-1) as HTMLSelectElement).value).toBe(""),
  );
});

it("refuses a closed issue coming back to in progress", async () => {
  show(<Detail />, "/issues/2", "/issues/:id");
  expect(await screen.findByRole("heading", { name: "Leaking roof", level: 1 })).toBeTruthy();
  const status = screen.getByLabelText("Status") as HTMLSelectElement;
  expect(status.value).toBe("resolved");
  fireEvent.change(status, { target: { value: "closed" } });
  expect(await screen.findByText("Issue status updated successfully.")).toBeTruthy();
  await waitFor(() => expect((screen.getByLabelText("Status") as HTMLSelectElement).value).toBe("closed"));
  fireEvent.change(screen.getByLabelText("Status"), { target: { value: "in_progress" } });
  expect(
    await screen.findByText("Cannot mark a closed or cancelled issue as in progress"),
  ).toBeTruthy();
});

it("edits an issue and saves the changes", async () => {
  show(<Edit />, "/issues/1/edit", "/issues/:id/edit");
  expect(await screen.findByRole("heading", { name: "Edit Issue" })).toBeTruthy();
  const title = (await screen.findByLabelText("Title", { exact: false })) as HTMLInputElement;
  expect(title.value).toBe("Broken gate");
  fireEvent.change(title, { target: { value: "Gate fixed" } });
  fireEvent.click(screen.getByRole("button", { name: "Save Changes" }));
  expect(await screen.findByText("Issue updated successfully.")).toBeTruthy();
});

it("deletes an issue after asking", async () => {
  show(<Detail />, "/issues/1", "/issues/:id");
  expect(await screen.findByRole("heading", { name: "Broken gate", level: 1 })).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Delete" }));
  expect(
    await screen.findByText(
      "Are you sure you want to delete this issue? The issue and its description are lost. Its linked task and time entries stay.",
    ),
  ).toBeTruthy();
  const buttons = screen.getAllByRole("button", { name: "Delete" });
  fireEvent.click(buttons[buttons.length - 1]!);
  expect(await screen.findByText("Issue deleted successfully.")).toBeTruthy();
});
