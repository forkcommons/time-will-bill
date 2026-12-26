// For `npm run walk` against a running program: the rows behind the sample addresses
// /mileage/1, /per-diem/1 and /per-diem/rates/1/edit.
export async function seed(post: (path: string, body: unknown) => Promise<{ status(): number }>) {
  const today = new Date().toISOString().slice(0, 10);
  const entry = await post("/api/v1/mileage", {
    trip_date: today,
    purpose: "Walk entry",
    start_location: "Office",
    end_location: "Client",
    distance_km: "10",
    rate_per_km: "0.30",
  });
  if (entry.status() !== 201) throw new Error(`mileage: seeding failed with ${entry.status()}`);
  const rate = await post("/api/v1/per-diem-rates", {
    country: "BE",
    city: "Brussels",
    full_day_rate: "50",
    half_day_rate: "25",
    effective_from: "2026-01-01",
  });
  if (![201, 400, 409].includes(rate.status())) throw new Error(`mileage: seeding the rate failed with ${rate.status()}`);
  const claim = await post("/api/v1/per-diems", {
    trip_purpose: "Walk claim",
    start_date: today,
    end_date: today,
    country: "BE",
    city: "Brussels",
    full_days: 1,
  });
  if (![201, 400, 409].includes(claim.status())) throw new Error(`mileage: seeding the claim failed with ${claim.status()}`);
}
