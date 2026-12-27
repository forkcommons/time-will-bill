// One e-mail template.
import type { WalkOffice } from "../../app/walk-kit.ts";

export async function seed(o: WalkOffice) {
  const id = await o.make("the e-mail template", "/api/v1/email-templates", {
    name: "Walk Template",
    description: "Made by the walk.",
    html: "<p>Hello {{ invoice.client_name }}</p>",
    css: "p { color: #1b4d89; }",
    is_default: false,
  }, "email_template", "id");
  o.sample("/settings/email-templates/1", id);
  o.sample("/settings/email-templates/1/edit", id);
}
