// The bills of the office.
import type { WalkOffice } from "../../app/walk-kit.ts";

export async function seed(o: WalkOffice) {
  o.sample("/invoices/1", o.ids.billSent);
  o.sample("/invoices/1/pay", o.ids.billSent);
  o.sample("/invoices/1/step-1", o.ids.bill);
}
