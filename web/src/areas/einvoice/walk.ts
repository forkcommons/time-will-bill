// The e-invoice page of the sent bill.
import type { WalkOffice } from "../../app/walk-kit.ts";

export async function seed(o: WalkOffice) {
  o.sample("/einvoice/invoice/1", o.ids.billSent);
}
