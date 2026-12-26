// For `npm run walk` against a running program: the approval behind the sample address /approvals/1.
// The time area makes the time entry; this area asks for its approval.
export async function seed(
  post: (path: string, body: unknown) => Promise<{ status(): number; json(): Promise<unknown> }>,
) {
  const entry = await post("/api/v1/time-entries", {
    work_date: "2026-03-04",
    start_time: "2026-03-04T09:00:00Z",
    end_time: "2026-03-04T10:00:00Z",
    notes: "Made by the walk.",
  });
  if (![200, 201].includes(entry.status())) {
    throw new Error(`approvals: seeding a time entry failed with ${entry.status()}`);
  }
  const reply = (await entry.json()) as { time_entry?: { id?: number }; id?: number };
  const entryId = reply.time_entry?.id ?? reply.id;
  if (!entryId) throw new Error("approvals: the time entry reply has no id");
  const asked = await post(`/api/v1/time-entries/${entryId}/request-approval`, {
    comment: "Made by the walk.",
  });
  if (![200, 201].includes(asked.status())) {
    throw new Error(`approvals: seeding an approval failed with ${asked.status()}`);
  }
}
