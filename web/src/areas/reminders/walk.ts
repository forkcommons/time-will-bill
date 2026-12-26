// For `npm run walk` against a running program: the policy behind /admin/reminder-policies/1/edit.
export async function seed(post: (path: string, body: unknown) => Promise<{ status(): number }>) {
  const created = await post("/api/v1/reminder-policies", {
    name: "Walk policy",
    is_default: true,
    levels: [{ days_offset: 0, template_name: "reminder", late_fee_type: "fixed", late_fee_value: "1", sort_order: 1, active: true }],
  });
  if (![201, 400, 409].includes(created.status())) throw new Error(`reminders: seeding failed with ${created.status()}`);
}
