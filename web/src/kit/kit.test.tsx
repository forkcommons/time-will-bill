import { useState } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { createMemoryRouter, RouterProvider } from "react-router";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { readFileSync } from "node:fs";
import { mockFetch, ok, paged, problem } from "../../mock/handle.ts";
import { api, ApiError, withParams, type Page } from "./api.ts";
import { Form, toOutput, type Field } from "./form.tsx";
import { MentionTextarea } from "./mentions.tsx";
import { formatDate, formatDateTime, formatHours, formatMoney, parseHours, secondsToDecimal, startOfWeek } from "./format.ts";
import { allowed, type Me } from "./me.ts";
import { RichText } from "./richtext.tsx";
import { DataTable } from "./table.tsx";
import { setPseudo, t, tn } from "./t.ts";
import { niceMax } from "./charts.tsx";
import { closeLive, useLive } from "./live.ts";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const show = (element: React.ReactNode, path = "/") => {
  const router = createMemoryRouter([{ path: "*", element }], { initialEntries: [path] });
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <RouterProvider router={router} />
    </QueryClientProvider>,
  );
  return router;
};

describe("money, hours and dates", () => {
  it("rounds money half away from zero without float errors", () => {
    expect(formatMoney(1.005, "EUR")).toBe("€1.01");
    expect(formatMoney(-2.675, "USD")).toBe("-$2.68");
  });
  it("reads hours as 1:30, 1.5 or 1,5", () => {
    expect([parseHours("1:30"), parseHours("1.5"), parseHours("1,5"), parseHours("90m"), parseHours(".25")]).toEqual([5400, 5400, 5400, 5400, 900]);
    expect([parseHours("1:75"), parseHours("abc"), parseHours(""), parseHours("-1")]).toEqual([null, null, null, null]);
  });
  it("writes seconds as hours", () => {
    expect(secondsToDecimal(5400)).toBe("1.5");
    expect(secondsToDecimal(1)).toBe("0.0003");
    expect(formatHours(5400, "hm")).toBe("1:30");
    expect(formatHours(5400)).toBe("1.50");
  });
  it("shows a date without moving it, and an instant in the zone of the person", () => {
    expect(formatDate("2026-03-01", { date_format: "DD.MM.YYYY" })).toBe("01.03.2026");
    expect(formatDateTime("2026-03-01T23:30:00Z", { date_format: "YYYY-MM-DD", timezone: "Europe/Amsterdam" })).toBe("2026-03-02 00:30");
    expect(startOfWeek("2026-03-01", 1)).toBe("2026-02-23");
    expect(startOfWeek("2026-03-01", 0)).toBe("2026-03-01");
  });
});

describe("texts", () => {
  it("fills names and plural, and marks texts for the walk", () => {
    expect(t("Page {page} of {pages}", { page: 2, pages: 3 })).toBe("Page 2 of 3");
    expect(tn("{count} entry", "{count} entries", 1)).toBe("1 entry");
    expect(tn("{count} entry", "{count} entries", 5)).toBe("5 entries");
    setPseudo(true);
    expect(t("Save")).toBe("⟦Save⟧");
    setPseudo(false);
  });
});

describe("who may see what", () => {
  const me: Me = { user: { id: 2, username: "kim", name: "Kim", is_admin: false }, permissions: ["view_projects"], modules: ["quotes"], settings: {} };
  it("needs the module and one of the permissions", () => {
    expect(allowed(me, {})).toBe(true);
    expect(allowed(me, { permission: ["edit_projects", "view_projects"] })).toBe(true);
    expect(allowed(me, { permission: "admin" })).toBe(false);
    expect(allowed(me, { module: "kanban" })).toBe(false);
    expect(allowed({ ...me, user: { ...me.user, is_admin: true } }, { permission: "admin", module: "quotes" })).toBe(true);
  });
});

describe("the API client", () => {
  it("sends X-TWB and gives the text and fields of an error", async () => {
    vi.stubGlobal("fetch", mockFetch([["POST", "/api/v1/x", ({ headers }) => problem(422, "No", { fields: { name: headers.get("X-TWB") } })]]));
    const error = (await api.post("/api/v1/x", {}).catch((e: unknown) => e)) as ApiError;
    expect([error.status, error.message, error.fields]).toEqual([422, "No", { name: "1" }]);
    expect(withParams("/a", { q: "x y", page: 1, none: "" })).toBe("/a?q=x+y&page=1");
  });
});

describe("mention help", () => {
  it("offers people after @ and puts the name in the text", async () => {
    vi.stubGlobal(
      "fetch",
      mockFetch([
        [
          "GET",
          "/api/users/search",
          () =>
            ok({
              users: [
                { id: 1, username: "anna", display_name: "Anna" },
                { id: 2, username: "bob", display_name: "Bob" },
              ],
            }),
        ],
      ]),
    );
    let text = "";
    function Wrap() {
      const [value, setValue] = useState("");
      return (
        <MentionTextarea
          id="note"
          value={value}
          onChange={(v) => {
            text = v;
            setValue(v);
          }}
        />
      );
    }
    const page = render(<Wrap />);
    const box = screen.getByRole("textbox") as HTMLTextAreaElement;
    fireEvent.change(box, { target: { value: "Hi @an" } });
    const option = await screen.findByRole("option", { name: /Anna/ });
    expect(option).toBeTruthy();
    fireEvent.keyDown(box, { key: "Enter" });
    expect(text).toBe("Hi @anna ");
    page.unmount();
  });
});

describe("forms", () => {
  const fields: Field[] = [
    { name: "title", label: "Title", type: "text", required: true },
    { name: "rate", label: "Rate", type: "money" },
  ];
  it("turns entries into values for the program", () => {
    expect(toOutput({ name: "a", label: "a", type: "money" }, "12,50")).toBe("12.50");
    expect(toOutput({ name: "a", label: "a", type: "hours", unit: "seconds" }, "1:30")).toBe(5400);
    expect(() => toOutput({ name: "a", label: "a", type: "number" }, "1.234567")).toThrow();
    expect(() => toOutput({ name: "a", label: "a", type: "daterange" }, { from: "2026-02-02", to: "2026-02-01" })).toThrow();
  });
  it("shows the error of the server at its field", async () => {
    const onSubmit = vi.fn().mockRejectedValue(new ApiError(422, "Bad", "", { rate: "Too high" }));
    show(<Form fields={fields} onSubmit={onSubmit} />);
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    expect(screen.getByText("Please fill in this field.")).toBeTruthy();
    expect(onSubmit).not.toHaveBeenCalled();
    fireEvent.change(screen.getByLabelText("Title", { exact: false }), { target: { value: "A" } });
    fireEvent.change(screen.getByLabelText("Rate"), { target: { value: "5" } });
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    expect(await screen.findByText("Too high")).toBeTruthy();
    expect(onSubmit).toHaveBeenCalledWith({ title: "A", rate: "5" });
    expect(screen.getByLabelText("Rate").getAttribute("aria-invalid")).toBe("true");
  });
  it("asks before leaving with changes", async () => {
    const router = show(<Form fields={fields} onSubmit={() => {}} />);
    fireEvent.change(screen.getByLabelText("Title", { exact: false }), { target: { value: "A" } });
    await act(async () => void router.navigate("/elsewhere"));
    expect(screen.getByText("Leave without saving?")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Stay on this page" }));
    expect(router.state.location.pathname).toBe("/");
  });
});

describe("tables", () => {
  const rows = [{ id: 1, name: "Beta" }, { id: 2, name: "Alpha" }];
  const load = vi.fn(async (params: Record<string, unknown>) => paged(rows, new URLSearchParams(params as Record<string, string>)));
  const table = <DataTable id="t" load={load} columns={[{ id: "name", label: "Name", sort: true, render: (r: { name: string }) => r.name }]} empty={{ title: "Nothing", text: "Make one." }} />;
  it("keeps sort and search in the address", async () => {
    const router = show(table, "/?sort=name");
    await screen.findByText("Alpha");
    expect(load).toHaveBeenLastCalledWith(expect.objectContaining({ sort: "name", page: 1, per_page: 25 }));
    fireEvent.click(screen.getByRole("button", { name: "Name" }));
    await waitFor(() => expect(router.state.location.search).toBe("?sort=-name"));
    fireEvent.change(screen.getByRole("searchbox"), { target: { value: "al" } });
    await waitFor(() => expect(router.state.location.search).toContain("q=al"));
  });
  it("says what to do when it is empty", async () => {
    vi.stubGlobal("fetch", mockFetch([["GET", "/api/v1/none", () => ok(paged([], new URLSearchParams()))]]));
    show(<DataTable id="n" load={() => api.get<Page<never>>("/api/v1/none")} columns={[]} empty={{ title: "Nothing", text: "Make one." }} />);
    expect(await screen.findByText("Make one.")).toBeTruthy();
  });
});

describe("rich text and charts", () => {
  it("never makes HTML from the text", () => {
    const { container } = render(<RichText value={"**b** <img src=x> [x](javascript:alert(1))"} />);
    expect(container.querySelector("img")).toBeNull();
    expect(container.querySelector("a")).toBeNull();
    expect(container.querySelector("strong")?.textContent).toBe("b");
  });
  it("shows the Markdown and the HTML that the old program stored", () => {
    const { container } = render(<RichText value={"# Head\n\n1. one\n   - inner\n2. two\\.\n\n> said\n\n| a | b |\n|---|---|\n| 1 | ~~2~~ |\n\n- [x] done"} />);
    expect(["h3", "ol ul li", "blockquote", "td del", "input:checked"].filter((q) => !container.querySelector(q))).toEqual([]);
    expect(container.textContent).toContain("two.");
    cleanup();
    const old = render(<RichText value={'<p onclick="x()">Hi <b>you</b></p><script>bad()</script><a href="javascript:x()">l</a>'} />).container;
    expect(old.querySelector("b")?.textContent).toBe("you");
    expect([old.querySelector("script"), old.querySelector("a"), old.querySelector("[onclick]")]).toEqual([null, null, null]);
    expect(old.textContent).not.toContain("bad");
  });
  it("uses a round scale", () => expect([niceMax(0), niceMax(7), niceMax(23)]).toEqual([1, 10, 25]));
});

describe("live updates", () => {
  it("gives each listener the events of its name and closes when nobody listens", () => {
    const sources: { onmessage?: (m: { data: string }) => void; close: () => void }[] = [];
    vi.stubGlobal("EventSource", class {
      onmessage?: (m: { data: string }) => void;
      close = vi.fn();
      constructor() {
        sources.push(this);
      }
    });
    closeLive();
    const seen = vi.fn();
    function Listen() {
      useLive("invoice.", seen);
      return null;
    }
    const view = render(<Listen />);
    for (const data of ['{"event":"invoice.paid","data":1}', '{"event":"quote.sent"}', "not json"]) sources[0]!.onmessage!({ data });
    expect(seen.mock.calls).toEqual([[{ event: "invoice.paid", data: 1 }]]);
    view.unmount();
    expect(sources[0]!.close).toHaveBeenCalled();
  });
});

describe("colours", () => {
  const css = readFileSync("src/kit/tokens.css", "utf8");
  const theme = (name: string) => Object.fromEntries([...css.split(`[data-theme="${name}"] {`)[1]!.split("}")[0]!.matchAll(/--([\w-]+): (#[0-9a-f]{6})/g)].map((m) => [m[1], m[2]]));
  const light = (hex: string) => {
    const [r, g, b] = [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255).map((c) => (c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4));
    return 0.2126 * r! + 0.7152 * g! + 0.0722 * b!;
  };
  const ratio = (a: string, b: string) => (Math.max(light(a), light(b)) + 0.05) / (Math.min(light(a), light(b)) + 0.05);
  const text = [["text", "bg"], ["text", "surface"], ["muted", "bg"], ["muted", "surface"], ["muted", "sunken"], ["accent", "surface"], ["accent", "bg"], ["on-accent", "accent"], ["on-danger", "danger"], ["good", "good-bg"], ["warn", "warn-bg"], ["bad", "bad-bg"], ["info", "info-bg"], ["rail-text", "rail"], ["rail-muted", "rail"], ["rail-text", "rail-active"]];
  it.each(["light", "dark"])("has WCAG AA contrast in %s", (name) => {
    const c = theme(name);
    for (const [front, back] of text) expect([front, back, ratio(c[front!]!, c[back!]!) >= 4.5]).toEqual([front, back, true]);
    for (const back of ["surface", "bg"]) expect(ratio(c["field-line"]!, c[back]!)).toBeGreaterThanOrEqual(3);
  });
});
