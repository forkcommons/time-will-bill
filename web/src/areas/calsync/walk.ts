// For `npm run walk` against a running program: the connection behind /calendar/integrations/1.
export async function seed(post: (path: string, body: unknown) => Promise<{ status(): number }>) {
  const reply = await post("/api/v1/calendar-integrations/caldav", {
    server_url: "https://caldav.example.test/dav/",
    calendar_url: "https://caldav.example.test/dav/walk/Calendar/",
    calendar_name: "Walk calendar",
    username: "walk-user",
    password: "walk-password",
    auto_sync: false,
  });
  if (reply.status() !== 200) throw new Error(`calsync: seeding failed with ${reply.status()}`);
}
