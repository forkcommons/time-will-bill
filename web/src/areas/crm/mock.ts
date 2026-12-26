// The pretend program for this area: used by `npm run dev`, the walk and tests.
import { ok, problem, type MockRoute } from "../../../mock/handle.ts";
import type {
  Deal,
  DealActivity,
  DealForecast,
  EmailThread,
  Lead,
  LeadActivity,
  LeadSourceAnalytics,
  Pagination,
  QuoteChoices,
} from "./types/index.ts";

const now = "2026-03-04T10:00:00Z";

function pagedReply<T extends { id: number }>(all: T[], query: URLSearchParams, key: "leads" | "deals") {
  const page = Number(query.get("page")) || 1;
  const per_page = Math.min(Number(query.get("per_page")) || 25, 100);
  const total = all.length;
  const pages = per_page ? Math.ceil(total / per_page) : 0;
  const items = all.slice((page - 1) * per_page, page * per_page);
  const has_next = page < pages;
  const has_prev = page > 1;
  const pagination: Pagination = {
    page,
    per_page,
    total,
    pages,
    has_next,
    has_prev,
    next_page: has_next ? page + 1 : null,
    prev_page: has_prev ? page - 1 : null,
  };
  return { items, [key]: items, total, page, per_page, pagination };
}

function sortRows<T>(rows: T[], sort: string, fallback: (a: T, b: T) => number, fallbackKey: string): T[] {
  const key = (sort || fallbackKey).replace(/^-/, "") as keyof T;
  const direction = (sort || fallbackKey).startsWith("-") ? -1 : 1;
  return [...rows].sort((a, b) => {
    const left = a[key];
    const right = b[key];
    if (left === right) return 0;
    if (left === null || left === undefined) return 1;
    if (right === null || right === undefined) return -1;
    const result = left < right ? -1 : 1;
    return result * direction || fallback(a, b);
  });
}

function textOrNull(value: unknown): string | null {
  if (value === null || value === undefined) return null;
  const text = String(value).trim();
  return text === "" ? null : text;
}

function numberOrNull(value: unknown): number | null {
  if (value === null || value === undefined || value === "") return null;
  const n = Number(value);
  return Number.isFinite(n) ? n : null;
}

function tagsOf(value: unknown): string[] {
  if (Array.isArray(value)) return value.map((v) => String(v).trim()).filter((v) => v !== "");
  if (typeof value === "string") return value.split(",").map((v) => v.trim()).filter((v) => v !== "");
  return [];
}

function weighted(value: number | null, probability: number | null): number {
  if (!value) return 0;
  return Math.round(value * ((probability ?? 50) / 100) * 10000) / 10000;
}

export function mock(): MockRoute[] {
  const lead = (id: number, first: string, last: string, company: string, extra: Partial<Lead> = {}): Lead => ({
    id,
    first_name: first,
    last_name: last,
    full_name: `${first} ${last}`.trim(),
    display_name: company ? `${first} ${last} (${company})` : `${first} ${last}`.trim(),
    company_name: company || null,
    email: null,
    phone: null,
    title: null,
    source: null,
    status: "new",
    score: 0,
    estimated_value: null,
    currency_code: "EUR",
    converted_to_client_id: null,
    converted_to_deal_id: null,
    converted_at: null,
    converted_by: null,
    notes: null,
    tags: [],
    created_by: 1,
    owner_id: 1,
    owner_name: "Sam Example",
    created_at: now,
    updated_at: now,
    is_converted: false,
    is_lost: false,
    ...extra,
  });
  let leads: Lead[] = [
    lead(1, "Ada", "Lovelace", "Analytical Engines Ltd", {
      email: "ada@example.test",
      phone: "+1 555 0100",
      title: "CTO",
      source: "website",
      score: 70,
      estimated_value: 12500,
      notes: "Warm lead from the trade fair.",
      tags: ["vip", "warm"],
    }),
    lead(2, "Grace", "Hopper", "Navy Systems", {
      email: "grace@example.test",
      source: "referral",
      status: "qualified",
      score: 40,
      estimated_value: 8000,
    }),
    lead(3, "Alan", "Turing", "Bletchley Park", { source: "event", status: "lost", score: 20 }),
    lead(4, "Katherine", "Johnson", "Orbital", {
      email: "kj@example.test",
      status: "converted",
      converted_to_client_id: 1,
      converted_at: "2026-02-01T10:00:00Z",
      converted_by: 1,
      is_converted: true,
    }),
  ];
  let leadActivities: LeadActivity[] = [
    {
      id: 1,
      lead_id: 1,
      type: "call",
      subject: "Intro call",
      description: "Talked about the prices and the start date.",
      activity_date: "2026-03-03T10:00:00Z",
      due_date: null,
      status: "completed",
      created_by: 1,
      created_by_name: "Sam Example",
      created_at: now,
    },
    {
      id: 2,
      lead_id: 1,
      type: "score_change",
      subject: "Score changed from 40 to 70",
      description: "40 → 70",
      activity_date: "2026-03-02T09:00:00Z",
      due_date: null,
      status: "completed",
      created_by: 1,
      created_by_name: "Sam Example",
      created_at: now,
    },
  ];
  const deal = (id: number, name: string, extra: Partial<Deal> = {}): Deal => {
    const value = extra.value ?? null;
    const probability = extra.probability === undefined ? 50 : extra.probability;
    const status = extra.status ?? "open";
    return {
      id,
      client_id: 1,
      contact_id: null,
      lead_id: null,
      name,
      description: null,
      stage: "prospecting",
      value,
      currency_code: "EUR",
      probability,
      weighted_value: weighted(value, probability),
      expected_close_date: null,
      actual_close_date: null,
      status,
      loss_reason: null,
      related_quote_id: null,
      related_project_id: null,
      notes: null,
      created_by: 1,
      owner_id: 1,
      created_at: now,
      updated_at: now,
      closed_at: null,
      is_open: status === "open",
      is_won: status === "won",
      is_lost: status === "lost",
      client_name: "Example Client",
      contact_name: null,
      lead_name: null,
      owner_name: "Sam Example",
      ...extra,
    };
  };
  let deals: Deal[] = [
    deal(1, "Website rebuild", {
      contact_name: "Ada Lovelace",
      stage: "proposal",
      value: 15000,
      probability: 60,
      expected_close_date: "2026-04-15",
      description: "Rebuild the website with the new design.",
      notes: "Waiting for the signed quote.",
    }),
    deal(2, "Support retainer", {
      client_id: 2,
      client_name: "Northwind Traders",
      stage: "prospecting",
      value: 4800,
      probability: 30,
      expected_close_date: "2026-05-01",
    }),
    deal(3, "Migration project", {
      stage: "closed_won",
      status: "won",
      value: 9000,
      probability: 100,
      actual_close_date: "2026-02-20",
      closed_at: "2026-02-20T10:00:00Z",
    }),
    deal(4, "Old lost deal", {
      stage: "closed_lost",
      status: "lost",
      value: 3000,
      probability: 20,
      loss_reason: "Too expensive",
      actual_close_date: "2026-01-10",
      closed_at: "2026-01-10T10:00:00Z",
    }),
  ];
  let dealActivities: DealActivity[] = [
    {
      id: 1,
      deal_id: 1,
      type: "note",
      subject: "First call",
      description: "Discussed the scope and the dates.",
      activity_date: "2026-03-03T09:00:00Z",
      due_date: null,
      status: "completed",
      created_by: 1,
      created_by_name: "Sam Example",
      created_at: now,
    },
    {
      id: 2,
      deal_id: 1,
      type: "stage_change",
      subject: "Stage changed from qualification to proposal",
      description: "qualification → proposal",
      activity_date: "2026-03-02T09:00:00Z",
      due_date: null,
      status: "completed",
      created_by: 1,
      created_by_name: "Sam Example",
      created_at: now,
    },
  ];
  const leadThreads: EmailThread[] = [
    {
      id: 1,
      provider: "gmail",
      external_thread_id: "t-1",
      subject: "Question about the quote",
      snippet: "Thanks for the details. Can you send the dates?",
      participants: ["ada@example.test"],
      client_id: null,
      lead_id: 1,
      deal_id: null,
      last_message_at: "2026-03-02T12:00:00Z",
      message_count: 2,
    },
  ];
  const dealThreads: EmailThread[] = [
    {
      id: 2,
      provider: "outlook",
      external_thread_id: "t-2",
      subject: "Contract draft",
      snippet: "Please find the draft attached.",
      participants: ["ada@example.test", "sam@example.test"],
      client_id: null,
      lead_id: null,
      deal_id: 1,
      last_message_at: "2026-03-03T12:00:00Z",
      message_count: 3,
    },
  ];
  const quotes: QuoteChoices = { quotes: [{ id: 1, quote_number: "Q-2026-001", title: "Website rebuild quote" }] };

  const findLead = (id: string | undefined) => leads.find((l) => l.id === Number(id));
  const findDeal = (id: string | undefined) => deals.find((d) => d.id === Number(id));
  const leadMissing = () => problem(404, "Lead not found");
  const dealMissing = () => problem(404, "Deal not found");
  const refreshLeadName = (item: Lead) => {
    item.full_name = `${item.first_name} ${item.last_name}`.trim();
    item.display_name = item.company_name ? `${item.full_name} (${item.company_name})` : item.full_name;
    item.is_lost = item.status === "lost";
    item.is_converted = item.converted_to_client_id !== null || item.converted_to_deal_id !== null;
  };
  const stageActivity = (item: Deal, from: string, to: string): DealActivity => {
    const entry: DealActivity = {
      id: Math.max(0, ...dealActivities.map((a) => a.id)) + 1,
      deal_id: item.id,
      type: "stage_change",
      subject: `Stage changed from ${from} to ${to}`,
      description: `${from} → ${to}`,
      activity_date: new Date().toISOString().slice(0, 19) + "Z",
      due_date: null,
      status: "completed",
      created_by: 1,
      created_by_name: "Sam Example",
      created_at: now,
    };
    dealActivities = [...dealActivities, entry];
    return entry;
  };
  const moveDeal = (item: Deal, next: string) => {
    const old = item.stage;
    if (old === next) return;
    item.stage = next;
    if (next === "closed_won") {
      item.status = "won";
      item.closed_at = now;
      item.actual_close_date = "2026-03-04";
    } else if (next === "closed_lost") {
      item.status = "lost";
      item.closed_at = now;
      item.actual_close_date = "2026-03-04";
    } else if (item.status === "won" || item.status === "lost") {
      item.status = "open";
      item.closed_at = null;
      item.actual_close_date = null;
    }
    item.is_open = item.status === "open";
    item.is_won = item.status === "won";
    item.is_lost = item.status === "lost";
    item.updated_at = now;
    stageActivity(item, old, next);
  };

  return [
    // Leads
    ["GET", "/api/v1/leads", ({ query }) => {
      const status = query.get("status") ?? "";
      const source = (query.get("source") ?? "").trim();
      const q = (query.get("q") ?? "").trim().toLowerCase();
      let rows = leads.filter((l) => {
        if (status === "all") return true;
        if (status) return l.status === status;
        return l.status !== "converted" && l.status !== "lost";
      });
      if (source) rows = rows.filter((l) => (l.source ?? "") === source);
      if (q) {
        rows = rows.filter((l) =>
          [l.first_name, l.last_name, l.company_name ?? "", l.email ?? ""].some((text) => text.toLowerCase().includes(q)),
        );
      }
      rows = sortRows(rows, query.get("sort") ?? "", (a, b) => a.id - b.id, "-score");
      return ok(pagedReply(rows, query, "leads"));
    }],
    ["POST", "/api/v1/leads", ({ body }) => {
      const input = body as Record<string, unknown>;
      const fields: Record<string, string> = {};
      if (!textOrNull(input.first_name)) fields.first_name = "First name is required.";
      if (!textOrNull(input.last_name)) fields.last_name = "Last name is required.";
      if (Object.keys(fields).length) {
        return problem(400, Object.values(fields)[0]!, { code: "validation_error", fields });
      }
      const company = textOrNull(input.company_name);
      const item = lead(Math.max(0, ...leads.map((l) => l.id)) + 1, String(input.first_name).trim(), String(input.last_name).trim(), company ?? "", {
        company_name: company,
        email: textOrNull(input.email),
        phone: textOrNull(input.phone),
        title: textOrNull(input.title),
        source: textOrNull(input.source),
        status: String(input.status ?? "new"),
        score: numberOrNull(input.score) ?? 0,
        estimated_value: numberOrNull(input.estimated_value),
        currency_code: String(input.currency_code ?? "EUR"),
        notes: textOrNull(input.notes),
        tags: tagsOf(input.tags),
      });
      refreshLeadName(item);
      leads = [...leads, item];
      return ok({ message: "Lead created successfully", lead: item }, 201);
    }],
    ["GET", "/api/v1/leads/analytics/sources", () => {
      const groups = new Map<string, { count: number; total: number; score: number }>();
      for (const l of leads) {
        const source = l.source && l.source.trim() ? l.source : "unknown";
        const group = groups.get(source) ?? { count: 0, total: 0, score: 0 };
        group.count += 1;
        group.total += l.estimated_value ?? 0;
        group.score += l.score;
        groups.set(source, group);
      }
      const analytics: LeadSourceAnalytics = {
        sources: [...groups.entries()]
          .map(([source, g]) => ({
            source,
            count: g.count,
            estimated_value_total: g.total,
            average_score: g.count ? Math.round((g.score / g.count) * 100) / 100 : 0,
          }))
          .sort((a, b) => b.count - a.count || a.source.localeCompare(b.source)),
        total_leads: leads.length,
      };
      return ok(analytics);
    }],
    ["GET", "/api/v1/leads/:lead_id", ({ params }) => {
      const item = findLead(params.lead_id);
      return item ? ok({ lead: item }) : leadMissing();
    }],
    ["PUT", "/api/v1/leads/:lead_id", ({ params, body }) => {
      const item = findLead(params.lead_id);
      if (!item) return leadMissing();
      const input = body as Record<string, unknown>;
      if ("first_name" in input) item.first_name = String(input.first_name ?? "").trim();
      if ("last_name" in input) item.last_name = String(input.last_name ?? "").trim();
      if ("company_name" in input) item.company_name = textOrNull(input.company_name);
      if ("email" in input) item.email = textOrNull(input.email);
      if ("phone" in input) item.phone = textOrNull(input.phone);
      if ("title" in input) item.title = textOrNull(input.title);
      if ("source" in input) item.source = textOrNull(input.source);
      if ("status" in input) item.status = String(input.status ?? "new");
      if ("score" in input) item.score = numberOrNull(input.score) ?? 0;
      if ("estimated_value" in input) item.estimated_value = numberOrNull(input.estimated_value);
      if ("currency_code" in input) item.currency_code = String(input.currency_code ?? "EUR");
      if ("notes" in input) item.notes = textOrNull(input.notes);
      if ("tags" in input) item.tags = tagsOf(input.tags);
      item.updated_at = now;
      refreshLeadName(item);
      return ok({ message: "Lead updated successfully", lead: item });
    }],
    ["PATCH", "/api/v1/leads/:lead_id", ({ params, body }) => {
      const item = findLead(params.lead_id);
      if (!item) return leadMissing();
      const input = body as Record<string, unknown>;
      if ("status" in input) item.status = String(input.status ?? "new");
      if ("score" in input) item.score = numberOrNull(input.score) ?? 0;
      item.updated_at = now;
      refreshLeadName(item);
      return ok({ message: "Lead updated successfully", lead: item });
    }],
    ["DELETE", "/api/v1/leads/:lead_id", ({ params }) => {
      if (!findLead(params.lead_id)) return leadMissing();
      leads = leads.filter((l) => l.id !== Number(params.lead_id));
      return ok({ message: "Lead deleted successfully" });
    }],
    ["GET", "/api/v1/leads/:lead_id/activities", ({ params }) => {
      if (!findLead(params.lead_id)) return leadMissing();
      return ok({ activities: leadActivities.filter((a) => a.lead_id === Number(params.lead_id)) });
    }],
    ["POST", "/api/v1/leads/:lead_id/activities", ({ params, body }) => {
      if (!findLead(params.lead_id)) return leadMissing();
      const input = body as Record<string, unknown>;
      const entry: LeadActivity = {
        id: Math.max(0, ...leadActivities.map((a) => a.id)) + 1,
        lead_id: Number(params.lead_id),
        type: String(input.type ?? "note"),
        subject: textOrNull(input.subject),
        description: textOrNull(input.description),
        activity_date: String(input.activity_date ?? now),
        due_date: textOrNull(input.due_date),
        status: String(input.status ?? "completed"),
        created_by: 1,
        created_by_name: "Sam Example",
        created_at: now,
      };
      leadActivities = [entry, ...leadActivities];
      return ok({ message: "Activity created", activity: entry }, 201);
    }],
    ["GET", "/api/v1/leads/:lead_id/email-threads", ({ params }) => {
      if (!findLead(params.lead_id)) return leadMissing();
      return ok({ email_threads: leadThreads.filter((t) => t.lead_id === Number(params.lead_id)) });
    }],
    ["POST", "/api/v1/leads/:lead_id/convert-to-client", ({ params, body }) => {
      const item = findLead(params.lead_id);
      if (!item) return leadMissing();
      const input = body as Record<string, unknown>;
      const clientId = 1;
      item.status = "converted";
      item.converted_to_client_id = clientId;
      item.converted_at = now;
      item.converted_by = 1;
      refreshLeadName(item);
      return ok({
        message: "Lead converted to client",
        lead: item,
        client: { id: clientId, name: textOrNull(input.name) ?? item.company_name ?? item.full_name, email: item.email, status: "active" },
        contact: { id: 1, client_id: clientId, first_name: item.first_name, last_name: item.last_name, full_name: item.full_name, display_name: item.full_name },
      });
    }],
    ["POST", "/api/v1/leads/:lead_id/convert-to-deal", ({ params, body }) => {
      const item = findLead(params.lead_id);
      if (!item) return leadMissing();
      const input = body as Record<string, unknown>;
      const created = deal(Math.max(0, ...deals.map((d) => d.id)) + 1, textOrNull(input.name) ?? `Deal: ${item.display_name}`, {
        lead_id: item.id,
        lead_name: item.display_name,
        client_id: numberOrNull(input.client_id),
        client_name: null,
        stage: String(input.stage ?? "prospecting"),
        value: item.estimated_value,
        currency_code: item.currency_code,
        probability: numberOrNull(input.probability) ?? 50,
        weighted_value: weighted(item.estimated_value, numberOrNull(input.probability) ?? 50),
        expected_close_date: textOrNull(input.expected_close_date),
        description: textOrNull(input.description),
        notes: item.notes,
      });
      deals = [...deals, created];
      item.status = "converted";
      item.converted_to_deal_id = created.id;
      item.converted_at = now;
      item.converted_by = 1;
      refreshLeadName(item);
      return ok({ message: "Lead converted to deal", lead: item, deal: created });
    }],
    ["POST", "/api/v1/leads/:lead_id/mark-lost", ({ params }) => {
      const item = findLead(params.lead_id);
      if (!item) return leadMissing();
      item.status = "lost";
      item.updated_at = now;
      refreshLeadName(item);
      return ok({ message: "Lead marked as lost", lead: item });
    }],

    // Deals
    ["GET", "/api/v1/deals", ({ query }) => {
      const status = query.get("status");
      const stage = query.get("stage") ?? "";
      const q = (query.get("q") ?? "").trim().toLowerCase();
      let rows = deals.filter((d) => {
        if (status === null) return d.status === "open";
        if (status === "" || status === "all") return true;
        return d.status === status;
      });
      if (stage) rows = rows.filter((d) => d.stage === stage);
      if (q) {
        rows = rows.filter((d) => [d.name, d.description ?? "", d.notes ?? "", d.client_name ?? ""].some((text) => text.toLowerCase().includes(q)));
      }
      rows = sortRows(rows, query.get("sort") ?? "", (a, b) => a.id - b.id, "expected_close_date");
      return ok(pagedReply(rows, query, "deals"));
    }],
    ["POST", "/api/v1/deals", ({ body }) => {
      const input = body as Record<string, unknown>;
      const name = textOrNull(input.name);
      if (!name) {
        return problem(400, "Deal name is required.", { code: "validation_error", fields: { name: "Deal name is required." } });
      }
      const value = numberOrNull(input.value);
      const probability = numberOrNull(input.probability) ?? 50;
      const created = deal(Math.max(0, ...deals.map((d) => d.id)) + 1, name, {
        client_id: numberOrNull(input.client_id),
        client_name: null,
        stage: String(input.stage ?? "prospecting"),
        value,
        currency_code: String(input.currency_code ?? "EUR"),
        probability,
        weighted_value: weighted(value, probability),
        expected_close_date: textOrNull(input.expected_close_date),
        description: textOrNull(input.description),
        notes: textOrNull(input.notes),
        related_quote_id: numberOrNull(input.related_quote_id),
      });
      deals = [...deals, created];
      return ok({ message: "Deal created successfully", deal: created }, 201);
    }],
    ["GET", "/api/v1/deals/forecast", () => {
      const stages = ["prospecting", "qualification", "proposal", "negotiation"];
      const by_stage: DealForecast["by_stage"] = {};
      for (const stage of stages) by_stage[stage] = { count: 0, value: 0, weighted_value: 0 };
      let totalOpen = 0;
      let totalWeighted = 0;
      let count = 0;
      for (const d of deals.filter((x) => x.status === "open")) {
        count += 1;
        const value = d.value ?? 0;
        totalOpen += value;
        totalWeighted += d.weighted_value;
        const row = by_stage[d.stage];
        if (row) {
          row.count += 1;
          row.value += value;
          row.weighted_value += d.weighted_value;
        }
      }
      const forecast: DealForecast = {
        by_stage,
        total_open_value: totalOpen,
        total_weighted_value: totalWeighted,
        open_deal_count: count,
      };
      return ok({ forecast });
    }],
    ["GET", "/api/v1/deals/pipeline", () => {
      const recent = deals.filter((d) => d.is_open || (d.closed_at !== null && d.closed_at >= "2026-02-02T10:00:00Z"));
      return ok({ deals: recent });
    }],
    ["GET", "/api/v1/deals/:deal_id", ({ params }) => {
      const item = findDeal(params.deal_id);
      return item ? ok({ deal: item }) : dealMissing();
    }],
    ["PUT", "/api/v1/deals/:deal_id", ({ params, body }) => {
      const item = findDeal(params.deal_id);
      if (!item) return dealMissing();
      const input = body as Record<string, unknown>;
      if ("name" in input) item.name = String(input.name ?? "").trim();
      if ("description" in input) item.description = textOrNull(input.description);
      if ("notes" in input) item.notes = textOrNull(input.notes);
      if ("loss_reason" in input) item.loss_reason = textOrNull(input.loss_reason);
      if ("currency_code" in input) item.currency_code = String(input.currency_code ?? "EUR");
      if ("client_id" in input) item.client_id = numberOrNull(input.client_id);
      if ("contact_id" in input) item.contact_id = numberOrNull(input.contact_id);
      if ("related_quote_id" in input) item.related_quote_id = numberOrNull(input.related_quote_id);
      if ("probability" in input) item.probability = numberOrNull(input.probability);
      if ("value" in input) item.value = numberOrNull(input.value);
      if ("expected_close_date" in input) item.expected_close_date = textOrNull(input.expected_close_date);
      if ("actual_close_date" in input) item.actual_close_date = textOrNull(input.actual_close_date);
      if ("stage" in input && textOrNull(input.stage)) moveDeal(item, String(input.stage));
      item.weighted_value = weighted(item.value, item.probability);
      item.updated_at = now;
      return ok({ message: "Deal updated successfully", deal: item });
    }],
    ["PATCH", "/api/v1/deals/:deal_id", ({ params, body }) => {
      const item = findDeal(params.deal_id);
      if (!item) return dealMissing();
      const input = body as Record<string, unknown>;
      if ("stage" in input && textOrNull(input.stage)) moveDeal(item, String(input.stage));
      item.updated_at = now;
      return ok({ message: "Deal updated successfully", deal: item });
    }],
    ["DELETE", "/api/v1/deals/:deal_id", ({ params }) => {
      if (!findDeal(params.deal_id)) return dealMissing();
      deals = deals.filter((d) => d.id !== Number(params.deal_id));
      return ok({ message: "Deal deleted successfully" });
    }],
    ["GET", "/api/v1/deals/:deal_id/activities", ({ params }) => {
      if (!findDeal(params.deal_id)) return dealMissing();
      return ok({ activities: dealActivities.filter((a) => a.deal_id === Number(params.deal_id)) });
    }],
    ["POST", "/api/v1/deals/:deal_id/activities", ({ params, body }) => {
      if (!findDeal(params.deal_id)) return dealMissing();
      const input = body as Record<string, unknown>;
      const entry: DealActivity = {
        id: Math.max(0, ...dealActivities.map((a) => a.id)) + 1,
        deal_id: Number(params.deal_id),
        type: String(input.type ?? "note"),
        subject: textOrNull(input.subject),
        description: textOrNull(input.description),
        activity_date: String(input.activity_date ?? now),
        due_date: textOrNull(input.due_date),
        status: String(input.status ?? "completed"),
        created_by: 1,
        created_by_name: "Sam Example",
        created_at: now,
      };
      dealActivities = [entry, ...dealActivities];
      return ok({ message: "Activity created", activity: entry }, 201);
    }],
    ["PUT", "/api/v1/deals/:deal_id/stage", ({ params, body }) => {
      const item = findDeal(params.deal_id);
      if (!item) return dealMissing();
      const input = body as Record<string, unknown>;
      const stage = textOrNull(input.stage);
      if (!stage) {
        return problem(400, "stage must be one of: prospecting, qualification, proposal, negotiation, closed_won, closed_lost", {
          code: "validation_error",
          fields: { stage: "stage must be one of: prospecting, qualification, proposal, negotiation, closed_won, closed_lost" },
        });
      }
      if (stage === "closed_lost") item.loss_reason = textOrNull(input.loss_reason) ?? item.loss_reason;
      moveDeal(item, stage);
      return ok({ message: "Deal stage updated", deal: item });
    }],
    ["PATCH", "/api/v1/deals/:deal_id/stage", ({ params, body }) => {
      const item = findDeal(params.deal_id);
      if (!item) return dealMissing();
      const input = body as Record<string, unknown>;
      const stage = textOrNull(input.stage);
      if (!stage) return problem(400, "stage must be one of the pipeline stages", { code: "validation_error" });
      moveDeal(item, stage);
      return ok({ message: "Deal stage updated", deal: item });
    }],
    ["POST", "/api/v1/deals/:deal_id/close-won", ({ params, body }) => {
      const item = findDeal(params.deal_id);
      if (!item) return dealMissing();
      const input = body as Record<string, unknown>;
      item.status = "won";
      item.stage = "closed_won";
      item.is_open = false;
      item.is_won = true;
      item.is_lost = false;
      item.closed_at = now;
      item.actual_close_date = textOrNull(input.close_date) ?? "2026-03-04";
      item.updated_at = now;
      return ok({ message: "Deal closed as won", deal: item });
    }],
    ["POST", "/api/v1/deals/:deal_id/close-lost", ({ params, body }) => {
      const item = findDeal(params.deal_id);
      if (!item) return dealMissing();
      const input = body as Record<string, unknown>;
      item.status = "lost";
      item.stage = "closed_lost";
      item.is_open = false;
      item.is_won = false;
      item.is_lost = true;
      item.closed_at = now;
      item.loss_reason = textOrNull(input.loss_reason) ?? item.loss_reason;
      item.actual_close_date = textOrNull(input.close_date) ?? "2026-03-04";
      item.updated_at = now;
      return ok({ message: "Deal closed as lost", deal: item });
    }],
    ["GET", "/api/v1/deals/:deal_id/email-threads", ({ params }) => {
      if (!findDeal(params.deal_id)) return dealMissing();
      return ok({ email_threads: dealThreads.filter((t) => t.deal_id === Number(params.deal_id)) });
    }],
    ["GET", "/api/deals/:deal_id/contacts", ({ params }) => {
      const item = findDeal(params.deal_id);
      if (!item) return dealMissing();
      if (!item.client_id) return ok({ contacts: [] });
      return ok({
        contacts: [{ id: 1, client_id: item.client_id, first_name: "Ada", last_name: "Lovelace", full_name: "Ada Lovelace", display_name: "Ada Lovelace" }],
      });
    }],
    ["GET", "/api/v1/crm/options", () => ok(quotes)],
    ["GET", "/api/v1/settings/crm", () => ok({ ui_show_deals: true, ui_show_leads: true })],
    ["PUT", "/api/v1/settings/crm", ({ body }) => ok(body)],
  ];
}
