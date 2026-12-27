import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Link, useSearchParams } from "react-router";
import { api, Badge, Button, Card, DateText, ErrorBox, Loading, PageHead, Row, Stack, Tabs, t, useToast } from "../../kit";
import { NotificationTypeBadge, PortalNav, portalApi, usePortalLive as useLive } from "./parts.tsx";
import type { NotificationsReply } from "./types/index.ts";

export default function PortalNotifications() {
  const client = useQueryClient();
  const toast = useToast();
  const [params, setParams] = useSearchParams();
  const filter = params.get("filter") === "unread" ? "unread" : "all";
  const query = useQuery({
    queryKey: ["portal", "notifications", filter],
    queryFn: () => api.get<NotificationsReply>(`${portalApi}/notifications`, { filter }),
  });
  useLive("client_notification.", () => void query.refetch());
  const refresh = async () => {
    await client.invalidateQueries({ queryKey: ["portal", "notifications"] });
    await client.invalidateQueries({ queryKey: ["portal", "profile"] });
  };
  const markRead = async (id: number) => {
    await api.post(`${portalApi}/notifications/${id}/read`, {});
    await refresh();
    toast(t("Notification marked as read."));
  };
  const markAll = async () => {
    const reply = await api.post<{ marked: number; message: string }>(`${portalApi}/notifications/mark-all-read`, {});
    await refresh();
    toast(reply.message);
  };
  const data = query.data;
  return (
    <Stack gap="large">
      <PortalNav />
      <PageHead
        title={t("Notifications")}
        sub={t("Stay updated on your projects and invoices")}
        back={{ to: "/client-portal", label: t("Dashboard") }}
        actions={
          data && data.unread_count > 0 && filter === "all" ? (
            <Button variant="primary" onClick={() => void markAll()}>{t("Mark All as Read")}</Button>
          ) : undefined
        }
      />
      <Tabs
        label={t("Filter notifications")}
        value={filter}
        onChange={(next) => setParams(next === "unread" ? { filter: "unread" } : {}, { replace: true })}
        tabs={[
          { id: "all", label: data && data.unread_count > 0 ? t("All ({count})", { count: data.unread_count }) : t("All") },
          { id: "unread", label: t("Unread") },
        ]}
      />
      <ErrorBox error={query.error} retry={() => void query.refetch()} />
      {query.isPending && <Loading />}
      {data && data.notifications.length === 0 && (
        <Card><p className="muted">{filter === "unread" ? t("No unread notifications.") : t("No Notifications")}</p></Card>
      )}
      {data && data.notifications.length > 0 && (
        <Stack gap="small">
          {data.notifications.map((notification) => (
            <Card key={notification.id}>
              <Stack gap="small">
                <Row between>
                  <strong data-raw="">{notification.title}</strong>
                  <Badge tone={notification.is_read ? "neutral" : "info"}>{notification.is_read ? t("Read") : t("New")}</Badge>
                </Row>
                <Row>
                  <NotificationTypeBadge kind={notification.type} />
                  <span className="muted"><DateText value={notification.created_at} /></span>
                </Row>
                <p data-raw="">{notification.message}</p>
                <Row>
                  {notification.link_url && (
                    notification.link_url.startsWith("/") ? (
                      <Link className="btn small" to={notification.link_url}>{notification.link_text ?? t("View Details")}</Link>
                    ) : (
                      <a className="btn small" href={notification.link_url} target="_blank" rel="noreferrer">{notification.link_text ?? t("View Details")}</a>
                    )
                  )}
                  {!notification.is_read && (
                    <Button small onClick={() => void markRead(notification.id)}>{t("Mark as read")}</Button>
                  )}
                </Row>
              </Stack>
            </Card>
          ))}
        </Stack>
      )}
    </Stack>
  );
}
