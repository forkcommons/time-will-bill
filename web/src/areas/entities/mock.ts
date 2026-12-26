// The pretend program for this area: used by `npm run dev`, the walk and tests.
import { ok, problem, paged, type MockRoute } from "../../../mock/handle.ts";
import type {
  AccountInputDto,
  AccountPage,
  AccountView,
  BillingEntity,
  ClientEntitiesReply,
  ClientEntityInputDto,
  ClientEntityPage,
  ClientEntityView,
  ClientNewPage,
  ClientRecord,
  EntityInput,
  EntityListItem,
  EntityRecord,
  NumberingContext,
  NumberingInput,
  Series,
  SeriesFormData,
  SeriesInput,
  SeriesPreview,
  TemplateOptions,
} from "./types/index.ts";

const NOW = "2026-03-04T10:00:00Z";
const TODAY = "2026-03-04";

export function mock(): MockRoute[] {
  const templates: TemplateOptions = {
    default_ref: "visual",
    default_label: "Visual layout",
    choices: [{ ref: "visual", label: "Visual layout" }],
  };

  const clients: ClientRecord[] = [
    { id: 1, name: "Example Client", email: "billing@example.test", address: "1 Example Street" },
    { id: 2, name: "Harbour Company", email: null, address: null },
  ];

  const makeEntity = (id: number, short: string, legal: string, country: string, status: string): BillingEntity => ({
    id,
    short_name: short,
    legal_name: legal,
    country,
    registration_number: id === 1 ? "HRB 12345" : null,
    vat_number: id === 1 ? "GB123456789" : null,
    address: id === 1 ? "Example Street 1, Berlin" : null,
    email: id === 1 ? "billing@example.test" : null,
    phone: null,
    website: null,
    logo_filename: null,
    pdf_template: null,
    number_format: null,
    number_counter: 0,
    default_vat_category: "O",
    default_tax_rate: 21,
    default_vat_exemption_code: null,
    default_vat_exemption_reason: null,
    default_terms: "Electronic version: valid without signature.",
    default_notes: null,
    status,
    created_at: NOW,
    updated_at: NOW,
  });
  let entities: BillingEntity[] = [
    makeEntity(1, "Acme Studio", "ACME STUDIO LTD", "GB", "active"),
    makeEntity(2, "Northwind Traders", "NORTHWIND TRADERS GMBH", "DE", "archived"),
  ];

  const makeAccount = (id: number, entity: number, currency: string, iban: string, bank: string): AccountView => ({
    id,
    billing_entity_id: entity,
    currency,
    iban,
    bank_name: bank,
    status: "active",
    details_text: "Account with institution: Example Bank AG\nSWIFT: EXAMDEFFXXX\nAccount (IBAN): {IBAN}",
    created_at: NOW,
    updated_at: NOW,
    label: `${bank} · ${currency} · ${iban.slice(0, 4)}…${iban.slice(-4)}`,
    iban_short: `${iban.slice(0, 4)}…${iban.slice(-4)}`,
    printed_text: `Account with institution: Example Bank AG\nSWIFT: EXAMDEFFXXX\nAccount (IBAN): ${iban}`,
    is_active: true,
    is_used: id === 1,
  });
  let accounts: AccountView[] = [
    makeAccount(1, 1, "EUR", "DE89370400440532013000", "Example Bank"),
    makeAccount(2, 1, "USD", "GB82WEST12345698765432", "Other Bank"),
  ];

  const makeSeries = (
    id: number,
    entity: number,
    client: number | null,
    clientEntity: number | null,
    format: string,
    printed: string,
    reset: boolean,
    _next: number,
    status = "active",
  ): Series => ({
    id,
    billing_entity_id: entity,
    client_id: client,
    client_entity_id: clientEntity,
    number_format: format,
    printed_format: printed,
    reset_yearly: reset,
    status,
    created_at: NOW,
    updated_at: NOW,
  });
  const seriesNext = new Map<number, number>([
    [1, 20],
    [2, 1],
    [3, 1],
  ]);
  const series: Series[] = [
    makeSeries(1, 1, 1, null, "CLIENTA-{SEQ}", "{SEQ}", false, 20),
    makeSeries(2, 1, 2, null, "HARBOUR-{SEQ}", "{NUMBER}", false, 1, "archived"),
    makeSeries(3, 1, null, null, "ACME-{YYYY}-{SEQ}", "{SEQ}", false, 1),
  ];

  const makeClientEntity = (id: number, client: number, name: string, country: string, vat: string, used = false): ClientEntityView => ({
    id,
    client_id: client,
    legal_name: name,
    registration_number: id === 1 ? "B12345678" : null,
    vat_number: vat,
    country,
    address: id === 1 ? "Calle Mayor 1, 28001 Madrid, Spain" : null,
    email: id === 1 ? "billing@example.test" : null,
    status: "active",
    created_at: NOW,
    updated_at: NOW,
    label: `${name} · ${country}`,
    is_active: true,
    is_used: used,
  });
  let clientEntities: ClientEntityView[] = [
    makeClientEntity(1, 1, "Example Holding S.L.", "ES", "ESB12345678"),
    makeClientEntity(2, 1, "Example Trading Ltd", "CY", ""),
  ];

  const clientName = (id: number | null) => clients.find((c) => c.id === id)?.name ?? "";

  const previewOf = (s: Series): SeriesPreview => {
    const next = seriesNext.get(s.id) ?? 1;
    const number = s.number_format.replace("{SEQ}", String(next)).replace("{YYYY}", "2026").replace("{YY}", "26").replace("{MM}", "11").replace("{DD}", "30");
    const printed = s.printed_format.replace("{SEQ}", String(next)).replace("{NUMBER}", number);
    return {
      series_id: s.id,
      series: s.client_id == null ? `Default series of ${entities.find((e) => e.id === s.billing_entity_id)?.short_name ?? ""}` : clientName(s.client_id),
      number,
      printed,
      seq: next,
      year: s.reset_yearly ? 2026 : null,
      year_starts: false,
      previous: null,
    };
  };

  const numberingOf = (entityId: number): NumberingContext => {
    const entity = entities.find((e) => e.id === entityId);
    const mine = series.filter((s) => s.billing_entity_id === entityId);
    const def = mine.find((s) => s.client_id == null && s.status === "active");
    const plainNext = def ? (seriesNext.get(def.id) ?? 1) : (entity?.number_counter ?? 0) + 1;
    return {
      default: def ? { series: def, next: previewOf(def), issued: false } : null,
      legacy_format: "",
      reset_years: [
        [2026, plainNext],
        [2027, 1],
      ],
      plain_next: plainNext,
      rows: mine
        .filter((s) => s.client_id != null)
        .map((s) => ({
          series: s,
          client: clientName(s.client_id),
          bill_to: s.client_entity_id ? (clientEntities.find((c) => c.id === s.client_entity_id)?.legal_name ?? "") : "",
          removed: false,
          used_for: s.status === "active" ? `All invoices to ${clientName(s.client_id)}` : "Archived: not picked; its numbers stay on their invoices",
          idle: s.status !== "active",
          next: seriesNext.get(s.id) ?? 1,
          last: null,
        })),
      client_entities_on: true,
      today: TODAY,
    };
  };

  const recordOf = (entityId: number): EntityRecord => {
    const entity = entities.find((e) => e.id === entityId)!;
    return {
      billing_entity: entity,
      accounts: accounts.filter((a) => a.billing_entity_id === entityId),
      numbering: numberingOf(entityId),
      is_used: entityId === 1,
      templates,
      warnings: [],
    };
  };

  const listItem = (e: BillingEntity): EntityListItem => ({
    id: e.id,
    short_name: e.short_name,
    legal_name: e.legal_name,
    country: e.country,
    status: e.status,
    logo_filename: e.logo_filename,
    account_count: accounts.filter((a) => a.billing_entity_id === e.id).length,
    is_used: e.id === 1,
  });

  const applyInput = (entity: BillingEntity, input: EntityInput) => {
    entity.short_name = input.short_name ?? entity.short_name;
    entity.legal_name = input.legal_name || entity.short_name;
    entity.country = input.country ? input.country.toUpperCase() : null;
    entity.registration_number = input.registration_number || null;
    entity.vat_number = input.vat_number || null;
    entity.address = input.address || null;
    entity.email = input.email || null;
    entity.phone = input.phone || null;
    entity.website = input.website || null;
    if (input.pdf_template !== undefined) entity.pdf_template = input.pdf_template || null;
    entity.default_vat_category = input.default_vat_category ? input.default_vat_category.toUpperCase() : null;
    entity.default_tax_rate = input.default_tax_rate == null || input.default_tax_rate === "" ? null : Number(String(input.default_tax_rate).replace(",", "."));
    entity.default_vat_exemption_code = input.default_vat_exemption_code || null;
    entity.default_vat_exemption_reason = input.default_vat_exemption_reason || null;
    entity.default_terms = input.default_terms || null;
    entity.updated_at = NOW;
  };

  const numberingError = (field: string, message: string, use: string | null = null) =>
    problem(400, "Some entries are not right. Please check them.", {
      code: "validation_error",
      fields: { [field]: use ? `${message} Use ${use}.` : message },
      numbering_errors: [{ field, message, use }],
      warnings: [],
    });

  const saveNumbering = (entity: BillingEntity, numbering: NumberingInput) => {
    if (!numbering.posted) return null;
    const format = (numbering.number_format ?? "").trim();
    const printed = (numbering.printed_format ?? "").trim() || "{NUMBER}";
    if (/\{[A-Z]*WEEK[A-Z]*\}/.test(format)) return numberingError("number_format", "Unknown token(s): {WEEK}");
    const reset = numbering.reset_yearly;
    if (reset && format.includes("{MM}"))
      return numberingError("number_format", "With Restart every year, {YYYY} is the year of the issue date, and {MM} is not allowed.");
    if (reset && !format.includes("{YYYY}") && !format.includes("{YY}"))
      return numberingError("reset_yearly", "Restart every year needs {YYYY} or {YY} in the number format.");
    let def = series.find((s) => s.billing_entity_id === entity.id && s.client_id == null && s.status === "active");
    if (!def) {
      if (!format) return null;
      def = makeSeries(Math.max(0, ...series.map((s) => s.id)) + 1, entity.id, null, null, format, printed, reset, 1);
      series.push(def);
      seriesNext.set(def.id, 1);
    } else {
      def.number_format = format;
      def.printed_format = printed;
      def.reset_yearly = reset;
    }
    const keys = reset ? Object.keys(numbering.next_seqs).filter((k) => k !== "0") : ["0"];
    for (const key of keys) {
      const value = numbering.next_seqs[key];
      if (value == null || value === "") continue;
    }
    const values = Object.values(numbering.next_seqs).filter((v) => v != null && v !== "");
    const next = values.length ? Number(values[0]) : 1;
    if (next >= 1) seriesNext.set(def.id, next);
    return null;
  };

  const accountInput = (id: number, entityId: number, input: AccountInputDto, existing?: AccountView): AccountView | ReturnType<typeof problem> => {
    const currency = (input.currency ?? "").trim().toUpperCase();
    const iban = (input.iban ?? "").trim().replace(/\s/g, "").toUpperCase();
    if (currency.length !== 3 || !iban) return problem(400, "Currency and IBAN are required", { code: "validation_error", fields: {} });
    if (accounts.some((a) => a.iban === iban && a.currency === currency && a.id !== existing?.id)) {
      return problem(400, "An account with this IBAN and currency already exists", { code: "validation_error", fields: {} });
    }
    const status = input.status === "archived" ? "archived" : "active";
    const bank = input.bank_name?.trim() || null;
    const details = input.details_text?.trim() || null;
    const account: AccountView = {
      id,
      billing_entity_id: entityId,
      currency,
      iban,
      bank_name: bank,
      status,
      details_text: details,
      created_at: existing?.created_at ?? NOW,
      updated_at: NOW,
      label: [bank ?? "", currency, `${iban.slice(0, 4)}…${iban.slice(-4)}`].filter(Boolean).join(" · "),
      iban_short: `${iban.slice(0, 4)}…${iban.slice(-4)}`,
      printed_text: (details ?? "").replace("{IBAN}", iban),
      is_active: status === "active",
      is_used: existing?.is_used ?? false,
    };
    return account;
  };

  const seriesFormData = (entity: BillingEntity, current: Series | null): SeriesFormData => {
    const options = {
      1: [{ id: 1, legal_name: "Example Holding S.L." }],
      2: [{ id: 0, legal_name: "Harbour Holdings Ltd" }],
    };
    return {
      entity: { id: entity.id, short_name: entity.short_name, legal_name: entity.legal_name },
      series: current,
      next_seq: current ? (seriesNext.get(current.id) ?? 1) : 1,
      preview: current && current.number_format ? previewOf(current) : null,
      clients: clients.map((c) => ({ id: c.id, name: c.name })),
      client_entities: {
        "1": options[1],
        "2": options[2],
      },
      client_entities_on: true,
      kept_bill_to: "",
    };
  };

  const clientEntitiesOf = (clientId: number) => clientEntities.filter((e) => e.client_id === clientId);
  const clientRecord = (id: number) => clients.find((c) => c.id === id);

  return [
    // --- our legal entities ---
    ["GET", "/api/v1/legal-entities/templates", () => ok(templates)],
    ["GET", "/api/v1/legal-entities", ({ query }) => {
      const items = entities.map(listItem);
      const found = paged(items, query);
      return ok({ ...found, billing_entities: found.items });
    }],
    ["GET", "/api/v1/legal-entities/:id", ({ params }) => {
      const entity = entities.find((e) => e.id === Number(params.id));
      return entity ? ok(recordOf(entity.id)) : problem(404, "Legal entity not found");
    }],
    ["POST", "/api/v1/legal-entities", ({ body }) => {
      const input = body as EntityInput;
      if (!input.short_name?.trim()) return problem(400, "Short name is required", { code: "validation_error", fields: { short_name: "Short name is required" } });
      const entity = makeEntity(Math.max(0, ...entities.map((e) => e.id)) + 1, input.short_name.trim(), input.short_name.trim(), "", "active");
      applyInput(entity, input);
      entities = [...entities, entity];
      if (input.number_format) {
        const s = makeSeries(Math.max(0, ...series.map((x) => x.id)) + 1, entity.id, null, null, input.number_format, "{NUMBER}", false, 1);
        series.push(s);
        seriesNext.set(s.id, 1);
      }
      return ok(recordOf(entity.id), 201);
    }],
    ["PUT", "/api/v1/legal-entities/:id", ({ params, body }) => {
      const entity = entities.find((e) => e.id === Number(params.id));
      if (!entity) return problem(404, "Legal entity not found");
      const input = body as EntityInput;
      if (input.numbering) {
        const error = saveNumbering(entity, input.numbering);
        if (error) return error;
      }
      applyInput(entity, input);
      return ok(recordOf(entity.id));
    }],
    ["POST", "/api/v1/legal-entities/:id/archive", ({ params }) => {
      const entity = entities.find((e) => e.id === Number(params.id));
      if (!entity) return problem(404, "Legal entity not found");
      entity.status = entity.status === "archived" ? "active" : "archived";
      return ok({ billing_entity: entity });
    }],
    ["DELETE", "/api/v1/legal-entities/:id", ({ params }) => {
      const entity = entities.find((e) => e.id === Number(params.id));
      if (!entity) return problem(404, "Legal entity not found");
      if (entity.id === 1) return problem(409, "Used on invoices, archive it instead", { code: "in_use" });
      entities = entities.filter((e) => e.id !== entity.id);
      return ok({ message: "Legal entity deleted" });
    }],
    ["POST", "/api/v1/legal-entities/:id/logo", ({ params }) => {
      const entity = entities.find((e) => e.id === Number(params.id));
      if (!entity) return problem(404, "Legal entity not found");
      entity.logo_filename = "logos/mock.png";
      return ok({ billing_entity: entity });
    }],
    ["DELETE", "/api/v1/legal-entities/:id/logo", ({ params }) => {
      const entity = entities.find((e) => e.id === Number(params.id));
      if (!entity) return problem(404, "Legal entity not found");
      entity.logo_filename = null;
      return ok({ billing_entity: entity });
    }],
    ["GET", "/api/v1/legal-entities/:id/preview-pdf", () => problem(409, "Create an invoice first: the Visual layout is previewed on a real invoice.", { code: "no_invoice" })],
    ["GET", "/api/v1/legal-entities/:entity_id/accounts", ({ params }) => {
      const entity = entities.find((e) => e.id === Number(params.entity_id));
      if (!entity) return problem(404, "Legal entity not found");
      return ok({
        accounts: accounts.filter((a) => a.billing_entity_id === entity.id),
        entity: { id: entity.id, short_name: entity.short_name, legal_name: entity.legal_name },
      });
    }],
    ["POST", "/api/v1/legal-entities/:entity_id/accounts", ({ params, body }) => {
      const entity = entities.find((e) => e.id === Number(params.entity_id));
      if (!entity) return problem(404, "Legal entity not found");
      const id = Math.max(0, ...accounts.map((a) => a.id)) + 1;
      const account = accountInput(id, entity.id, body as AccountInputDto);
      if ("status" in account && "body" in account) return account as ReturnType<typeof problem>;
      accounts = [...accounts, account as AccountView];
      return ok(
        { payment_account: account as AccountView, entity: { id: entity.id, short_name: entity.short_name, legal_name: entity.legal_name } },
        201,
      );
    }],
    ["GET", "/api/v1/legal-entities/:entity_id/accounts/:account_id", ({ params }): ReturnType<typeof ok> | ReturnType<typeof problem> => {
      const entity = entities.find((e) => e.id === Number(params.entity_id));
      const account = accounts.find((a) => a.id === Number(params.account_id) && a.billing_entity_id === Number(params.entity_id));
      if (!entity || !account) return problem(404, "Payment account not found");
      const page: AccountPage = {
        payment_account: account,
        entity: { id: entity.id, short_name: entity.short_name, legal_name: entity.legal_name },
      };
      return ok(page);
    }],
    ["PUT", "/api/v1/legal-entities/:entity_id/accounts/:account_id", ({ params, body }) => {
      const entity = entities.find((e) => e.id === Number(params.entity_id));
      const existing = accounts.find((a) => a.id === Number(params.account_id) && a.billing_entity_id === Number(params.entity_id));
      if (!entity || !existing) return problem(404, "Payment account not found");
      const saved = accountInput(existing.id, entity.id, body as AccountInputDto, existing);
      if ("status" in saved && "body" in saved) return saved as ReturnType<typeof problem>;
      accounts = accounts.map((a) => (a.id === existing.id ? (saved as AccountView) : a));
      return ok({ payment_account: saved as AccountView, entity: { id: entity.id, short_name: entity.short_name, legal_name: entity.legal_name } });
    }],
    ["POST", "/api/v1/legal-entities/:entity_id/accounts/:account_id/archive", ({ params }) => {
      const entity = entities.find((e) => e.id === Number(params.entity_id));
      const existing = accounts.find((a) => a.id === Number(params.account_id) && a.billing_entity_id === Number(params.entity_id));
      if (!entity || !existing) return problem(404, "Payment account not found");
      existing.status = existing.status === "archived" ? "active" : "archived";
      existing.is_active = existing.status === "active";
      return ok({ payment_account: existing, entity: { id: entity.id, short_name: entity.short_name, legal_name: entity.legal_name } });
    }],
    ["DELETE", "/api/v1/legal-entities/:entity_id/accounts/:account_id", ({ params }) => {
      const existing = accounts.find((a) => a.id === Number(params.account_id) && a.billing_entity_id === Number(params.entity_id));
      if (!existing) return problem(404, "Payment account not found");
      if (existing.is_used) return problem(409, "Used on an invoice, archive it instead", { code: "in_use" });
      accounts = accounts.filter((a) => a.id !== existing.id);
      return ok({ message: "Payment account deleted" });
    }],
    ["GET", "/api/v1/legal-entities/:entity_id/series/choices", ({ params }) => {
      const entity = entities.find((e) => e.id === Number(params.entity_id));
      return entity ? ok(seriesFormData(entity, null)) : problem(404, "Legal entity not found");
    }],
    ["GET", "/api/v1/legal-entities/:entity_id/series/:series_id", ({ params }) => {
      const entity = entities.find((e) => e.id === Number(params.entity_id));
      const s = series.find((x) => x.id === Number(params.series_id) && x.billing_entity_id === Number(params.entity_id));
      if (!entity || !s) return problem(404, "Series not found");
      if (s.client_id == null) return problem(400, "The default series is edited on the entity page");
      return ok(seriesFormData(entity, s));
    }],
    ["POST", "/api/v1/legal-entities/:entity_id/series", ({ params, body }) => {
      const entity = entities.find((e) => e.id === Number(params.entity_id));
      if (!entity) return problem(404, "Legal entity not found");
      const input = body as SeriesInput;
      if (input.client_id == null) return problem(400, "Choose a client", { code: "validation_error", fields: { client_id: "Choose a client" } });
      const format = input.number_format ?? "";
      if (!format) return numberingError("number_format", "Number format is required");
      if (!format.includes("{SEQ}")) return numberingError("number_format", "A series for a client needs {SEQ}");
      if (/\{[A-Z]*WEEK[A-Z]*\}/.test(format)) return numberingError("number_format", "Unknown token(s): {WEEK}");
      if ((input.next_seq_0 ?? 1) < 1) return numberingError("next_seq_0", "Next {SEQ} must be 1 or more");
      if (
        series.some(
          (s) =>
            s.billing_entity_id === entity.id &&
            s.client_id === input.client_id &&
            s.client_entity_id === (input.client_entity_id ?? null) &&
            s.status === "active",
        )
      ) {
        return numberingError("client_entity_id", "This client already has a series for this Bill to: edit that one");
      }
      const s = makeSeries(
        Math.max(0, ...series.map((x) => x.id)) + 1,
        entity.id,
        input.client_id,
        input.client_entity_id ?? null,
        format,
        input.printed_format || "{NUMBER}",
        false,
        input.next_seq_0 ?? 1,
        "active",
      );
      series.push(s);
      seriesNext.set(s.id, input.next_seq_0 ?? 1);
      return ok({ series: s, warnings: [] }, 201);
    }],
    ["PUT", "/api/v1/legal-entities/:entity_id/series/:series_id", ({ params, body }) => {
      const entity = entities.find((e) => e.id === Number(params.entity_id));
      const s = series.find((x) => x.id === Number(params.series_id) && x.billing_entity_id === Number(params.entity_id));
      if (!entity || !s) return problem(404, "Series not found");
      if (s.client_id == null) return problem(400, "The default series is edited on the entity page");
      const input = body as SeriesInput;
      if (input.client_id == null) return problem(400, "Choose a client", { code: "validation_error", fields: { client_id: "Choose a client" } });
      const format = input.number_format ?? "";
      if (!format.includes("{SEQ}")) return numberingError("number_format", "A series for a client needs {SEQ}");
      if (/\{[A-Z]*WEEK[A-Z]*\}/.test(format)) return numberingError("number_format", "Unknown token(s): {WEEK}");
      if (input.status === "active") {
        const clash = series.find(
          (o) =>
            o.id !== s.id &&
            o.billing_entity_id === entity.id &&
            o.client_id === input.client_id &&
            o.client_entity_id === (input.client_entity_id ?? null) &&
            o.status === "active",
        );
        if (clash) return numberingError("client_entity_id", s.status === "archived" ? "Archive the active series first" : "This client already has a series for this Bill to: edit that one");
      }
      s.client_id = input.client_id;
      s.client_entity_id = input.client_entity_id ?? null;
      s.number_format = format;
      s.printed_format = input.printed_format || "{NUMBER}";
      s.status = input.status === "archived" ? "archived" : "active";
      if ((input.next_seq_0 ?? 1) >= 1) seriesNext.set(s.id, input.next_seq_0 ?? 1);
      return ok({ series: s, warnings: [] });
    }],
    ["GET", "/api/v1/legal-entities/:entity_id/number-preview", () => ok({ series: false })],
    // --- client legal entities ---
    ["GET", "/api/v1/clients/:client_id/legal-entities", ({ params }) => {
      const client = clientRecord(Number(params.client_id));
      if (!client) return problem(404, "Client not found");
      const reply: ClientEntitiesReply = { client, can_edit: true, entities: clientEntitiesOf(client.id) };
      return ok(reply);
    }],
    ["GET", "/api/v1/clients/:client_id/legal-entities/new", ({ params }) => {
      const client = clientRecord(Number(params.client_id));
      if (!client) return problem(404, "Client not found");
      const reply: ClientNewPage = { client, can_edit: true };
      return ok(reply);
    }],
    ["GET", "/api/v1/clients/:client_id/legal-entities/:entity_id", ({ params }) => {
      const client = clientRecord(Number(params.client_id));
      const entity = clientEntities.find((e) => e.id === Number(params.entity_id) && e.client_id === Number(params.client_id));
      if (!client || !entity) return problem(404, "Legal entity not found");
      const page: ClientEntityPage = { client, can_edit: true, entity };
      return ok(page);
    }],
    ["POST", "/api/v1/clients/:client_id/legal-entities", ({ params, body }) => {
      const client = clientRecord(Number(params.client_id));
      if (!client) return problem(404, "Client not found");
      const input = body as ClientEntityInputDto;
      if (!input.legal_name?.trim()) return problem(400, "Legal name is required", { code: "validation_error", fields: { legal_name: "Legal name is required" } });
      const id = Math.max(0, ...clientEntities.map((e) => e.id)) + 1;
      const country = (input.country ?? "").trim().toUpperCase();
      const entity: ClientEntityView = {
        id,
        client_id: client.id,
        legal_name: input.legal_name.trim(),
        registration_number: input.registration_number || null,
        vat_number: input.vat_number || null,
        country: country || null,
        address: input.address || null,
        email: input.email || null,
        status: input.status === "archived" ? "archived" : "active",
        created_at: NOW,
        updated_at: NOW,
        label: [input.legal_name.trim(), country].filter(Boolean).join(" · "),
        is_active: input.status !== "archived",
        is_used: false,
      };
      clientEntities = [...clientEntities, entity];
      return ok({ client_entity: entity }, 201);
    }],
    ["PUT", "/api/v1/clients/:client_id/legal-entities/:entity_id", ({ params, body }) => {
      const entity = clientEntities.find((e) => e.id === Number(params.entity_id) && e.client_id === Number(params.client_id));
      if (!entity) return problem(404, "Legal entity not found");
      const input = body as ClientEntityInputDto;
      entity.legal_name = input.legal_name || entity.legal_name;
      entity.registration_number = input.registration_number || null;
      entity.vat_number = input.vat_number || null;
      entity.country = input.country ? input.country.trim().toUpperCase() : null;
      entity.address = input.address || null;
      entity.email = input.email || null;
      entity.status = input.status === "archived" ? "archived" : "active";
      entity.is_active = entity.status === "active";
      entity.label = [entity.legal_name, entity.country].filter(Boolean).join(" · ");
      return ok({ client_entity: entity });
    }],
    ["POST", "/api/v1/clients/:client_id/legal-entities/:entity_id/archive", ({ params }) => {
      const entity = clientEntities.find((e) => e.id === Number(params.entity_id) && e.client_id === Number(params.client_id));
      if (!entity) return problem(404, "Legal entity not found");
      entity.status = entity.status === "archived" ? "active" : "archived";
      entity.is_active = entity.status === "active";
      return ok({ client_entity: entity });
    }],
    ["DELETE", "/api/v1/clients/:client_id/legal-entities/:entity_id", ({ params }) => {
      const entity = clientEntities.find((e) => e.id === Number(params.entity_id) && e.client_id === Number(params.client_id));
      if (!entity) return problem(404, "Legal entity not found");
      if (entity.is_used) return problem(409, "Used on invoices, archive it instead", { code: "in_use" });
      clientEntities = clientEntities.filter((e) => e.id !== entity.id);
      return ok({ message: "Legal entity deleted" });
    }],
  ];
}
