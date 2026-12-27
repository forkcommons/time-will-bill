import { Button, Card, LinkButton, PageHead, Row, Stack, t } from "../../kit";
import { PortalNav } from "./parts.tsx";

export default function PortalErrorPage() {
  return (
    <Stack gap="large">
      <PortalNav />
      <PageHead title={t("Page Not Found")} sub={t("404 Not Found")} />
      <Card>
        <Stack gap="small">
          <p>{t("The page you're looking for doesn't exist or has been moved.")}</p>
          <p className="muted">{t("If you believe you should have access to the client portal, please contact your administrator or use the login link below.")}</p>
          <Row>
            <Button onClick={() => window.history.back()}>{t("Go Back")}</Button>
            <LinkButton to="/client-portal" variant="primary">{t("Go to Dashboard")}</LinkButton>
            <LinkButton to="/client-portal/login">{t("Login to Client Portal")}</LinkButton>
          </Row>
        </Stack>
      </Card>
    </Stack>
  );
}
