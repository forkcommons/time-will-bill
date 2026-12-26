import { Badge, Data, t } from "../../kit";

export function StatusBadge({ status }: { status: string }) {
  switch (status) {
    case "completed":
      return <Badge tone="good">{t("Completed")}</Badge>;
    case "partial":
      return <Badge tone="warn">{t("Partly completed")}</Badge>;
    case "failed":
      return <Badge tone="bad">{t("Failed")}</Badge>;
    case "processing":
      return <Badge tone="info">{t("Processing")}</Badge>;
    case "pending":
      return <Badge>{t("Pending")}</Badge>;
    default:
      return <Badge><Data>{status}</Data></Badge>;
  }
}

export function startDownload(url: string) {
  const link = document.createElement("a");
  link.href = url;
  link.download = "";
  document.body.appendChild(link);
  link.click();
  link.remove();
}
