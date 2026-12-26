import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { createMemoryRouter, RouterProvider } from "react-router";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { mockFetch, ok, type MockRoute } from "../../../mock/handle.ts";
import { MeContext, ToastProvider, type Me } from "../../kit";
import Email from "./Email.tsx";
import TemplateEdit from "./TemplateEdit.tsx";
import { mock } from "./mock.ts";

const me: Me = {
  user: { id: 1, username: "sam", name: "Sam Example", is_admin: true },
  permissions: [],
  modules: [],
  settings: {},
};

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const show = (element: React.ReactNode, path: string, url: string, routes: MockRoute[]) => {
  vi.stubGlobal("fetch", mockFetch(routes));
  const router = createMemoryRouter([{ path, element }], { initialEntries: [url] });
  return render(
    <QueryClientProvider client={new QueryClient()}>
      <MeContext.Provider value={me}>
        <ToastProvider>
          <RouterProvider router={router} />
        </ToastProvider>
      </MeContext.Provider>
    </QueryClientProvider>,
  );
};

it("Email: Reset puts the saved configuration back into the form", async () => {
  const routes = mock().map((r): MockRoute => {
    if (r[0] === "GET" && r[1] === "/api/v1/admin/email/config") {
      return ["GET", r[1], () => ok({
        enabled: true, server: "smtp.example.test", port: 587, use_tls: true, use_ssl: false,
        username: "mailer", password_set: true, default_sender: "office@example.test", test_recipient: "",
      })];
    }
    return r;
  });
  const calls: string[] = [];
  const inner = mockFetch(routes);
  vi.stubGlobal("fetch", async (path: string | URL, init?: RequestInit) => {
    calls.push(String(path));
    return inner(path, init);
  });
  const router = createMemoryRouter([{ path: "/settings/email", element: <Email /> }], { initialEntries: ["/settings/email"] });
  render(
    <QueryClientProvider client={new QueryClient()}>
      <MeContext.Provider value={me}>
        <ToastProvider>
          <RouterProvider router={router} />
        </ToastProvider>
      </MeContext.Provider>
    </QueryClientProvider>,
  );
  const server = await screen.findByLabelText("Mail Server") as HTMLInputElement;
  expect(server.value).toBe("smtp.example.test");
  fireEvent.change(server, { target: { value: "changed.example.test" } });
  expect(server.value).toBe("changed.example.test");
  const before = calls.filter((c) => c.includes("/api/v1/admin/email/config")).length;
  fireEvent.click(screen.getByRole("button", { name: "Reset" }));
  await waitFor(() => {
    expect(calls.filter((c) => c.includes("/api/v1/admin/email/config")).length).toBeGreaterThan(before);
  });
  await waitFor(() => expect((screen.getByLabelText("Mail Server") as HTMLInputElement).value).toBe("smtp.example.test"));
});

it("TemplateEdit: shows a live preview and runs no scripts", async () => {
  show(<TemplateEdit />, "/settings/email-templates/:id/edit", "/settings/email-templates/1/edit", mock());
  const html = await screen.findByLabelText("HTML Template");
  const preview = await screen.findByTestId("template-preview");
  expect(preview.textContent).toContain("Hello {{ invoice.client_name }}");
  fireEvent.change(html, {
    target: { value: '<p>New <b>mail</b> text</p><script>window.__twbPwned = 1;</script><img src="x" onerror="window.__twbPwned = 2">' },
  });
  await waitFor(() => expect(screen.getByTestId("template-preview").textContent).toContain("New mail text"));
  const shown = screen.getByTestId("template-preview");
  expect(shown.querySelector("script")).toBeNull();
  expect(shown.querySelector("img")?.getAttribute("onerror")).toBeNull();
  expect((window as unknown as { __twbPwned?: number }).__twbPwned).toBeUndefined();
});
