import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { useParams } from "react-router";
import { api, Card, Data, ErrorBox, Form, LinkButton, Loading, PageHead, Stack, t, useToast, type Values } from "../../kit";
import { PortalNav, portalApi } from "./parts.tsx";
import type { SurveyReply } from "./types/index.ts";

export default function PortalSurvey() {
  const { token = "" } = useParams();
  const toast = useToast();
  const [message, setMessage] = useState<string | null>(null);
  const query = useQuery({
    queryKey: ["portal", "survey", token],
    queryFn: () => api.get<SurveyReply>(`${portalApi}/survey/${encodeURIComponent(token)}`),
  });
  const submit = async (values: Values) => {
    const reply = await api.post<SurveyReply>(`${portalApi}/survey/${encodeURIComponent(token)}`, {
      nps_score: values.nps_score,
      comment: values.comment || null,
    });
    setMessage(reply.message ?? t("Thank you for your feedback!"));
    toast(reply.message ?? t("Thank you for your feedback!"));
    await query.refetch();
  };
  if (query.isError) return <ErrorBox error={query.error} retry={() => void query.refetch()} />;
  if (!query.data) {
    return (
      <Stack gap="large">
        <PortalNav />
        <PageHead title={t("How did we do?")} />
        <Loading />
      </Stack>
    );
  }
  const { survey, client_name } = query.data;
  return (
    <Stack gap="large">
      <PortalNav />
      <PageHead title={t("How did we do?")} sub={client_name ? <Data>{client_name}</Data> : undefined} />
      <Card>
        <Stack gap="small">
          {message && <p role="status">{message}</p>}
          {survey.is_completed && (
            <>
              <p>{t("Thanks — your feedback was recorded.")}</p>
              {survey.nps_score !== null && (
                <p>
                  {t("Your score:")} <strong data-fmt="">{survey.nps_score} / 10</strong>
                </p>
              )}
            </>
          )}
          {!survey.is_completed && survey.is_expired && <p>{t("This feedback link has expired.")}</p>}
          {!survey.is_completed && !survey.is_expired && (
            <Form
              fields={[
                {
                  name: "nps_score",
                  label: t("How likely are you to recommend us? (0–10)"),
                  type: "choice",
                  required: true,
                  options: Array.from({ length: 11 }, (_, i) => ({ value: String(i), label: String(i) })),
                },
                { name: "comment", label: t("Anything else? (optional)"), type: "textarea" },
              ]}
              submitLabel={t("Submit feedback")}
              onSubmit={submit}
            />
          )}
        </Stack>
      </Card>
      <div>
        <LinkButton to="/client-portal">{t("Go to Dashboard")}</LinkButton>
      </div>
    </Stack>
  );
}
