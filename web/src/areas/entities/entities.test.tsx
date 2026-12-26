import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { createMemoryRouter, RouterProvider } from "react-router";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { mockFetch } from "../../../mock/handle.ts";
import Account from "./Account.tsx";
import ClientEntity from "./ClientEntity.tsx";
import ClientList from "./ClientList.tsx";
import Entity from "./Entity.tsx";
import List from "./List.tsx";
import New from "./New.tsx";
import Series from "./Series.tsx";
import { mock } from "./mock.ts";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const show = (path: string, pattern: string, element: React.ReactNode) => {
  vi.stubGlobal("fetch", mockFetch(mock()));
  render(
    <QueryClientProvider client={new QueryClient()}>
      <RouterProvider
        router={createMemoryRouter(
          [
            { path: pattern, element },
            { path: "*", element: <p>left the page</p> },
          ],
          { initialEntries: [path] },
        )}
      />
    </QueryClientProvider>,
  );
};

it("lists the legal entities with their accounts", async () => {
  show("/legal-entities", "/legal-entities", <List />);
  expect(await screen.findByText("Acme Studio")).toBeTruthy();
  expect(await screen.findByText("Northwind Traders")).toBeTruthy();
  expect(await screen.findByText("2")).toBeTruthy();
});

it("opens a legal entity with its accounts and series", async () => {
  show("/legal-entities/1", "/legal-entities/:id", <Entity />);
  expect(await screen.findByText("Payment accounts")).toBeTruthy();
  expect(await screen.findByText("Example Bank · EUR")).toBeTruthy();
  expect(await screen.findByText("Series by client")).toBeTruthy();
  expect(await screen.findByText("CLIENTA-{SEQ}")).toBeTruthy();
  expect((await screen.findByLabelText("Short name, in lists", { exact: false }) as HTMLInputElement).value).toBe("Acme Studio");
});

it("shows a numbering error at its field and saves", async () => {
  show("/legal-entities/1", "/legal-entities/:id", <Entity />);
  const format = await screen.findByLabelText("Number format", { exact: false });
  fireEvent.change(format, { target: { value: "ACME-{SEQ}-{WEEK}" } });
  fireEvent.click(screen.getByRole("button", { name: "Save changes" }));
  expect((await screen.findAllByText("Unknown token(s): {WEEK}")).length).toBeGreaterThan(0);
  fireEvent.change(format, { target: { value: "ACME-{YYYY}-{SEQ}" } });
  fireEvent.click(screen.getByRole("button", { name: "Save changes" }));
  expect(await screen.findByText("Payment accounts")).toBeTruthy();
});

it("asks for a short name on a new legal entity", async () => {
  show("/legal-entities/new", "/legal-entities/new", <New />);
  fireEvent.click(await screen.findByRole("button", { name: "Create entity" }));
  expect(await screen.findByText("Please fill in this field.")).toBeTruthy();
});

it("creates an account and shows a duplicate IBAN", async () => {
  show("/legal-entities/1/accounts/new", "/legal-entities/:id/accounts/new", <Account />);
  const bank = await screen.findByLabelText("Bank, short name for lists");
  const currency = screen.getByLabelText("Currency", { exact: false });
  const iban = screen.getByLabelText("IBAN", { exact: false });
  fireEvent.change(bank, { target: { value: "Other Bank" } });
  fireEvent.change(currency, { target: { value: "EUR" } });
  fireEvent.change(iban, { target: { value: "DE89370400440532013000" } });
  fireEvent.click(screen.getByRole("button", { name: "Save account" }));
  expect(await screen.findByText("An account with this IBAN and currency already exists")).toBeTruthy();
});

it("shows the series form with the client and its legal entities", async () => {
  show("/legal-entities/1/series/new", "/legal-entities/:id/series/new", <Series />);
  expect(await screen.findByLabelText("Client", { exact: false })).toBeTruthy();
  expect(await screen.findByLabelText("Bill to", { exact: false })).toBeTruthy();
  expect(await screen.findByText("Save series")).toBeTruthy();
});

it("lists the legal entities of a client and asks for a legal name", async () => {
  show("/clients/1/legal-entities", "/clients/:client_id/legal-entities", <ClientList />);
  expect(await screen.findByText("Example Holding S.L.")).toBeTruthy();
  cleanup();
  show("/clients/1/legal-entities/new", "/clients/:client_id/legal-entities/new", <ClientEntity />);
  fireEvent.click(await screen.findByRole("button", { name: "Save" }));
  expect(await screen.findByText("Please fill in this field.")).toBeTruthy();
});
