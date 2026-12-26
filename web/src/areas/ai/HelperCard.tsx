import { Card, LinkButton, Stack, t } from "../../kit";

/** The AI Helper entry on the dashboard, with the menu entry on every page. */
export default function HelperCard() {
  return (
    <Card title={t("AI Helper")}>
      <Stack gap="small">
        <p>{t("Ask about your tracked work, get suggestions and read receipts with the chosen AI service.")}</p>
        <div>
          <LinkButton to="/ai" variant="primary">
            {t("Open AI Helper")}
          </LinkButton>
        </div>
      </Stack>
    </Card>
  );
}
