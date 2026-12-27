// The prices page of the walk client.
import type { WalkOffice } from "../../app/walk-kit.ts";

export async function seed(o: WalkOffice) {
  o.sample("/prices/clients/1", o.ids.client);
}
