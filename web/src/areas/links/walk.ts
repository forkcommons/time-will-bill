// One connection, set up without calling the service.
import type { WalkOffice } from "../../app/walk-kit.ts";

export async function seed(o: WalkOffice) {
  const id = await o.make("the connection", "/api/v1/integrations/quickbooks/manage", {
    action: "update_config",
    realm_id: "123456789",
    use_sandbox: true,
    sync_invoices: true,
    sync_expenses: true,
  }, "integration", "id");
  o.sample("/integrations/1", id);
}
