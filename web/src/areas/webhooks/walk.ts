// One webhook.
import type { WalkOffice } from "../../app/walk-kit.ts";

export async function seed(o: WalkOffice) {
  const id = await o.make("the webhook", "/api/v1/webhooks", {
    name: "Walk webhook",
    description: "Made by the walk.",
    url: "https://example.test/hook",
    events: ["project.created"],
    max_retries: 1,
    retry_delay_seconds: 10,
    timeout_seconds: 5,
  }, "webhook", "id");
  o.sample("/admin/webhooks/1", id);
  o.sample("/admin/webhooks/1/edit", id);
}
