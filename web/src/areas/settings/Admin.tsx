import { Card, Grid, LinkButton, msg, PageHead, Stack, t } from "../../kit";

const cards: { title: string; text: string; to: string; action: string }[] = [
  { title: msg("System settings"), text: msg("Office name, address, logo, money, bills, limits and work."), to: "/settings/office", action: msg("Open settings") },
  { title: msg("Modules"), text: msg("Switch whole parts of the program on or off for the office."), to: "/settings/modules", action: msg("Open modules") },
  { title: msg("Email"), text: msg("The mail server, its state and a test mail."), to: "/settings/email", action: msg("Open email") },
  { title: msg("Email templates"), text: msg("The texts of the mails that go with bills and notices."), to: "/settings/email-templates", action: msg("Open email templates") },
  { title: msg("System information"), text: msg("Version, data folder, health, jobs and the log file."), to: "/settings/system", action: msg("Open system") },
  { title: msg("Clear cache"), text: msg("Clear the saved files and the service worker of this browser."), to: "/settings/clear-cache", action: msg("Open clear cache") },
];

export default function Admin() {
  return (
    <Stack gap="large">
      <PageHead title={t("Admin")} sub={t("Office settings and tools.")} />
      <Grid min={16}>
        {cards.map((item) => (
          <Card key={item.to} title={t(item.title)}>
            <Stack gap="small">
              <p className="muted">{t(item.text)}</p>
              <div><LinkButton to={item.to} variant="primary" small>{t(item.action)}</LinkButton></div>
            </Stack>
          </Card>
        ))}
      </Grid>
    </Stack>
  );
}
