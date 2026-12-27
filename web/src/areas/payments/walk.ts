// The payment of the office.
import type { WalkOffice } from "../../app/walk-kit.ts";

export async function seed(o: WalkOffice) {
  o.sample("/payments/1", o.ids.payment);
  o.sample("/payments/1/edit", o.ids.payment);
}
