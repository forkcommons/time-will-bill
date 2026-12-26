import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { createMemoryRouter, RouterProvider } from "react-router";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MeContext, ToastProvider, type Me } from "../../kit";
import { mockFetch } from "../../../mock/handle.ts";
import ChatWorkspace from "./Workspace.tsx";
import ChatWidget from "./ChatWidget.tsx";
import { mock } from "./mock.ts";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
  localStorage.clear();
});

const me: Me = {
  user: { id: 1, username: "sam", name: "Sam Example", is_admin: true },
  permissions: [],
  modules: ["team_chat"],
  settings: { office_name: "Example Office", currency: "EUR", timezone: "UTC", date_format: "YYYY-MM-DD", time_format: "24h" },
};

function show(element: React.ReactNode, path = "/chat/channels/1") {
  vi.stubGlobal("fetch", mockFetch(mock()));
  const router = createMemoryRouter(
    [
      { path: "/", element },
      { path: "/chat", element },
      { path: "/chat/channels/:id", element },
    ],
    { initialEntries: [path] },
  );
  return render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <MeContext.Provider value={me}>
        <ToastProvider>
          <RouterProvider router={router} />
        </ToastProvider>
      </MeContext.Provider>
    </QueryClientProvider>,
  );
}

it("shows the channels, the messages and the attachments of a channel", async () => {
  show(<ChatWorkspace />);
  expect(await screen.findByRole("heading", { name: "General" })).toBeTruthy();
  expect(document.body.textContent).toContain("Hello team");
  expect(screen.getByText("#task-12")).toBeTruthy();
  expect(screen.getByRole("link", { name: /plan\.pdf/ })).toBeTruthy();
  expect(screen.getByText("1 reply")).toBeTruthy();
  // The thread reply stays out of the main list.
  expect(screen.queryByText("A thread reply")).toBeNull();
  expect(screen.getByRole("button", { name: /👍 reaction, 1/ })).toBeTruthy();
});

it("reacts, opens the thread and sends a message", async () => {
  show(<ChatWorkspace />);
  const reaction = await screen.findByRole("button", { name: /👍 reaction, 1/ });
  fireEvent.click(reaction);
  expect(await screen.findByRole("button", { name: /👍 reaction, 2/ })).toBeTruthy();

  fireEvent.click(screen.getAllByRole("button", { name: "Thread" })[0]!);
  expect(await screen.findByRole("heading", { name: "Thread" })).toBeTruthy();
  expect(await screen.findByText("A thread reply")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Close" }));

  const box = screen.getByLabelText("Message");
  fireEvent.change(box, { target: { value: "Hello from the test" } });
  fireEvent.click(screen.getByRole("button", { name: "Send" }));
  expect(await screen.findByText("Hello from the test")).toBeTruthy();
});

it("creates a channel from the dialog", async () => {
  show(<ChatWorkspace />, "/chat");
  fireEvent.click(await screen.findByRole("button", { name: "Create channel" }));
  expect(await screen.findByRole("heading", { name: "Create Channel" })).toBeTruthy();
  fireEvent.change(screen.getByLabelText(/Channel Name/), { target: { value: "Design" } });
  fireEvent.click(screen.getByRole("button", { name: "Create" }));
  expect(await screen.findByRole("heading", { name: "Design" })).toBeTruthy();
});

it("the widget shows unread messages and opens a conversation", async () => {
  show(<ChatWidget />, "/");
  const button = await screen.findByRole("button", { name: "Chat, 1 unread" });
  fireEvent.click(button);
  expect(await screen.findByRole("heading", { name: "Chat" })).toBeTruthy();
  expect(await screen.findByText("General")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: /Bob Example/ }));
  expect(await screen.findByText("Can we talk?")).toBeTruthy();
  fireEvent.change(screen.getByLabelText("Message"), { target: { value: "On my way" } });
  fireEvent.click(screen.getByRole("button", { name: "Send" }));
  await waitFor(() => expect(screen.getByText("On my way")).toBeTruthy());
});

it("shows a message of the search", async () => {
  show(<ChatWorkspace />);
  await screen.findByRole("heading", { name: "General" });
  fireEvent.click(screen.getByRole("button", { name: "Search" }));
  fireEvent.change(screen.getByLabelText("Search messages"), { target: { value: "ready" } });
  fireEvent.click(screen.getAllByRole("button", { name: "Search" })[1]!);
  expect((await screen.findAllByText("Hi Sam, ready.")).length).toBeGreaterThan(0);
});
