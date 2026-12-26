// The bell in the top bar: the smart notices of this person, with Dismiss.
import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "react-router";
import { api, Button, Data, Dialog, Stack, t, tn, useToast } from "../../kit";
import type { Notice, Notifications } from "./types/index.ts";

export default function Notices() {
  const [open, setOpen] = useState(false);
  const client = useQueryClient();
  const navigate = useNavigate();
  const toast = useToast();
  const query = useQuery({
    queryKey: ["notices"],
    queryFn: () => api.get<Notifications>("/api/v1/notifications"),
    refetchInterval: 600_000,
    refetchOnWindowFocus: true,
    retry: false,
  });
  const notices = query.data?.notifications ?? [];
  const meta = query.data?.meta;
  const dismiss = async (n: Notice) => {
    try {
      await api.post("/api/v1/notifications/dismiss", { kind: n.kind, local_date: meta?.local_date });
      await client.invalidateQueries({ queryKey: ["notices"] });
      toast(t("Dismissed"));
    } catch (e) {
      toast((e as Error).message, { tone: "bad" });
    }
  };
  return (
    <>
      <button
        type="button"
        className="icon-btn notice-btn"
        aria-label={notices.length ? t("Notices, {count} new", { count: notices.length }) : t("Notices")}
        aria-haspopup="dialog"
        onClick={() => setOpen(true)}
      >
        <span aria-hidden="true">🔔</span>
        {notices.length > 0 && <span className="badge info notice-count" aria-hidden="true">{notices.length}</span>}
      </button>
      <Dialog open={open} title={t("Notices")} onClose={() => setOpen(false)}>
        {notices.length === 0 ? (
          <p className="muted">{meta && !meta.enabled ? t("Smart notices are off.") : t("No new notices")}</p>
        ) : (
          <Stack>
            <p className="muted">{tn("{count} notice", "{count} notices", notices.length)}</p>
            {notices.map((n) => (
              <div key={n.kind} className="notice-item">
                <strong data-raw="">{n.title}</strong>
                <p data-raw="">{n.message}</p>
                <div className="row">
                  {n.action && (
                    <Button small onClick={() => { setOpen(false); void navigate(n.action!.url); }}>
                      <Data>{n.action.label}</Data>
                    </Button>
                  )}
                  <Button small onClick={() => void dismiss(n)}>{t("Dismiss")}</Button>
                </div>
              </div>
            ))}
          </Stack>
        )}
      </Dialog>
    </>
  );
}
