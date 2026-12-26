import { PageHead, Stack, t } from "../../kit";
import { LinkButton } from "../../kit";
import { QuoteForm } from "./QuoteForm.tsx";

export default function QuoteCreate() {
  return (
    <Stack gap="large">
      <PageHead
        title={t("Create Quote")}
        sub={t("Create a new quote for a client")}
        back={{ to: "/quotes", label: t("Quotes") }}
        actions={<LinkButton to="/quotes/templates">{t("Quote Templates")}</LinkButton>}
      />
      <QuoteForm mode="create" />
    </Stack>
  );
}
