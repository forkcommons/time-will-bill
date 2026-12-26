// The pretend program for this area: used by `npm run dev`, the walk and tests.
import { ok, type MockRoute } from "../../../mock/handle.ts";
import type { Action, ContextPreview, ProviderPublic, SuggestionItem } from "./types/index.ts";

export function mock(): MockRoute[] {
  let settings: Record<string, unknown> = {
    ai_enabled: true,
    ai_provider: "ollama",
    ai_base_url: "http://127.0.0.1:11434",
    ai_model: "llama3.1",
    ai_api_key: "",
    ai_routing_strategy: "",
    ai_timeout_seconds: 30,
    ai_context_limit: 40,
    ai_system_prompt: "",
    allow_private_addresses: true,
  };
  const provider: ProviderPublic = {
    enabled: true,
    provider: "ollama",
    base_url: "http://127.0.0.1:11434",
    model: "llama3.1",
    api_key_set: false,
    timeout_seconds: 30,
    context_limit: 40,
    routing_strategy: null,
  };
  const context: ContextPreview = {
    summary: { recent_entry_count: 2, recent_total_hours: 3.5, open_task_count: 1 },
    active_timer: null,
    recent_entries: [
      {
        id: 1,
        project_id: 1,
        project_name: "Website rebuild",
        task_id: 1,
        task_name: "Review",
        start_time: "2026-03-03T09:00:00Z",
        end_time: "2026-03-03T11:30:00Z",
        duration_hours: 2.5,
        notes: "First pass through the annexes",
        tags: ["review"],
        billable: true,
        active: false,
      },
      {
        id: 2,
        project_id: 2,
        project_name: "Mobile app",
        task_id: null,
        task_name: null,
        start_time: "2026-03-02T13:00:00Z",
        end_time: "2026-03-02T14:00:00Z",
        duration_hours: 1,
        notes: "Kickoff call",
        tags: [],
        billable: true,
        active: false,
      },
    ],
    assigned_tasks: [
      {
        id: 1,
        name: "Review",
        project_id: 1,
        project_name: "Website rebuild",
        status: "in_progress",
        priority: "high",
        due_date: "2026-03-05",
        estimated_hours: 4,
      },
    ],
    projects: [
      {
        id: 1,
        name: "Website rebuild",
        client: "Example Client",
        status: "active",
        estimated_hours: 40,
        actual_hours: 12.5,
        budget_amount: 5000,
      },
      {
        id: 2,
        name: "Mobile app",
        client: "Example Client",
        status: "active",
        estimated_hours: 20,
        actual_hours: 1,
        budget_amount: 2400,
      },
    ],
  };
  const deterministic: SuggestionItem[] = [
    {
      project_id: 1,
      project_name: "Website rebuild",
      task_id: 1,
      task_name: "Review",
      notes: "First pass through the annexes and the schedule of works",
      tags: "review",
      billable: true,
      confidence: "high",
      source: "deterministic",
    },
    {
      project_id: 2,
      project_name: "Mobile app",
      task_id: null,
      task_name: null,
      notes: "",
      tags: "",
      billable: true,
      confidence: "medium",
      source: "deterministic",
    },
  ];
  const aiItem: SuggestionItem = {
    project_id: 2,
    project_name: "Mobile app",
    task_id: null,
    task_name: null,
    notes: "Draft the release notes",
    tags: "release",
    billable: true,
    confidence: "medium",
    source: "ai",
  };
  const timer = context.recent_entries[0]!;
  const resultFor = (action: Action) => {
    if (action.type === "summary") return { ok: true, type: "summary", summary: String(action.payload.text ?? "") };
    if (action.type === "create_time_entry") return { ok: true, type: "create_time_entry", entry: { ...timer, id: 99 } };
    return { ok: true, type: "start_timer", timer: { ...timer, id: 98, end_time: null, active: true, duration_hours: 0 } };
  };

  return [
    ["GET", "/api/ai/context-preview", () => ok({ ok: true, context, provider })],
    ["GET", "/api/v1/ai/context-preview", () => ok({ success: true, context, provider })],
    ["GET", "/api/v1/settings/ai", () => ok(settings)],
    ["PUT", "/api/v1/settings/ai", ({ body }) => {
      const input = (body ?? {}) as Record<string, unknown>;
      const next = { ...settings, ...input };
      next.ai_api_key = settings.ai_api_key;
      settings = next;
      return ok(settings);
    }],
    ["POST", "/api/ai/test", () => ok({ ok: true, reply: "Connected.", provider })],
    ["POST", "/api/ai/chat", () =>
      ok({
        ok: true,
        reply: "Here is a suggested next step. Check the action before you confirm it.",
        actions: [
          {
            type: "start_timer",
            label: "Start timer on Website rebuild",
            payload: { project_id: 1, task_id: 1, notes: "Continue the annex review" },
          },
        ],
        context_preview: context,
        provider,
      }),
    ],
    ["POST", "/api/v1/ai/chat", () =>
      ok({
        success: true,
        reply: "Here is a suggested next step.",
        actions: [],
        context_preview: context,
        provider,
      }),
    ],
    ["POST", "/api/ai/actions/confirm", ({ body }) => {
      const action = ((body as { action?: Action } | null)?.action ?? { type: "summary", payload: {} }) as Action;
      return ok(resultFor(action));
    }],
    ["POST", "/api/v1/ai/actions/confirm", ({ body }) => {
      const action = ((body as { action?: Action } | null)?.action ?? { type: "summary", payload: {} }) as Action;
      return ok({ success: true, ...resultFor(action) });
    }],
    ["GET", "/api/ai/suggest", ({ query }) => {
      const q = (query.get("q") ?? "").trim().toLowerCase();
      const rich = ["1", "true", "yes", "on"].includes((query.get("rich") ?? "").toLowerCase());
      let items = rich ? [...deterministic, aiItem] : deterministic;
      if (q) {
        items = items.filter(
          (item) =>
            (item.project_name ?? "").toLowerCase().includes(q) || item.notes.toLowerCase().includes(q),
        );
      }
      return ok({ ok: true, suggestions: items });
    }],
    ["GET", "/api/timer/notes-suggestions", () =>
      ok({ ok: true, suggestions: ["First pass through the annexes", "Draft the annex", "Review the schedule"] }),
    ],
    ["GET", "/api/v1/timer/notes-suggestions", () =>
      ok({ ok: true, suggestions: ["First pass through the annexes", "Draft the annex", "Review the schedule"] }),
    ],
    ["GET", "/api/v1/timer/projects", () =>
      ok({ projects: [{ id: 1, name: "Website rebuild" }, { id: 2, name: "Mobile app" }] }),
    ],
    ["POST", "/api/v1/ai/read-receipt", () =>
      ok({
        success: true,
        source: "ai",
        receipt_data: {
          vendor: "Example Shop",
          date: "2026-03-02",
          total: 42.5,
          tax: 8.5,
          subtotal: 34,
          items: [
            { description: "Bread", amount: 3.5 },
            { description: "Cheese", amount: 8 },
          ],
          currency: "EUR",
          raw_text: "Example Shop\nBread 3.50\nCheese 8.00\nTOTAL 42.50",
        },
        suggestions: {
          vendor: "Example Shop",
          title: "Receipt from Example Shop",
          amount: 42.5,
          tax_amount: 8.5,
          expense_date: "2026-03-02",
          currency_code: "EUR",
        },
      }),
    ],
    ["GET", "/api/v1/expenses/choices", () =>
      ok({
        categories: ["Travel", "Office supplies"],
        payment_methods: ["card", "cash"],
        statuses: [],
        projects: [{ id: 1, name: "Website rebuild", client_id: 1, client_name: "Example Client", billable: true }],
        clients: [{ id: 1, name: "Example Client" }],
        users: [],
      }),
    ],
    ["POST", "/api/v1/expenses", () => ok({ message: "Expense created successfully", expense: { id: 1 } }, 201)],
  ];
}
