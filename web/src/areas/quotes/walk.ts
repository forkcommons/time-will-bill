// The quotes of the office.
import type { WalkOffice } from "../../app/walk-kit.ts";

export async function seed(o: WalkOffice) {
  o.sample("/quotes/1", o.ids.quote);
  o.sample("/quotes/1/edit", o.ids.quote);
  o.sample("/quotes/2/accept", o.ids.quoteSent);
  o.sample("/client-portal/quotes/2", o.ids.quoteSent);
}
