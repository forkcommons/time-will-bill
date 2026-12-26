// For `npm run walk` against a running program: the template behind /recurring-invoices/1.
export async function seed(post: (path: string, body: unknown) => Promise<{ status(): number }>) {
  const client = await post("/api/v1/clients", { name: "Walk Client" });
  if (![201, 400, 409].includes(client.status())) throw new Error(`repeatbills: seeding the client failed with ${client.status()}`);
  const project = await post("/api/v1/projects", { name: "Walk retainer project", client_id: 1, billing_type: "hourly" });
  if (![201, 400, 409].includes(project.status())) throw new Error(`repeatbills: seeding the project failed with ${project.status()}`);
  const template = await post("/api/v1/recurring-invoices", {
    name: "Walk retainer",
    project_id: 1,
    client_id: 1,
    client_name: "Walk Client",
    frequency: "monthly",
    next_run_date: "2026-03-05",
  });
  if (![201, 409].includes(template.status())) throw new Error(`repeatbills: seeding failed with ${template.status()}`);
}
