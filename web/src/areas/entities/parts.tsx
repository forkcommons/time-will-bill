// Pieces that the screens of this area share.
import { ApiError, Badge, Button, Data, Stack, t } from "../../kit";
import type { CheckItem } from "./types/index.ts";

export const legalEntitiesApi = "/api/v1/legal-entities";
export const clientEntitiesApi = (clientId: string | number) => `/api/v1/clients/${clientId}/legal-entities`;

export const VAT_CATEGORIES = ["S", "Z", "E", "AE", "K", "G", "O", "L", "M"];

export const statuses = (): { value: string; label: string }[] => [
  { value: "active", label: t("Active") },
  { value: "archived", label: t("Archived") },
];

export function StatusBadge({ status }: { status: string }) {
  return status === "archived" ? <Badge tone="neutral">{t("Archived")}</Badge> : <Badge tone="good">{t("Active")}</Badge>;
}

/** An IBAN shown in groups of four, as people read it. */
export function groupIban(iban: string) {
  return (iban.match(/.{1,4}/g) ?? []).join(" ");
}

export function invoiceRef(value: { number: string; client: string; date: string }) {
  return [value.number, value.client, value.date].filter(Boolean).join(" · ");
}

/** Errors and warnings of a numbering check, with the "Use N" buttons of the old screens. */
export function NumberingProblems({
  error,
  warnings,
  onUse,
}: {
  error: ApiError | null;
  warnings?: CheckItem[];
  onUse?: (field: string, number: string) => void;
}) {
  const data = error?.data as { numbering_errors?: CheckItem[]; warnings?: CheckItem[] } | null;
  const errors = data?.numbering_errors ?? [];
  const allWarnings = warnings ?? data?.warnings ?? [];
  if (!errors.length && !allWarnings.length) return null;
  return (
    <Stack gap="small">
      {errors.length > 0 && (
        <div role="alert" className="error-box">
          <span>
            {errors.map((item, index) => (
              <span key={`${item.field}-${index}`} style={{ display: "block" }}>
                <Data>{item.message}</Data>
                {item.use && onUse && (
                  <>
                    {" "}
                    <Button small onClick={() => onUse(item.field, item.use ?? "")}>
                      {t("Use {number}", { number: item.use })}
                    </Button>
                  </>
                )}
              </span>
            ))}
          </span>
        </div>
      )}
      {allWarnings.length > 0 && (
        <div role="status">
          {allWarnings.map((item, index) => (
            <p key={`${item.field}-${index}`} className="muted">
              <Data>{item.message}</Data>
            </p>
          ))}
        </div>
      )}
    </Stack>
  );
}

/** The tokens of a number format, with what each one puts in. */
export function NumberingHelp() {
  const rows: [string, string, string][] = [
    ["{SEQ}", t("The running number of the series: 1, 2, 3… Each series counts on its own; Next {SEQ} says where it goes on."), "20"],
    ["{YYYY}", t("The year of the month the invoice bills. With Restart every year: the year of the issue date (2027 in the example)."), "2026"],
    ["{YY}", t("The same year, two digits."), "26"],
    ["{MM}", t("The month the invoice bills."), "12"],
    ["{DD}", t("The day of the issue date."), "05"],
    ["{NUMBER}", t("Printed as only: the whole invoice number."), "ACME-2026-20"],
  ];
  return (
    <details>
      <summary>{t("Tokens in the formats")}</summary>
      <p className="muted">{t("Example: an invoice for December 2026, issued on 05/01/2027, the 20th invoice of its series.")}</p>
      <div className="table-wrap">
        <table className="cards">
          <thead>
            <tr>
              <th scope="col">{t("Token")}</th>
              <th scope="col">{t("What it puts in")}</th>
              <th scope="col">{t("Example")}</th>
            </tr>
          </thead>
          <tbody>
            {rows.map(([token, what, example]) => (
              <tr key={token}>
                <td data-label={t("Token")}><Data><code>{token}</code></Data></td>
                <td data-label={t("What it puts in")}>{what}</td>
                <td data-label={t("Example")}><Data><code>{example}</code></Data></td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      <p className="muted">{t("Number format ACME-{YYYY}-{SEQ} gives ACME-2026-20. Printed as {SEQ} gives 20; {NUMBER} gives ACME-2026-20.")}</p>
    </details>
  );
}
