import { Card, LinkButton, msg, PageHead, Stack, t } from "../../kit";

const shortcuts: [string, string][] = [
  ["Ctrl+K", msg("Open command palette")],
  ["Ctrl+/", msg("Toggle search")],
  ["Ctrl+B", msg("Show/hide the sidebar")],
  ["Ctrl+D", msg("Toggle dark mode")],
  ["?", msg("Show keyboard shortcuts")],
  ["Ctrl+S", msg("Save changes")],
  ["Ctrl+Z", msg("Undo")],
  ["Ctrl+Shift+Z", msg("Redo")],
  ["Escape", msg("Close modal or clear the table selection")],
  ["Enter", msg("Submit form in modal")],
  ["Ctrl+A", msg("Select all rows in a table")],
  ["Delete", msg("Delete selected rows")],
];

export default function Help() {
  return (
    <Stack gap="large">
      <PageHead title={t("Help")} sub={t("Where to find things and the keys of the program.")} />
      <Card title={t("First steps")}>
        <Stack>
          <p>{t("Set the name, address and money of the office under Settings.")}</p>
          <div className="row">
            <LinkButton to="/settings/office" variant="primary">{t("Open settings")}</LinkButton>
            <LinkButton to="/settings/modules">{t("Choose modules")}</LinkButton>
            <LinkButton to="/settings/email">{t("Set up email")}</LinkButton>
          </div>
        </Stack>
      </Card>
      <Card title={t("Keyboard shortcuts")}>
        <table className="cards">
          <thead>
            <tr>
              <th scope="col">{t("Keys")}</th>
              <th scope="col">{t("Action")}</th>
            </tr>
          </thead>
          <tbody>
            {shortcuts.map(([keys, label]) => (
              <tr key={keys}>
                <td data-label={t("Keys")}><kbd data-raw="">{keys}</kbd></td>
                <td data-label={t("Action")}>{t(label)}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </Card>
      <Card title={t("Your account")}>
        <Stack>
          <p>{t("Your theme, profile and mail reminders are under Your settings.")}</p>
          <div><LinkButton to="/settings">{t("Open your settings")}</LinkButton></div>
        </Stack>
      </Card>
    </Stack>
  );
}
