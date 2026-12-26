// For `npm run walk` against a running program: the client and contact behind the sample addresses.
export async function seed(post: (path: string, body: unknown) => Promise<{ status(): number }>) {
  const client = await post("/api/v1/clients", {
    name: "Walk Client",
    email: "walk@example.test",
    billable: true,
    prepaid_reset_day: 1,
  });
  if (![201, 400].includes(client.status())) throw new Error(`clients: seeding failed with ${client.status()}`);
  const contact = await post("/api/v1/clients/1/contacts", {
    first_name: "Walk",
    last_name: "Contact",
    role: "primary",
    is_primary: true,
  });
  if (![201, 400].includes(contact.status())) throw new Error(`clients: contact seeding failed with ${contact.status()}`);
  const note = await post("/api/v1/clients/1/notes", { content: "Made by the walk.", is_important: true });
  if (![201, 400].includes(note.status())) throw new Error(`clients: note seeding failed with ${note.status()}`);
  const template = await post("/api/v1/communication-templates", {
    name: "Walk template",
    type: "email",
    direction: "outbound",
    subject: "Hello",
    content: "Made by the walk.",
  });
  if (![201, 400].includes(template.status())) throw new Error(`clients: template seeding failed with ${template.status()}`);
  const message = await post("/api/v1/clients/1/messages", { body: "Made by the walk." });
  if (![201, 400].includes(message.status())) throw new Error(`clients: message seeding failed with ${message.status()}`);
}
