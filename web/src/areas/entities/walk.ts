// A legal entity with its account and number series, and the legal entity of the walk client.
import type { WalkOffice } from "../../app/walk-kit.ts";

export async function seed(o: WalkOffice) {
  const entity = await o.make("the legal entity", "/api/v1/legal-entities", {
    short_name: "Walk Legal Entity",
    legal_name: "Walk Legal Entity Ltd",
    country: "GB",
  }, "billing_entity", "id");
  if (!entity) return;
  const account = await o.make("the account", `/api/v1/legal-entities/${entity}/accounts`, {
    currency: "EUR",
    iban: "DE89370400440532013000",
    bank_name: "Walk Bank",
    details_text: "IBAN: {IBAN}",
  }, "payment_account", "id");
  const series = await o.make("the number series", `/api/v1/legal-entities/${entity}/series`, {
    client_id: o.ids.client2,
    number_format: "WALK-{SEQ}",
    printed_format: "{SEQ}",
    next_seq_0: 1,
  }, "series", "id");
  const theirs = o.ids.client2
    ? await o.make("the client legal entity", `/api/v1/clients/${o.ids.client2}/legal-entities`, {
        legal_name: "Walk Client Entity Ltd",
        country: "GB",
        vat_number: "GB000000000",
      }, "client_entity", "id")
    : null;
  o.sample("/legal-entities/1", entity);
  o.sample("/legal-entities/1/accounts/new", entity);
  o.sample("/legal-entities/1/accounts/1", entity, account);
  o.sample("/legal-entities/1/series/new", entity);
  o.sample("/legal-entities/1/series/1", entity, series);
  o.sample("/clients/1/legal-entities", o.ids.client2);
  o.sample("/clients/1/legal-entities/new", o.ids.client2);
  o.sample("/clients/1/legal-entities/1", o.ids.client2, theirs);
}
