// Pieces that the screens of this area share.
import { Badge, Data, t, type Tone } from "../../kit";
import type { Webhook, WebhookDelivery } from "./types/index.ts";

export const webhooksApi = "/api/v1/webhooks";

export function shortUrl(url: string) {
  return url.length > 50 ? `${url.slice(0, 50)}…` : url;
}

export function shortError(text: string) {
  return text.length > 50 ? `${text.slice(0, 50)}…` : text;
}

export const httpMethods = ["POST", "PUT", "PATCH"];

export function MethodBadge({ method }: { method: string }) {
  return <Badge tone="info"><Data>{method}</Data></Badge>;
}

export function WebhookStatus({ hook }: { hook: Pick<Webhook, "is_active"> }) {
  return (
    <Badge tone={hook.is_active ? "good" : "neutral"}>
      {hook.is_active ? t("Active") : t("Inactive")}
    </Badge>
  );
}

export const deliveryStatuses = (): { value: string; label: string }[] => [
  { value: "pending", label: t("Pending") },
  { value: "success", label: t("Success") },
  { value: "failed", label: t("Failed") },
  { value: "retrying", label: t("Retrying") },
];

export function deliveryLabel(status: string) {
  return deliveryStatuses().find((s) => s.value === status)?.label ?? status;
}

export function deliveryTone(status: string): Tone {
  if (status === "success") return "good";
  if (status === "failed") return "bad";
  if (status === "retrying") return "warn";
  return "neutral";
}

export function DeliveryStatus({ delivery }: { delivery: Pick<WebhookDelivery, "status"> }) {
  return <Badge tone={deliveryTone(delivery.status)}>{deliveryLabel(delivery.status)}</Badge>;
}

export function EventBadges({ events }: { events: string[] }) {
  if (!events.length) return <span className="muted">{t("No events")}</span>;
  return (
    <span className="row">
      {events.map((event) => (
        <Badge key={event} tone="info"><Data>{event}</Data></Badge>
      ))}
    </span>
  );
}
