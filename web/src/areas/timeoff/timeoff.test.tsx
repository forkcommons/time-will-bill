import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { createMemoryRouter, RouterProvider } from "react-router";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MeContext, ToastProvider, type Me } from "../../kit";
import { mockFetch } from "../../../mock/handle.ts";
import Holidays from "./Holidays.tsx";
import LeaveTypeForm from "./LeaveTypeForm.tsx";
import NewRequest from "./NewRequest.tsx";
import RequestDetail from "./RequestDetail.tsx";
import TimeOff from "./TimeOff.tsx";
import { mock } from "./mock.ts";

const me: Me = {
  user: { id: 1, username: "sam", name: "Sam Example", is_admin: true },
  permissions: [],
  modules: [],
  settings: { currency: "EUR", language: "en", theme: "light", timezone: "UTC" },
};

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

function show(element: React.ReactNode, route: string, initial: string, extra: { path: string; element: React.ReactNode }[] = []) {
  vi.stubGlobal("fetch", mockFetch(mock()));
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

it("shows balances, overtime and the requests", async () => {
  show(<TimeOff />, "/time-off", "/time-off");
  expect(await screen.findByRole("heading", { name: "Time off", level: 1 })).toBeTruthy();
  expect(await screen.findByText("Leave balances")).toBeTruthy();
  expect((await screen.findAllByText("Vacation")).length).toBeGreaterThan(0);
  expect((await screen.findAllByText("Ann Worker")).length).toBeGreaterThan(0);
  expect((await screen.findAllByText("Submitted")).length).toBeGreaterThan(0);
  expect(await screen.findByText("Accumulated overtime (YTD)")).toBeTruthy();
  expect(screen.getByRole("link", { name: "Take as paid leave" })).toBeTruthy();
});

it("asks for a leave type and dates before a new request is sent", async () => {
  show(<NewRequest />, "/time-off/new", "/time-off/new", [{ path: "/time-off/:id", element: <p>saved request</p> }]);
  fireEvent.click(await screen.findByRole("button", { name: "Submit request" }));
  expect((await screen.findAllByText("Please fill in this field.")).length).toBe(3);
  fireEvent.change(screen.getByLabelText("Leave type", { exact: false }), { target: { value: "1" } });
  fireEvent.change(screen.getByLabelText("From", { exact: false }), { target: { value: "2026-03-09" } });
  fireEvent.change(screen.getByLabelText("To", { exact: false }), { target: { value: "2026-03-10" } });
  fireEvent.click(screen.getByRole("button", { name: "Submit request" }));
  expect(await screen.findByText("saved request")).toBeTruthy();
});

it("approves a request with a comment on the detail page", async () => {
  show(<RequestDetail />, "/time-off/:id", "/time-off/1");
  expect(await screen.findByRole("heading", { name: "Time-off request", level: 1 })).toBeTruthy();
  expect((await screen.findAllByText("Submitted")).length).toBeGreaterThan(0);
  fireEvent.change(screen.getByLabelText("Comment"), { target: { value: "Looks good" } });
  fireEvent.click(screen.getByRole("button", { name: "Approve" }));
  expect(await screen.findByText("Approved")).toBeTruthy();
  expect(await screen.findByText("Looks good")).toBeTruthy();
  await waitFor(() => expect(screen.queryByRole("button", { name: "Approve" })).toBeNull());
});

it("needs a name and a code for a leave type", async () => {
  show(<LeaveTypeForm />, "/time-off/leave-types/new", "/time-off/leave-types/new", [{ path: "/time-off/leave-types", element: <p>leave types page</p> }]);
  fireEvent.click(await screen.findByRole("button", { name: "Create leave type" }));
  expect((await screen.findAllByText("Please fill in this field.")).length).toBe(2);
  fireEvent.change(screen.getByLabelText("Name", { exact: false }), { target: { value: "Parental leave" } });
  fireEvent.change(screen.getByLabelText("Code", { exact: false }), { target: { value: "parental" } });
  fireEvent.click(screen.getByRole("button", { name: "Create leave type" }));
  expect(await screen.findByText("leave types page")).toBeTruthy();
});

it("previews and imports the holidays of a country", async () => {
  show(<Holidays />, "/time-off/holidays", "/time-off/holidays");
  expect(await screen.findByRole("heading", { name: "Holidays", level: 1 })).toBeTruthy();
  expect(await screen.findByText("Office day out")).toBeTruthy();
  fireEvent.change(await screen.findByLabelText("Country", { exact: false }), { target: { value: "DE" } });
  const region = (await screen.findAllByLabelText("Region", { exact: true })).find((el) => el.tagName === "SELECT");
  if (!region) throw new Error("no region select");
  fireEvent.change(region, { target: { value: "BY" } });
  expect((await screen.findAllByText("Epiphany")).length).toBeGreaterThan(0);
  fireEvent.click(screen.getByRole("button", { name: "Import holidays" }));
  await waitFor(() => expect(screen.getAllByText("Epiphany").length).toBeGreaterThan(0));
});
