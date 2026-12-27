// The repeat bill of the office.
import type { WalkOffice } from "../../app/walk-kit.ts";

export async function seed(o: WalkOffice) {
  o.sample("/recurring-invoices/1", o.ids.recurringInvoice);
  o.sample("/recurring-invoices/1/edit", o.ids.recurringInvoice);
}
