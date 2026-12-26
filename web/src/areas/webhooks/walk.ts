// For `npm run walk` against a running program: the webhook behind the sample address /admin/webhooks/1.
export async function seed(post: (path: string, body: unknown) => Promise<{ status(): number }>) {
  const reply = await post("/api/v1/webhooks", {
    name: "Walk webhook",
    description: "Made by the walk.",
    url: "https://example.test/hook",
    events: ["project.created"],
    max_retries: 1,
    retry_delay_seconds: 10,
    timeout_seconds: 5,
  });
  if (reply.status() !== 201) throw new Error(`webhooks: seeding failed with ${reply.status()}`);
}
