// Pieces that the screens of this area share.
import { Badge, Data, t, type Tone } from "../../kit";
import type { ApiTokenRow } from "./types/index.ts";

export const apiTokensApi = "/api/v1/api-tokens";

export const statuses = (): { value: string; label: string }[] => [
  { value: "active", label: t("Active") },
  { value: "expired", label: t("Expired") },
  { value: "inactive", label: t("Inactive") },
];

export function statusLabel(status: string) {
  return statuses().find((s) => s.value === status)?.label ?? status;
}

export function statusTone(status: string): Tone {
  if (status === "active") return "good";
  if (status === "expired") return "bad";
  return "neutral";
}

export function TokenStatus({ status }: { status: string }) {
  return <Badge tone={statusTone(status)}>{statusLabel(status)}</Badge>;
}

export function ScopeBadges({ token }: { token: ApiTokenRow }) {
  if (!token.scopes.length) return <span className="muted">{t("No scopes")}</span>;
  return (
    <span className="row">
      {token.scopes.map((scope) => (
        <Badge key={scope} tone="info"><Data>{scope}</Data></Badge>
      ))}
    </span>
  );
}
