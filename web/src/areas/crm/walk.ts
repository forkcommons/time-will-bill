// For `npm run walk` against a running program: the lead and deal behind the sample addresses.
export async function seed(post: (path: string, body: unknown) => Promise<{ status(): number }>) {
  const lead = await post("/api/v1/leads", {
    first_name: "Walk",
    last_name: "Lead",
    company_name: "Walk Co",
    email: "walk-lead@example.test",
    source: "website",
    estimated_value: "1000",
    notes: "Made by the walk.",
  });
  if (![201, 400].includes(lead.status())) throw new Error(`crm: lead seeding failed with ${lead.status()}`);
  const leadActivity = await post("/api/v1/leads/1/activities", {
    type: "note",
    subject: "Made by the walk.",
    status: "completed",
  });
  if (![201, 400, 404].includes(leadActivity.status())) {
    throw new Error(`crm: lead activity seeding failed with ${leadActivity.status()}`);
  }
  const deal = await post("/api/v1/deals", {
    name: "Walk Deal",
    description: "Made by the walk.",
    stage: "prospecting",
    value: "2500",
    probability: 50,
    expected_close_date: "2026-04-15",
  });
  if (![201, 400].includes(deal.status())) throw new Error(`crm: deal seeding failed with ${deal.status()}`);
  const dealActivity = await post("/api/v1/deals/1/activities", {
    type: "note",
    subject: "Made by the walk.",
    status: "completed",
  });
  if (![201, 400, 404].includes(dealActivity.status())) {
    throw new Error(`crm: deal activity seeding failed with ${dealActivity.status()}`);
  }
}
