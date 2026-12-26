// For `npm run walk` against a running program: the block behind the sample address
// /recurring-blocks/1/edit. A block needs a project; in a new program without one, 404 is allowed
// here and means the sample block cannot be made yet.
export async function seed(post: (path: string, body: unknown) => Promise<{ status(): number }>) {
  const reply = await post("/api/v1/recurring-blocks", {
    name: "Walk block",
    project_id: 1,
    weekdays: "mon",
    start_time_local: "09:00",
    end_time_local: "10:00",
  });
  if (![200, 400, 404].includes(reply.status())) {
    throw new Error(`timerules: seeding failed with ${reply.status()}`);
  }
}
