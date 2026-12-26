// The pretend program for this area: used by `npm run dev`, the walk and tests.
import { ok, problem, type MockRoute } from "../../../mock/handle.ts";
import type { Mapping } from "./types/index.ts";

const now = "2026-03-04T10:00:00Z";

function resolveEmail(initial: string, emailAddress: string | null, emailPattern: string | null, domain: string | null): string | null {
  const clean = (v: string | null) => (v && v.trim() ? v.trim() : null);
  const address = clean(emailAddress);
  if (address) return address;
  if (!initial) return null;
  const pattern = clean(emailPattern);
  if (pattern) return pattern.replaceAll("{value}", initial);
  const host = clean(domain);
  if (host) return `${initial}@${host}`;
  return null;
}

function textOrNull(value: unknown): string | null {
  if (value === null || value === undefined) return null;
  const text = String(value).trim();
  return text === "" ? null : text;
}

export function mock(): MockRoute[] {
  const make = (id: number, initial: string, extra: Partial<Mapping> = {}): Mapping => {
    const email_address = extra.email_address ?? null;
    const email_pattern = extra.email_pattern ?? null;
    const domain = extra.domain ?? null;
    return {
      id,
      salesman_initial: initial,
      email_address,
      email_pattern,
      domain,
      is_active: extra.is_active ?? true,
      notes: extra.notes ?? null,
      resolved_email: resolveEmail(initial, email_address, email_pattern, domain),
      created_at: now,
      updated_at: now,
    };
  };
  let mappings: Mapping[] = [
    make(1, "MM", { email_pattern: "{value}@example.test", notes: "Main salesman" }),
    make(2, "PB", { email_address: "pb@example.test" }),
    make(3, "ZI", { domain: "example.test", is_active: false }),
  ];
  const find = (id: string | undefined) => mappings.find((m) => m.id === Number(id));

  return [
    ["GET", "/api/salesman-email-mappings", () => ok({ success: true, mappings: [...mappings].sort((a, b) => a.salesman_initial.localeCompare(b.salesman_initial)) })],
    ["POST", "/api/salesman-email-mappings", ({ body }) => {
      const input = body as Record<string, unknown>;
      const initial = String(input.salesman_initial ?? "").trim().toUpperCase();
      if (!initial) {
        const message = "Salesman initial is required";
        return problem(400, message, { code: "validation_error", fields: { salesman_initial: message } });
      }
      if (mappings.some((m) => m.salesman_initial === initial)) {
        const message = "Mapping for this initial already exists";
        return problem(400, message, { code: "validation_error", fields: { salesman_initial: message } });
      }
      const mapping = make(
        Math.max(0, ...mappings.map((m) => m.id)) + 1,
        initial,
        {
          email_address: textOrNull(input.email_address),
          email_pattern: textOrNull(input.email_pattern),
          domain: textOrNull(input.domain),
          notes: textOrNull(input.notes),
          is_active: input.is_active === undefined ? true : Boolean(input.is_active),
        },
      );
      mappings = [...mappings, mapping];
      return ok({ success: true, message: "Mapping created successfully", mapping });
    }],
    ["PUT", "/api/salesman-email-mappings/:mapping_id", ({ params, body }) => {
      const mapping = find(params.mapping_id);
      if (!mapping) return problem(404, "Mapping not found");
      const input = body as Record<string, unknown>;
      if ("email_address" in input) mapping.email_address = textOrNull(input.email_address);
      if ("email_pattern" in input) mapping.email_pattern = textOrNull(input.email_pattern);
      if ("domain" in input) mapping.domain = textOrNull(input.domain);
      if ("notes" in input) mapping.notes = textOrNull(input.notes);
      if ("is_active" in input) mapping.is_active = Boolean(input.is_active);
      mapping.resolved_email = resolveEmail(mapping.salesman_initial, mapping.email_address, mapping.email_pattern, mapping.domain);
      mapping.updated_at = now;
      return ok({ success: true, message: "Mapping updated successfully", mapping });
    }],
    ["DELETE", "/api/salesman-email-mappings/:mapping_id", ({ params }) => {
      if (!find(params.mapping_id)) return problem(404, "Mapping not found");
      mappings = mappings.filter((m) => m.id !== Number(params.mapping_id));
      return ok({ success: true, message: "Mapping deleted successfully" });
    }],
    ["POST", "/api/salesman-reports/preview-email", ({ body }) => {
      const input = body as Record<string, unknown>;
      const initial = String(input.salesman_initial ?? "").trim().toUpperCase();
      if (!initial) {
        const message = "Salesman initial is required";
        return problem(400, message, { code: "validation_error", fields: { salesman_initial: message } });
      }
      const mapping = mappings.find((m) => m.salesman_initial === initial);
      const email = mapping
        ? mapping.resolved_email
        : resolveEmail(initial, null, textOrNull(input.email_pattern), textOrNull(input.domain));
      return ok({ success: true, email, salesman_initial: initial });
    }],
  ];
}
