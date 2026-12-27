// The client pages of the walk client. Time approvals for clients and survey links have no door that makes them.
import type { WalkOffice } from "../../app/walk-kit.ts";

export async function seed(o: WalkOffice) {
  o.sample("/clients/1/portal-customization", o.ids.client);
  o.sample("/client-portal/projects/1/comments", o.ids.project);
  o.sample("/client-portal/invoices/1", o.ids.billSent);
}
