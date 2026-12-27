// Review rev5: the logo file chosen on the entity page is uploaded on save.
import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { createMemoryRouter, RouterProvider } from "react-router";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { mockFetch } from "../../../mock/handle.ts";
import Entity from "./Entity.tsx";
import { mock } from "./mock.ts";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

it("uploads a chosen logo on save", async () => {
  // jsdom has no object URLs for the image preview.
  (URL as unknown as { createObjectURL: () => string }).createObjectURL = () => "blob:test";
  (URL as unknown as { revokeObjectURL: () => void }).revokeObjectURL = () => {};
  const calls: { url: string; method: string }[] = [];
  const base = mockFetch(mock());
  vi.stubGlobal("fetch", async (path: string | URL, init?: RequestInit) => {
    calls.push({ url: String(path), method: init?.method ?? "GET" });
    // The mock reader cannot take a FormData body from jsdom; answer the upload directly.
    if (String(path).endsWith("/logo") && init?.method === "POST") {
      return new Response(JSON.stringify({ billing_entity: { id: 1, logo_filename: "logos/mock.png" } }), {
        status: 200,
        headers: { "content-type": "application/json" },
      });
    }
    return base(path, init);
  });
  render(
    <QueryClientProvider client={new QueryClient()}>
      <RouterProvider
        router={createMemoryRouter(
          [
            { path: "/legal-entities/:id", element: <Entity /> },
            { path: "*", element: <p>left the page</p> },
          ],
          { initialEntries: ["/legal-entities/1"] },
        )}
      />
    </QueryClientProvider>,
  );
  await screen.findByText("Payment accounts");
  const input = screen.getByLabelText("Logo", { exact: false }) as HTMLInputElement;
  const file = new File(["png"], "logo.png", { type: "image/png" });
  fireEvent.change(input, { target: { files: [file] } });
  fireEvent.click(screen.getByRole("button", { name: "Save changes" }));
  await waitFor(
    () => {
      expect(calls.some((c) => c.method === "PUT" && c.url.endsWith("/legal-entities/1"))).toBe(true);
    },
    { timeout: 2000 },
  );
  console.log("CALLS", JSON.stringify(calls));
  expect(
    calls.some((c) => c.url.endsWith("/logo") && c.method === "POST"),
    `calls: ${JSON.stringify(calls)}`,
  ).toBe(true);
});
