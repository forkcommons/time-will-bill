// A trip, a day rate and a claim.
import type { WalkOffice } from "../../app/walk-kit.ts";

export async function seed(o: WalkOffice) {
const today = new Date().toISOString().slice(0, 10);

  const trip = await o.make("the trip", "/api/v1/mileage", {
    trip_date: today,
    purpose: "Walk entry",
    start_location: "Office",
    end_location: "Client",
    distance_km: "10",
    rate_per_km: "0.30",
  }, "mileage", "id");
  const rate = await o.make("the day rate", "/api/v1/per-diem-rates", {
    country: "BE",
    city: "Brussels",
    full_day_rate: "50",
    half_day_rate: "25",
    effective_from: "2026-01-01",
  }, "rate", "id");
  const claim = await o.make("the claim", "/api/v1/per-diems", {
    trip_purpose: "Walk claim",
    start_date: today,
    end_date: today,
    country: "BE",
    city: "Brussels",
    full_days: 1,
  }, "per_diem", "id");
  o.sample("/mileage/1", trip);
  o.sample("/mileage/1/edit", trip);
  o.sample("/per-diem/1", claim);
  o.sample("/per-diem/1/edit", claim);
  o.sample("/per-diem/rates/1/edit", rate);
}
