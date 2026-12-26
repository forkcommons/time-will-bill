// For `npm run walk` against a running program: the event behind the sample address /calendar/1.
export async function seed(post: (path: string, body: unknown) => Promise<{ status(): number }>) {
  const reply = await post("/api/v1/calendar/events", {
    title: "Team meeting",
    description: "Made by the walk.",
    start_time: "2026-03-04T09:00:00Z",
    end_time: "2026-03-04T10:00:00Z",
    event_type: "meeting",
    location: "Room 2",
    reminder_minutes: 15,
  });
  if (![201, 400, 404].includes(reply.status())) throw new Error(`calendar: seeding failed with ${reply.status()}`);
}
