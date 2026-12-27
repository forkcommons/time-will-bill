// A public shared report link: password check (when set) and the report data, without sign-in.
import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useParams } from "react-router";
import {
  api,
  Card,
  ErrorBox,
  Form,
  Loading,
  PageHead,
  Stack,
  t,
  type Values,
} from "../../kit";
import { asRows, asSummary, ReportChart, ReportSummary, ReportTable } from "./parts.tsx";
import type { ReportData } from "./types/index.ts";

interface SharedMeta {
  token: string;
  report_name: string | null;
  requires_password: boolean;
  needs_password: boolean;
  expires_at: string | null;
}

export default function SharedView() {
  const { token = "" } = useParams();
  const client = useQueryClient();
  const [verified, setVerified] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const meta = useQuery({
    queryKey: ["ownreports", "shared-meta", token],
    queryFn: () => api.get<SharedMeta>(`/api/v1/reports/shared/${token}`),
    retry: false,
  });
  const needsPassword = Boolean(meta.data?.needs_password) && !verified;
  const data = useQuery({
    queryKey: ["ownreports", "shared-data", token],
    queryFn: () => api.get<ReportData>(`/api/v1/reports/shared/${token}/data`),
    enabled: Boolean(meta.data) && !needsPassword,
    retry: false,
  });
  const verify = async (values: Values) => {
    setError(null);
    try {
      await api.post(`/api/v1/reports/shared/${token}/verify`, { password: String(values.password ?? "") });
      setVerified(true);
      await client.invalidateQueries({ queryKey: ["ownreports", "shared-data", token] });
    } catch (e) {
      setError((e as Error).message);
      throw e;
    }
  };
  const title = meta.data?.report_name ?? t("Shared Report");
  return (
    <main>
      <Stack gap="large">
        <PageHead title={title} raw={Boolean(meta.data?.report_name)} sub={t("Shared Report")} />
        {meta.isPending && <Loading />}
        {meta.error && <ErrorBox error={meta.error} retry={() => void meta.refetch()} />}
        {meta.data && needsPassword && (
          <Card title={t("Password Required")}>
            <Stack gap="small">
              <p>{t("Enter the password to view this report.")}</p>
              <Form
                fields={[{ name: "password", label: t("Password"), type: "password", required: true }]}
                values={{ password: "" }}
                submitLabel={t("View Report")}
                onSubmit={verify}
              />
              {error && <p className="error-text">{error}</p>}
            </Stack>
          </Card>
        )}
        {meta.data && !needsPassword && (
          <Stack gap="large">
            <ErrorBox error={data.error} retry={() => void data.refetch()} />
            {data.isPending && <Loading />}
            {data.data && (
              <Card>
                <Stack gap="large">
                  <ReportSummary summary={asSummary(data.data)} />
                  <ReportTable rows={asRows(data.data)} />
                  <ReportChart rows={asRows(data.data)} kind="bar" />
                </Stack>
              </Card>
            )}
          </Stack>
        )}
      </Stack>
    </main>
  );
}
