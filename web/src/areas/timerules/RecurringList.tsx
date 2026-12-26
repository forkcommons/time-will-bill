import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import {
  api,
  Badge,
  Button,
  Card,
  ConfirmDelete,
  Data,
  DateText,
  EmptyState,
  ErrorBox,
  LinkButton,
  Loading,
  PageHead,
  Row,
  Stack,
  t,
  useLive,
  useToast,
} from "../../kit";
import type { RecurringBlock } from "./types/index.ts";

const API = "/api/v1/recurring-blocks";

export default function RecurringListPage() {
  const client = useQueryClient();
  const toast = useToast();
  const [deleting, setDeleting] = useState<RecurringBlock | null>(null);
  const query = useQuery({
    queryKey: ["recurring_blocks", "list"],
    queryFn: () => api.get<{ blocks: RecurringBlock[] }>(API),
  });
  useLive("recurring_block.", () => void query.refetch());
  const blocks = query.data?.blocks ?? [];

  const generate = async () => {
    try {
      const reply = await api.post<{ created: number }>(`${API}/generate`, { days: 7 });
      toast(t("Created {count} entries", { count: reply.created }));
    } catch (e) {
      toast((e as Error).message, { tone: "bad" });
    }
  };
  const remove = async () => {
    if (!deleting) return;
    await api.del(`${API}/${deleting.id}`);
    await client.invalidateQueries({ queryKey: ["recurring_blocks"] });
    toast(t("Recurring block deleted"));
  };

  return (
    <Stack gap="large">
      <PageHead
        title={t("Recurring Time Blocks")}
        sub={t("Set a repeat rule and the program makes the hours by itself")}
        actions={
          <>
            <Button onClick={() => void generate()}>{t("Generate now")}</Button>
            <LinkButton to="/recurring-blocks/new" variant="primary">
              {t("New Recurring Block")}
            </LinkButton>
          </>
        }
      />
      <ErrorBox error={query.error} retry={() => void query.refetch()} />
      {query.isPending && <Loading />}
      {query.data && blocks.length === 0 && (
        <Card>
          <EmptyState
            title={t("No recurring blocks yet")}
            text={t("Add a repeat rule to make your regular hours by themselves.")}
          >
            <LinkButton to="/recurring-blocks/new" variant="primary">
              {t("New Recurring Block")}
            </LinkButton>
          </EmptyState>
        </Card>
      )}
      {blocks.length > 0 && (
        <div className="stack">
          {blocks.map((block) => (
            <Card key={block.id}>
              <Stack gap="small">
                <Row between>
                  <strong>
                    <Data>{block.name}</Data>
                  </strong>
                  <Badge tone={block.is_active ? "good" : "neutral"}>
                    {block.is_active ? t("Active") : t("Inactive")}
                  </Badge>
                </Row>
                <Row>
                  <Data>{block.project_name ?? t("Unknown Project")}</Data>
                  <span className="muted">
                    {" · "}
                    <Data>{block.recurrence}</Data>
                    {block.weekdays && (
                      <>
                        {" ("}
                        <Data>{block.weekdays}</Data>
                        {")"}
                      </>
                    )}
                    {" · "}
                    <span data-fmt="">
                      {block.start_time_local} – {block.end_time_local}
                    </span>
                  </span>
                </Row>
                {block.last_generated_at && (
                  <span className="muted">
                    {t("Last made")}: <DateText value={block.last_generated_at} />
                  </span>
                )}
                <Row>
                  <LinkButton to={`/recurring-blocks/${block.id}/edit`} small>
                    {t("Edit")}
                  </LinkButton>
                  <Button small variant="danger" onClick={() => setDeleting(block)}>
                    {t("Delete")}
                  </Button>
                </Row>
              </Stack>
            </Card>
          ))}
        </div>
      )}
      <ConfirmDelete
        open={deleting !== null}
        title={t("Delete Recurring Block")}
        lost={t("The repeat rule is lost. The time entries it already made stay.")}
        onClose={() => setDeleting(null)}
        onDelete={remove}
      />
    </Stack>
  );
}
