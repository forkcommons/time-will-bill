import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { createMemoryRouter, RouterProvider } from "react-router";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { ToastProvider, type Me } from "../../kit";
import { MeContext } from "../../kit/me.ts";
import { mockFetch, problem, type MockRoute } from "../../../mock/handle.ts";
import ApprovalDetail from "./ApprovalDetail.tsx";
import ApprovalsList from "./ApprovalsList.tsx";
import Periods from "./Periods.tsx";
import { mock } from "./mock.ts";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const admin: Me = {
  user: { id: 1, username: "sam", name: "Sam Example", is_admin: true },
  permissions: [],
  modules: ["time_approvals"],
  settings: {},
};

const bob: Me = {
  user: { id: 3, username: "bob", name: "Bob Example", is_admin: false },
  permissions: [],
  modules: ["time_approvals"],
  settings: {},
};

function show(element: React.ReactNode, path = "/", me: Me = admin, at?: string, routes: MockRoute[] = mock()) {
  vi.stubGlobal("fetch", mockFetch(routes));
  const router = createMemoryRouter([{ path: path.includes(":") ? path : "*", element }], {
    initialEntries: [at ?? (path.includes(":") ? "/approvals/1" : "/")],
  });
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

it("lists pending approvals and my requests", async () => {
  show(<ApprovalsList />);
  expect(await screen.findByRole("heading", { level: 1, name: "Time Approvals" })).toBeTruthy();
  expect(await screen.findByText("Pending Approvals")).toBeTruthy();
  expect(await screen.findByText("Time Entry #101")).toBeTruthy();
  expect(screen.getByText("My Requests")).toBeTruthy();
  expect(screen.getByText("Waiting for the manager review.")).toBeTruthy();
  expect(screen.getAllByRole("link", { name: "View Details" }).length).toBe(2);
});

it("approves a pending time entry from the list", async () => {
  show(<ApprovalsList />);
  await screen.findByText("Time Entry #101");
  fireEvent.click(screen.getAllByRole("button", { name: "Approve" })[0]!);
  expect(await screen.findByText("No pending approvals")).toBeTruthy();
  expect(screen.queryByText("Time Entry #101")).toBeNull();
});

it("asks for a reason before rejecting a time entry", async () => {
  show(<ApprovalsList />);
  await screen.findByText("Time Entry #101");
  fireEvent.click(screen.getByRole("button", { name: "Reject" }));
  const dialog = await screen.findByRole("dialog");
  fireEvent.click(within(dialog).getByRole("button", { name: "Reject" }));
  expect(await within(dialog).findByText("Enter the reason for the rejection.")).toBeTruthy();
  fireEvent.change(within(dialog).getByLabelText(/Reason for rejection/), {
    target: { value: "Wrong project" },
  });
  fireEvent.click(within(dialog).getByRole("button", { name: "Reject" }));
  expect(await screen.findByText("No pending approvals")).toBeTruthy();
});

it("shows an approval with its time entry and approves it", async () => {
  show(<ApprovalDetail />, "/approvals/:id");
  expect(await screen.findByRole("heading", { level: 1, name: "Approval Details" })).toBeTruthy();
  expect(await screen.findByText("Harbour lease")).toBeTruthy();
  expect(screen.getByText("Second pass through the annexes")).toBeTruthy();
  expect(screen.getByText("ann")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Approve" }));
  expect(await screen.findByText("Approved", { exact: true })).toBeTruthy();
  expect(screen.queryByRole("button", { name: "Approve" })).toBeNull();
});

it("rejects an approval from its page and cancels my own request", async () => {
  show(<ApprovalDetail />, "/approvals/:id");
  await screen.findByText("Harbour lease");
  fireEvent.click(screen.getByRole("button", { name: "Reject" }));
  const dialog = await screen.findByRole("dialog");
  fireEvent.change(within(dialog).getByLabelText(/Reason for rejection/), {
    target: { value: "Not billable" },
  });
  fireEvent.click(within(dialog).getByRole("button", { name: "Reject" }));
  expect(await screen.findByText("Rejected", { exact: true })).toBeTruthy();
  expect(screen.getByText("Not billable")).toBeTruthy();

  cleanup();
  show(<ApprovalDetail />, "/approvals/:id", admin, "/approvals/3");
  await screen.findByText("Waiting for the manager review.");
  fireEvent.click(screen.getByRole("button", { name: "Cancel Request" }));
  expect(await screen.findByText("Cancelled", { exact: true })).toBeTruthy();
});

it("submits my draft week and deletes a rejected one", async () => {
  show(<Periods />);
  expect(await screen.findByRole("heading", { level: 1, name: "Timesheet Periods" })).toBeTruthy();
  expect(await screen.findByText("Locked Periods CSV")).toBeTruthy();
  expect(await screen.findByRole("button", { name: "Save policy" })).toBeTruthy();
  const badges = (text: string) =>
    screen.queryAllByText(text).filter((el) => el.classList.contains("badge"));
  await waitFor(() => expect(badges("Draft").length).toBe(1));
  fireEvent.click(screen.getAllByRole("button", { name: "Submit" })[0]!);
  await waitFor(() => expect(badges("Draft").length).toBe(0));

  fireEvent.click(screen.getByRole("button", { name: "Delete" }));
  const dialog = await screen.findByRole("dialog");
  expect(within(dialog).getByText(/The period is lost/)).toBeTruthy();
  fireEvent.click(within(dialog).getByRole("button", { name: "Delete" }));
  await waitFor(() => expect(screen.queryByRole("button", { name: "Delete" })).toBeNull());
});

it("saves the timesheet policy", async () => {
  show(<Periods />);
  const days = (await screen.findByLabelText("Auto lock days")) as HTMLInputElement;
  expect(days.value).toBe("7");
  fireEvent.change(days, { target: { value: "14" } });
  fireEvent.click(screen.getByRole("button", { name: "Save policy" }));
  expect(await screen.findByText("Timesheet policy updated.")).toBeTruthy();
  expect((screen.getByLabelText("Auto lock days") as HTMLInputElement).value).toBe("14");
});

it("hides the policy and approval actions from a person who is not an approver", async () => {
  const denied: MockRoute[] = mock().map(([method, path, answer]) =>
    method === "GET" && path === "/api/v1/timesheet-policy"
      ? [method, path, () => problem(403, "Access denied")]
      : [method, path, answer],
  );
  show(<Periods />, "/", bob, undefined, denied);
  expect(await screen.findByRole("heading", { level: 1, name: "Timesheet Periods" })).toBeTruthy();
  await waitFor(() =>
    expect(
      screen.queryAllByText("Submitted").filter((el) => el.classList.contains("badge")).length,
    ).toBe(1),
  );
  expect(screen.queryByRole("button", { name: "Approve" })).toBeNull();
  expect(screen.queryByText("Locked Periods CSV")).toBeNull();
  expect(screen.queryByRole("button", { name: "Save policy" })).toBeNull();
});

it("approves chosen requests and cancels a request from the lists", async () => {
  show(<ApprovalsList />);
  await screen.findByText("Time Entry #101");
  fireEvent.click(screen.getByRole("checkbox", { name: "Choose this approval" }));
  fireEvent.click(screen.getByRole("button", { name: "Approve chosen" }));
  expect(await screen.findByText("No pending approvals")).toBeTruthy();
  const cancel = screen.getAllByRole("button", { name: "Cancel request" })[0]!;
  fireEvent.click(cancel);
  expect(await screen.findByText("No pending requests")).toBeTruthy();
});
