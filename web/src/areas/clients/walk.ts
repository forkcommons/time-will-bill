// The contact, note, message and template of the walk client.
import type { WalkOffice } from "../../app/walk-kit.ts";

export async function seed(o: WalkOffice) {
  const client = o.ids.client;
  if (!client) return o.fail("contact, note and message: skipped (no client)");
  const contact = await o.make("the contact", `/api/v1/clients/${client}/contacts`, {
    first_name: "Walk",
    last_name: "Contact",
    role: "primary",
    is_primary: true,
  }, "contact", "id");
  await o.make("the note", `/api/v1/clients/${client}/notes`, { content: "Made by the walk.", is_important: true });
  await o.make("the message template", "/api/v1/communication-templates", {
    name: "Walk template",
    type: "email",
    direction: "outbound",
    subject: "Hello",
    content: "Made by the walk.",
  });
  await o.make("the message", `/api/v1/clients/${client}/messages`, { body: "Made by the walk." });
  o.sample("/clients/1", client);
  o.sample("/clients/1/edit", client);
  o.sample("/clients/1/messages", client);
  o.sample("/contacts/1", contact);
}
