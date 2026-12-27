import { afterEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { createMemoryRouter, RouterProvider } from "react-router";
import { QueryClient, QueryClientProvider, defaultScheduler, notifyManager } from "@tanstack/react-query";
import { mockFetch } from "../../../mock/handle.ts";
import { eventToKey, normalizeKey, ownKey } from "../../kit/keys.ts";
import { MeContext, type Me } from "../../kit/me.ts";
import { ToastProvider } from "../../kit/overlay.tsx";
import { entryAllowed } from "../../app/visible.ts";
import { Frame } from "../../app/Frame.tsx";
import Notices from "./Notices.tsx";
import Shortcuts from "./Shortcuts.tsx";
import Timer from "./Timer.tsx";
import { mock } from "./mock.ts";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const show = (element: React.ReactNode) => {
  vi.stubGlobal("fetch", mockFetch(mock()));
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <ToastProvider>
        <RouterProvider router={createMemoryRouter([{ path: "*", element }])} />
      </ToastProvider>
    </QueryClientProvider>,
  );
};

// Let the query cache notify React in microtasks instead of a timer, so this
// test does not wait on wall-clock polling timeouts under load.
async function flushTasks() {
  await act(async () => {
    for (let i = 0; i < 64; i += 1) {
      await Promise.resolve();
    }
  });
}

describe("the bell", () => {
  it("shows the count, lists the notices and dismisses one", async () => {
    notifyManager.setScheduler(queueMicrotask);
    try {
      show(<Notices />);
      await flushTasks();
      const bell = screen.getByRole("button", { name: "Notices, 1 new" });
      fireEvent.click(bell);
      await flushTasks();
      expect(screen.getByText("No time logged yet")).toBeTruthy();
      fireEvent.click(screen.getByRole("button", { name: "Dismiss" }));
      await flushTasks();
      expect(screen.getByText("No new notices")).toBeTruthy();
    } finally {
      notifyManager.setScheduler(defaultScheduler);
    }
  });
});

describe("the timer", () => {
  it("shows the running timer, pauses it and stops it", async () => {
    show(<Timer />);
    expect(await screen.findByText(/^01:02:/)).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Pause" }));
    expect(await screen.findByRole("button", { name: "Resume" })).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Stop" }));
    expect(await screen.findByRole("link", { name: "Start Timer" })).toBeTruthy();
  });
});

describe("shortcut keys", () => {
  it("normalizes keys and follows the own key of a person", () => {
    expect(normalizeKey("  Cmd + Shift + Z ")).toBe("ctrl + shift + z");
    expect(eventToKey(new KeyboardEvent("keydown", { key: "k", ctrlKey: true }))).toBe("ctrl+k");
    expect(ownKey({ global_sidebar: "ctrl+shift+b" }, "global_sidebar", "ctrl+b")).toBe("ctrl+shift+b");
    expect(ownKey({}, "global_sidebar", "ctrl+b")).toBe("ctrl+b");
  });

  it("records a new key and saves it", async () => {
    show(<Shortcuts />);
    expect(await screen.findByText("Global")).toBeTruthy();
    const button = screen.getByRole("button", { name: /Change shortcut for Toggle search/ });
    fireEvent.click(button);
    fireEvent.keyDown(window, { key: "F", ctrlKey: true, shiftKey: true });
    await waitFor(() => expect(button.textContent).toContain("Ctrl + ⇧ + F"));
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    expect(await screen.findByText("Shortcuts saved.")).toBeTruthy();
    // Revert goes back to the default key.
    fireEvent.click(screen.getByRole("button", { name: "Revert" }));
    await waitFor(() => expect(screen.getByRole("button", { name: /Change shortcut for Toggle search/ }).textContent).toContain("Ctrl + /"));
  });
});

describe("menu switches", () => {
  const me: Me = {
    user: { id: 2, username: "kim", name: "Kim", is_admin: false },
    permissions: ["view_weekly_goals"],
    modules: ["weekly_goals"],
    settings: { ui_show_weekly_goals: true },
  };
  const entry = { id: "weekly_goals", module: "weekly_goals", permission: "view_weekly_goals" };
  it("hides the menu entry that the person turned off, and keeps permissions in force", () => {
    expect(entryAllowed(me, entry)).toBe(true);
    expect(entryAllowed({ ...me, settings: { ui_show_weekly_goals: false } }, entry)).toBe(false);
    expect(entryAllowed({ ...me, permissions: [], settings: {} }, entry)).toBe(false);
    expect(entryAllowed({ ...me, modules: [], settings: {} }, entry)).toBe(false);
  });
  it("hides expenses too when its switch is off", () => {
    const expenses = { id: "expenses", module: "expenses" };
    const withExpenses: Me = { ...me, modules: ["expenses", "weekly_goals"], settings: { ui_show_expenses: true } };
    expect(entryAllowed(withExpenses, expenses)).toBe(true);
    expect(entryAllowed({ ...withExpenses, settings: { ui_show_expenses: false } }, expenses)).toBe(false);
    expect(entryAllowed({ ...withExpenses, settings: { ui_show_weekly_goals: false } }, expenses)).toBe(true);
  });
});


function showFrame(me: Me) {
  const calls: string[] = [];
  const inner = mockFetch(mock());
  vi.stubGlobal("fetch", async (path: string | URL, init?: RequestInit) => {
    calls.push(new URL(path, "http://mock.invalid").pathname);
    return inner(path, init);
  });
  const router = createMemoryRouter(
    [{ path: "/", element: <Frame />, children: [{ index: true, element: <div>Home page</div> }] }],
    { initialEntries: ["/"] },
  );
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <MeContext.Provider value={me}>
        <ToastProvider>
          <RouterProvider router={router} />
        </ToastProvider>
      </MeContext.Provider>
    </QueryClientProvider>,
  );
  return { calls, router };
}

const baseMe: Me = {
  user: { id: 1, username: "sam", name: "Sam Example", is_admin: true },
  permissions: [],
  modules: ["weekly_goals"],
  settings: {},
};

describe("the frame", () => {
  it("hides a menu entry that the person turned off", async () => {
    showFrame(baseMe);
    expect(await screen.findByRole("link", { name: "Weekly Goals" })).toBeTruthy();
    cleanup();
    showFrame({ ...baseMe, settings: { ui_show_weekly_goals: false } });
    await screen.findByText("Home page");
    expect(screen.queryByRole("link", { name: "Weekly Goals" })).toBeNull();
  });

  it("shows a notice while the computer is offline", async () => {
    showFrame(baseMe);
    await screen.findByText("Home page");
    expect(screen.queryByText("You're offline. Some features may be limited.")).toBeNull();
    act(() => void dispatchEvent(new Event("offline")));
    expect(await screen.findByText("You're offline. Some features may be limited.")).toBeTruthy();
    act(() => void dispatchEvent(new Event("online")));
    await waitFor(() => expect(screen.queryByText("You're offline. Some features may be limited.")).toBeNull());
  });

  it("loads everything again when the live stream says reload", async () => {
    const sources: { onmessage?: (m: { data: string }) => void; close: () => void }[] = [];
    vi.stubGlobal("EventSource", class {
      onmessage?: (m: { data: string }) => void;
      close = vi.fn();
      constructor() {
        sources.push(this);
      }
    });
    const { calls } = showFrame(baseMe);
    await screen.findByText("Home page");
    await waitFor(() => expect(calls.filter((c) => c === "/api/v1/settings/keyboard-shortcuts").length).toBe(1));
    await waitFor(() => expect(sources.length).toBeGreaterThan(0));
    act(() => sources[0]!.onmessage?.({ data: '{"event":"reload","data":null}' }));
    await waitFor(() => expect(calls.filter((c) => c === "/api/v1/settings/keyboard-shortcuts").length).toBeGreaterThan(1));
  });
});
