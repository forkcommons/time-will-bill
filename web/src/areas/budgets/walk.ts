// For `npm run walk` against a running program: the project behind the sample address /budgets/1.
// A project needs a client. In a new program without the clients area there is none yet; 400 then
// means the client is missing and the sample project cannot be made here.
export async function seed(post: (path: string, body: unknown) => Promise<{ status(): number }>) {
  const reply = await post("/api/v1/projects", {
    name: "Walk budget project",
    client_id: 1,
    billing_type: "hourly",
    hourly_rate: "80",
    budget_amount: "1000",
    estimated_hours: "40",
    budget_threshold_percent: 80,
  });
  if (![201, 400, 409].includes(reply.status())) {
    throw new Error(`budgets: seeding failed with ${reply.status()}`);
  }
}
