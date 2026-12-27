// Saved report views: list, view, edit, share and delete.
import { useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import {
  api,
  Badge,
  Button,
  Card,
  ConfirmDelete,
  DateText,
  EmptyState,
  ErrorBox,
  LinkButton,
  Loading,
  PageHead,
  Row,
  Stack,
  t,
  useToast,
} from "../../kit";
import { builderApi, scopeLabel, ShareDialog, useSavedViews } from "./parts.tsx";
import type { SavedViewItem } from "./types/index.ts";

export default function SavedViews() {
  const client = useQueryClient();
  const toast = useToast();
  const query = useSavedViews();
  const [sharing, setSharing] = useState<SavedViewItem | null>(null);
  const [deleting, setDeleting] = useState<SavedViewItem | null>(null);
  const items = query.data?.saved_views ?? [];
  const remove = async (item: SavedViewItem) => {
    await api.del(`${builderApi}/${item.view.id}`);
    await client.invalidateQueries({ queryKey: ["ownreports"] });
    toast(t("Report view deleted successfully."));
  };
  return (
    <Stack gap="large">
      <PageHead
        title={t("Saved Report Views")}
        sub={t("Manage your saved report configurations")}
        back={{ to: "/reports", label: t("Reports") }}
        actions={<LinkButton to="/reports/builder" variant="primary">{t("Create New Report")}</LinkButton>}
      />
      <ErrorBox error={query.error} retry={() => void query.refetch()} />
      {query.isPending && <Loading />}
      {query.data && items.length === 0 && (
        <EmptyState
          title={t("No Saved Report Views")}
          text={t("Create and save report configurations to use them in scheduled reports.")}
        >
          <LinkButton to="/reports/builder" variant="primary">{t("Create Report")}</LinkButton>
        </EmptyState>
      )}
      {items.map((item) => (
        <Card key={item.view.id} title={item.view.name}>
          <Stack gap="small">
            <Row>
              <Badge>{scopeLabel(item.view.scope)}</Badge>
              {item.view.iterative_report_generation && <Badge tone="info">{t("Iterative")}</Badge>}
              {item.active_links.length > 0 && <Badge tone="good">{t("Active share links")}: {item.active_links.length}</Badge>}
            </Row>
            <p className="muted">
              {t("Created")}: <DateText value={item.view.created_at} /> · {t("Updated")}: <DateText value={item.view.updated_at} />
            </p>
            <Row>
              <LinkButton to={`/reports/builder/${item.view.id}`} small>{t("View")}</LinkButton>
              <LinkButton to={`/reports/builder/${item.view.id}/edit`} small>{t("Edit")}</LinkButton>
              <Button small onClick={() => setSharing(item)}>{t("Share")}</Button>
              <Button small variant="danger" onClick={() => setDeleting(item)}>{t("Delete")}</Button>
            </Row>
          </Stack>
        </Card>
      ))}
      {sharing && (
        <ShareDialog open onClose={() => setSharing(null)} viewId={sharing.view.id} viewName={sharing.view.name} />
      )}
      <ConfirmDelete
        open={deleting !== null}
        title={t("Delete report view?")}
        lost={t("The saved report view and its share links will be lost. This action cannot be undone.")}
        onClose={() => setDeleting(null)}
        onDelete={() => (deleting ? remove(deleting) : undefined)}
      />
    </Stack>
  );
}
