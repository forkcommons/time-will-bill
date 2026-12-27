import { useNavigate } from "react-router";
import {
  allowed,
  Button,
  Card,
  HelpBox,
  LinkButton,
  msg,
  NewHere,
  PageHead,
  resetNewHere,
  Row,
  Stack,
  t,
  TOUR_KEY,
  useMe,
} from "../../kit";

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
  const navigate = useNavigate();
  const me = useMe();
  const showTourAgain = () => {
    try {
      localStorage.removeItem(TOUR_KEY);
    } catch {
      // No storage: the tour asks again on the next visit.
    }
    resetNewHere();
    void navigate("/");
  };
  const topics = [
    {
      title: t("Kanban Board Help"),
      points: [
        t("Drag a card to another column to change its status."),
        t("Click a card to see and edit its details."),
        t("Use the icons on a card for quick actions, such as starting a timer."),
        t("Use the filters to show only the tasks you need."),
      ],
    },
    {
      title: t("Time Entry Help"),
      points: [
        t("Choose a project and press Start to run a timer."),
        t("To add time later, fill in the form."),
        t("Add several days at once with bulk entry."),
        t("Write a note so you remember what you did."),
      ],
    },
    {
      title: t("Reports Help"),
      points: [
        t("Pick a date range to narrow the report."),
        t("Download a report as a PDF or CSV file to share it."),
        t("Use the filters to show only the rows you need."),
        t("Charts show your time at a glance."),
      ],
    },
    {
      title: t("Analytics Help"),
      points: [
        t("Overview shows the patterns in your tracked time."),
        t("Trends show how your time changes over time."),
        t("Project analytics shows where your time goes."),
        t("Productivity shows your own numbers."),
      ],
    },
    {
      title: t("Invoice Help"),
      points: [
        t("Make an invoice from time entries, or start from an empty form."),
        t("Change the invoice look under Settings."),
        t("Download the invoice as a PDF to send it."),
        t("Record payments to follow what a client still owes."),
      ],
    },
  ];
  const powerFeatures = [
    {
      feature: "keyboard-shortcuts",
      title: t("Keyboard Shortcuts"),
      text: t("Press Ctrl+K to open the command list and move around without the mouse."),
      to: "/settings/keyboard-shortcuts",
      module: undefined as string | undefined,
    },
    {
      feature: "bulk-actions",
      title: t("Bulk Actions"),
      text: t("Select several rows to change them in one go."),
      to: "/timer/bulk",
      module: "timer",
    },
    {
      feature: "saved-filters",
      title: t("Saved Filters"),
      text: t("Save a filter you use often and open it again with one click."),
      to: "/filters",
      module: "saved_filters",
    },
    {
      feature: "time-templates",
      title: t("Time Entry Templates"),
      text: t("Save a time entry you use often as a template."),
      to: "/templates",
      module: "time_entry_templates",
    },
    {
      feature: "kanban",
      title: t("Kanban Board"),
      text: t("Move tasks between columns with drag and drop."),
      to: "/kanban",
      module: "kanban",
    },
  ].filter((item) => !item.module || allowed(me, { module: item.module }));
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
      <Card title={t("Product tour")}>
        <Stack gap="small">
          <p>{t("Take a short tour of the dashboard and the first steps again.")}</p>
          <div>
            <Button variant="primary" onClick={showTourAgain}>{t("Show the tour again")}</Button>
          </div>
        </Stack>
      </Card>
      <Card title={t("Help topics")}>
        <Stack gap="small">
          <p className="muted">{t("Short help about the screens you use most.")}</p>
          {topics.map((topic) => (
            <Row key={topic.title}>
              <span>{topic.title}</span>
              <HelpBox title={topic.title} points={topic.points} />
            </Row>
          ))}
        </Stack>
      </Card>
      <Card title={t("New here")}>
        <Stack gap="small">
          <p className="muted">{t("Useful features you may not have found yet.")}</p>
          {powerFeatures.map((item) => (
            <Row key={item.feature}>
              <NewHere feature={item.feature} text={item.text}>
                <LinkButton to={item.to}>{item.title}</LinkButton>
              </NewHere>
              <span className="muted">{item.text}</span>
            </Row>
          ))}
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
