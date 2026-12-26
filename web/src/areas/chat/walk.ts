// For `npm run walk` against a running program: the channel behind the sample address /chat/channels/1.
export async function seed(post: (path: string, body: unknown) => Promise<{ status(): number }>) {
  const created = await post("/api/chat/channels", { name: "Walk channel", description: "Made by the walk." });
  if (![201, 409].includes(created.status())) throw new Error(`chat: seeding failed with ${created.status()}`);
}
