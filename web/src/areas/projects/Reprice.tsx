import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate, useParams } from "react-router";
import { api, Button, Card, ErrorBox, Facts, LinkButton, Loading, Money, PageHead, Stack, t, tn, useToast } from "../../kit";
import { useProject } from "./parts.tsx";
import type { RepriceResult } from "./types/index.ts";

export default function ProjectReprice() {
  const { id = "" } = useParams();
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const detail = useProject();
  const preview = useQuery({
    queryKey: ["projects", "reprice", id],
    queryFn: () => api.get<RepriceResult>(`/api/v1/projects/${id}/reprice-unbilled`),
  });
  if (!detail.data) return detail.error ? <ErrorBox error={detail.error} retry={() => void detail.refetch()} /> : <Loading />;
  const project = detail.data.project;
  const apply = async () => {
    await api.post(`/api/v1/projects/${id}/reprice-unbilled`, {});
    toast(t("Used the current prices for the unbilled time entries."));
    await client.invalidateQueries({ queryKey: ["projects"] });
    await navigate(`/projects/${id}`);
  };
  return (
    <Stack gap="large">
      <PageHead title={t("Use current prices for unbilled hours")} sub={<span data-raw="">{project.name}</span>} back={{ to: `/projects/${id}`, label: t("Project") }} />
      <ErrorBox error={preview.error} />
      {preview.isPending && <Loading />}
      {preview.data && (
        <Card>
          <Stack>
            {preview.data.changed > 0 ? (
              <p>{tn("{count} unbilled time entry will change.", "{count} unbilled time entries will change.", preview.data.changed)}</p>
            ) : (
              <p>{t("No unbilled time entries will change.")}</p>
            )}
            <Facts
              items={[
                [t("Old amount"), <Money value={preview.data.old_amount} />],
                [t("New amount"), <Money value={preview.data.new_amount} />],
                [t("Checked"), <span data-fmt="">{preview.data.checked}</span>],
                [t("No price set"), <span data-fmt="">{preview.data.no_rate}</span>],
                [t("On a bill"), <span data-fmt="">{preview.data.skipped_billed}</span>],
              ]}
            />
            <p className="muted">{t("This also changes hours moved from Harvest, unless they are billed.")}</p>
            <div className="row end">
              <LinkButton to={`/projects/${id}`}>{t("Cancel")}</LinkButton>
              {preview.data.changed > 0 && <Button variant="primary" onClick={() => void apply()}>{t("Use current prices")}</Button>}
            </div>
          </Stack>
        </Card>
      )}
    </Stack>
  );
}
