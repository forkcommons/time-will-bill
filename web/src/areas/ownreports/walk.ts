// For `npm run walk` against a running program: the saved view behind the sample addresses.
export async function seed(post: (path: string, body: unknown) => Promise<{ status(): number }>) {
  const reply = await post("/api/v1/reports/builder/save", {
    name: "Walk report",
    scope: "private",
    config: {
      data_source: "time_entries",
      components: ["table", "summary"],
      filters: { start_date: "2026-03-01", end_date: "2026-03-04" },
    },
  });
  if (![200, 201].includes(reply.status())) {
    throw new Error(`ownreports: seeding failed with ${reply.status()}`);
  }
}
