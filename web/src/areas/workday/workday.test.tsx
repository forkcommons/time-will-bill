import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { createMemoryRouter, RouterProvider } from "react-router";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MeContext, ToastProvider, type Me } from "../../kit";
import { mockFetch } from "../../../mock/handle.ts";
import AdminCorrections from "./AdminCorrections.tsx";
import AdminViolations from "./AdminViolations.tsx";
import History from "./History.tsx";
import Violations from "./Violations.tsx";
import Widget from "./Widget.tsx";
import { mock } from "./mock.ts";

const me: Me = {
  user: { id: 1, username: "sam", name: "Sam Example", is_admin: true },
  permissions: [],
  modules: ["workday"],
  settings: { currency: "EUR", language: "en", theme: "light", timezone: "UTC", date_format: "YYYY-MM-DD", time_format: "24h" },
};

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
  sessionStorage.clear();
});

function show(element: React.ReactNode, route = "*", initial = "/") {
  vi.stubGlobal("fetch", mockFetch(mock()));
  const router = createMemoryRouter([{ path: route, element }], { initialEntries: [initial] });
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

it("shows the attendance of the person with warnings and correction requests", async () => {
  show(<History />, "/workday", "/workday");
  expect(await screen.findByRole("heading", { name: "My attendance", level: 1 })).toBeTruthy();
  expect(await screen.findByText("Workday today")).toBeTruthy();
  expect(await screen.findByText("Attendance records")).toBeTruthy();
  expect((await screen.findAllByText("Vacation")).length).toBeGreaterThan(0);
  expect(await screen.findByText("Worked 11.00h exceeds standard 8.0h")).toBeTruthy();
  expect(await screen.findByText("Forgot to press Start Workday")).toBeTruthy();
  expect((await screen.findAllByRole("button", { name: "Request change" })).length).toBeGreaterThan(0);
});

it("sends a missing workday with its reason", async () => {
  show(<History />, "/workday", "/workday");
  const date = (await screen.findByLabelText("Date", { exact: false })) as HTMLInputElement;
  expect(date.value).not.toBe("");
  fireEvent.change(screen.getByLabelText("Reason (required)", { exact: false }), { target: { value: "Forgot to clock in" } });
  fireEvent.click(screen.getByRole("button", { name: "Submit correction request" }));
  expect(await screen.findByText("Correction request submitted for review")).toBeTruthy();
});

it("refuses a reason that is missing and opens the change dialog of a period", async () => {
  show(<History />, "/workday", "/workday");
  const reasons = (await screen.findAllByLabelText("Reason (required)", { exact: false })) as HTMLInputElement[];
  fireEvent.change(reasons[0]!, { target: { value: "" } });
  fireEvent.click(screen.getByRole("button", { name: "Submit correction request" }));
  expect((await screen.findAllByText("Please fill in this field.")).length).toBeGreaterThan(0);
  fireEvent.click((await screen.findAllByRole("button", { name: "Request change" }))[0]!);
  const dialog = await screen.findByRole("dialog");
  expect(within(dialog).getByLabelText("Start time", { exact: false })).toBeTruthy();
});

it("lists the working time limits and submits a justification", async () => {
  show(<Violations />, "/workday/violations", "/workday/violations");
  expect(await screen.findByRole("heading", { name: "Working time limits", level: 1 })).toBeTruthy();
  expect(await screen.findByText("Daily limit")).toBeTruthy();
  expect(await screen.findByText("Client release night")).toBeTruthy();
  fireEvent.click(await screen.findByRole("button", { name: "Submit justification" }));
  const reason = (await screen.findByLabelText("Your reason", { exact: false })) as HTMLTextAreaElement;
  fireEvent.change(reason, { target: { value: "Short" } });
  fireEvent.click(screen.getByRole("button", { name: "Submit" }));
  expect(await screen.findByText("Please write at least 10 characters.")).toBeTruthy();
  fireEvent.change(reason, { target: { value: "The release needed the whole evening." } });
  fireEvent.click(screen.getByRole("button", { name: "Submit" }));
  expect(await screen.findByText("Thank you. Your justification has been submitted.")).toBeTruthy();
});

it("approves a pending attendance correction as an admin", async () => {
  show(<AdminCorrections />, "/workday/corrections", "/workday/corrections");
  expect(await screen.findByRole("heading", { name: "Attendance corrections", level: 1 })).toBeTruthy();
  expect(await screen.findByText("Forgot to press Start Workday")).toBeTruthy();
  expect(await screen.findByText("Sam Example")).toBeTruthy();
  fireEvent.change(screen.getByLabelText("Comment"), { target: { value: "Fine" } });
  fireEvent.click(screen.getByRole("button", { name: "Approve" }));
  expect(await screen.findByText("Correction approved and applied")).toBeTruthy();
  await waitFor(() => expect(screen.getByText("No pending corrections.")).toBeTruthy());
});

it("acknowledges a submitted justification as an admin", async () => {
  show(<AdminViolations />, "/workday/violations-admin", "/workday/violations-admin");
  expect(await screen.findByRole("heading", { name: "Working time limit reviews", level: 1 })).toBeTruthy();
  expect(await screen.findByText("Client release night")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Acknowledge" }));
  expect(await screen.findByText("Violation acknowledged")).toBeTruthy();
  await waitFor(() => expect(screen.getByText("No records.")).toBeTruthy());
  fireEvent.click(screen.getByRole("tab", { name: "All" }));
  expect((await screen.findAllByText("Daily limit")).length).toBeGreaterThan(0);
});

it("shows the widget and ends the workday", async () => {
  show(<Widget />);
  expect(await screen.findByText("Workday")).toBeTruthy();
  expect((await screen.findAllByText(/At work/)).length).toBeGreaterThan(0);
  fireEvent.click(screen.getByRole("button", { name: "End Workday" }));
  expect(await screen.findByText("Workday ended")).toBeTruthy();
  expect(await screen.findByRole("button", { name: "Start Workday" })).toBeTruthy();
});
