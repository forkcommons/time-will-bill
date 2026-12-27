// One lead and one deal with a note each.
import type { WalkOffice } from "../../app/walk-kit.ts";

export async function seed(o: WalkOffice) {
  const lead = await o.make("the lead", "/api/v1/leads", {
    first_name: "Walk",
    last_name: "Lead",
    company_name: "Walk Co",
    email: "walk-lead@example.test",
    source: "website",
    estimated_value: "1000",
    notes: "Made by the walk.",
  }, "lead", "id");
  if (lead) await o.make("the lead note", `/api/v1/leads/${lead}/activities`, { type: "note", subject: "Made by the walk.", status: "completed" });
  const deal = await o.make("the deal", "/api/v1/deals", {
    name: "Walk Deal",
    description: "Made by the walk.",
    stage: "prospecting",
    value: "2500",
    probability: 50,
    expected_close_date: "2026-04-15",
    ...(o.ids.client ? { client_id: o.ids.client } : {}),
  }, "deal", "id");
  if (deal) await o.make("the deal note", `/api/v1/deals/${deal}/activities`, { type: "note", subject: "Made by the walk.", status: "completed" });
  o.sample("/leads/1", lead);
  o.sample("/leads/1/edit", lead);
  o.sample("/deals/1", deal);
  o.sample("/deals/1/edit", deal);
}
