import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { createMemoryRouter, RouterProvider } from "react-router";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { mockFetch } from "../../../mock/handle.ts";
import Create from "./Create.tsx";
import List from "./List.tsx";
import Pay from "./Pay.tsx";
import Success from "./Success.tsx";
import { mock } from "./mock.ts";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

function show(element: React.ReactNode, path = "*", initial = "/") {
  vi.stubGlobal("fetch", mockFetch(mock()));
  const router = createMemoryRouter([{ path, element }], { initialEntries: [initial] });
  render(
    <QueryClientProvider client={new QueryClient()}>
      <RouterProvider router={router} />
    </QueryClientProvider>,
  );
}

it("lists the gateways and offers the add button", async () => {
  show(<List />);
  expect(await screen.findByText("Payment Gateways")).toBeTruthy();
  expect(await screen.findByText("Stripe Test")).toBeTruthy();
  expect(await screen.findByText("PayPal Live")).toBeTruthy();
  expect(screen.getByRole("link", { name: "Add Gateway" })).toBeTruthy();
  // A gateway turned off by a restore without the old secret key says to enter its keys again.
  expect(await screen.findByText("Enter again")).toBeTruthy();
});

it("shows the fields of the chosen provider", async () => {
  show(<Create />);
  const provider = screen.getByLabelText("Provider", { exact: false });
  fireEvent.change(provider, { target: { value: "stripe" } });
  expect(await screen.findByLabelText("Publishable Key", { exact: false })).toBeTruthy();
  expect(screen.getByLabelText("Webhook Secret", { exact: false })).toBeTruthy();
  fireEvent.change(provider, { target: { value: "paypal" } });
  expect(await screen.findByLabelText("Client ID", { exact: false })).toBeTruthy();
  expect(screen.getByLabelText("Webhook ID", { exact: false })).toBeTruthy();
  expect(screen.queryByLabelText("Publishable Key", { exact: false })).toBeNull();
  fireEvent.change(provider, { target: { value: "mollie" } });
  expect(await screen.findByPlaceholderText("live_... or test_...")).toBeTruthy();
});

it("shows the bill and continues to the gateway", async () => {
  show(<Pay />, "/invoices/:id/pay", "/invoices/1/pay");
  expect(await screen.findByText("Pay Invoice")).toBeTruthy();
  expect(await screen.findByText("#INV-000001")).toBeTruthy();
  expect(screen.getByRole("button", { name: "Continue to Payment" })).toBeTruthy();
  expect(screen.getByText(/You will be redirected/)).toBeTruthy();
});

it("shows the payment success page with a way back to the bill", async () => {
  show(<Success />, "/payment-gateways/payment-success/:invoice_id", "/payment-gateways/payment-success/7");
  expect(await screen.findByText("Payment is being confirmed.")).toBeTruthy();
  expect(screen.getByRole("link", { name: "Open invoice" }).getAttribute("href")).toBe("/invoices/7");
});
