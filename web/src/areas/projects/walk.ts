// For `npm run walk` against a running program: rows behind the sample addresses /projects/1 and the rest.
// A project needs a client. In a new program without the clients area there is none yet; 400 then means
// the client is missing and the sample project cannot be made here.
export async function seed(post: (path: string, body: unknown) => Promise<{ status(): number }>) {
  const project = await post("/api/v1/projects", { name: "Walk project", client_id: 1, billing_type: "hourly", hourly_rate: "80" });
  if (![201, 400, 409].includes(project.status())) throw new Error(`projects: seeding failed with ${project.status()}`);
  const template = await post("/api/v1/project-templates", {
    name: "Walk template",
    tasks: [{ name: "Plan", priority: "medium", estimated_hours: "2" }],
  });
  if (![201, 409].includes(template.status())) throw new Error(`projecttemplates: seeding failed with ${template.status()}`);
}
