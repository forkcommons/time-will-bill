import { useQuery } from "@tanstack/react-query";
import { useSearchParams } from "react-router";
import {
  api,
  Badge,
  Button,
  Card,
  Data,
  EmptyState,
  ErrorBox,
  Loading,
  PageHead,
  Stack,
  t,
  useToast,
} from "../../kit";
import type { OAuthConsentDecision, OAuthConsentInfo } from "./types/index.ts";
import { Wrap } from "./parts.tsx";

export default function OAuthConsentPage() {
  const [params] = useSearchParams();
  const toast = useToast();
  const search = params.toString();
  const clientId = params.get("client_id") ?? "";
  const redirectUri = params.get("redirect_uri") ?? "";
  const challenge = params.get("code_challenge") ?? "";
  const ready = clientId !== "" && redirectUri !== "" && challenge !== "";
  const query = useQuery({
    queryKey: ["sso", "consent", search],
    enabled: ready,
    queryFn: () => api.get<OAuthConsentInfo>(`/oauth/authorize?${search}`),
  });
  const decide = async (decision: "approve" | "deny") => {
    if (!query.data) return;
    try {
      const reply = await api.post<OAuthConsentDecision>("/oauth/authorize", {
        decision,
        client_id: query.data.client_id,
        redirect_uri: query.data.redirect_uri,
        scope: query.data.scope,
        state: query.data.state,
        code_challenge: query.data.code_challenge,
        code_challenge_method: query.data.code_challenge_method,
      });
      window.location.assign(reply.redirect_to);
    } catch (error) {
      toast((error as Error).message, { tone: "bad" });
    }
  };
  if (!ready) {
    return (
      <EmptyState
        page
        title={t("Authorize application")}
        text={t("This sign-in link is not complete. Start again from the application that sent you here.")}
      />
    );
  }
  if (query.isPending) return <Loading />;
  if (query.error) return <ErrorBox error={query.error} retry={() => void query.refetch()} />;
  const info = query.data;
  return (
    <Stack gap="large">
      <PageHead title={t("Authorize application")} sub={t("Allow an application to use your account")} />
      <Card title={info.application.name}>
        <Stack>
          {info.application.description && <p><Wrap><Data>{info.application.description}</Data></Wrap></p>}
          <p>{t("This application asks for access to your account with these permissions:")}</p>
          <div className="row">
            {info.scope_list.length === 0 ? (
              <Badge>{t("No permissions")}</Badge>
            ) : (
              info.scope_list.map((scope) => (
                <Badge key={scope} tone="info">
                  <Wrap><Data>{scope}</Data></Wrap>
                </Badge>
              ))
            )}
          </div>
          <div className="row">
            <Button variant="primary" onClick={() => void decide("approve")}>{t("Approve")}</Button>
            <Button onClick={() => void decide("deny")}>{t("Deny")}</Button>
          </div>
        </Stack>
      </Card>
    </Stack>
  );
}
