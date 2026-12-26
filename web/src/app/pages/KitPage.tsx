// Every part of the kit, light and dark beside each other. Only in development and in the walk.
import { useState } from "react";
import {
  api, Avatar, Badge, BarChart, Board, Button, CalendarNav, Card, ConfirmDelete, DataTable, DateText, Dialog, EmptyState, ErrorBox, Facts, FileDrop, Form, Grid, HeatMap, Hours, LineChart, Loading, Menu, MeContext, Money, MonthGrid, monthTitle, addMonths, PageHead, PieChart, PrintView, Progress, RichText, Row, SettingsPage, SortableList, Stack, StatTile, t, Tabs, TimeGrid, Timeline, addDays, startOfWeek, today, useToast, type Field, type Me, type Page,
} from "../../kit";

interface Matter {
  id: number;
  name: string;
  amount: number;
  date: string;
  open: boolean;
}

const me: Me = { user: { id: 1, username: "sam", name: "Sam Example", is_admin: true }, permissions: [], modules: [], settings: { currency: "EUR", week_start_day: 1 } };
const people = ["Example Client", "Harbour Trust", "North Mill"].map((label, value) => ({ value, label }));

const fields: Field[] = [
  { name: "title", label: "Title", type: "text", required: true },
  { name: "about", label: "About", type: "textarea" },
  { name: "letter", label: "Letter", type: "richtext" },
  { name: "count", label: "Count", type: "number" },
  { name: "rate", label: "Rate", type: "money" },
  { name: "time", label: "Time", type: "hours", help: "1:30 or 1.5" },
  { name: "day", label: "Day", type: "date" },
  { name: "period", label: "Period", type: "daterange" },
  { name: "at", label: "At", type: "time" },
  { name: "status", label: "Status", type: "choice", options: [{ value: "open", label: "Open" }, { value: "done", label: "Done" }] },
  { name: "client", label: "Client", type: "search", load: async (q) => people.filter((p) => p.label.toLowerCase().includes(q.toLowerCase())), create: async (label) => ({ value: 99, label }) },
  { name: "team", label: "Team", type: "multi", options: people },
  { name: "tags", label: "Tags", type: "tags" },
  { name: "color", label: "Colour", type: "color" },
  { name: "picture", label: "Picture", type: "file", accept: "image/*" },
  { name: "billable", label: "Billable", type: "switch" },
  { name: "secret", label: "Password", type: "password" },
];

const chart = { categories: ["Mon", "Tue", "Wed", "Thu", "Fri"], series: [{ name: "Billable", values: [6, 7.5, 5, 8, 4] }, { name: "Other", values: [1, 0.5, 2, 0, 1.5] }] };

function Showcase({ side }: { side: "light" | "dark" }) {
  const toast = useToast();
  const [dialog, setDialog] = useState<"" | "dialog" | "delete">("");
  const [month, setMonth] = useState(today());
  const [order, setOrder] = useState(["Intake", "Research", "Filing"]);
  const [cards, setCards] = useState([{ id: "a", column: "todo", name: "Draft the lease" }, { id: "b", column: "todo", name: "Call the notary" }, { id: "c", column: "done", name: "Send the bill" }]);
  const monday = startOfWeek(today());
  return (
    <Stack gap="large">
      <PageHead title={side === "light" ? "Light" : "Dark"} sub="Page heading with actions" actions={<><Button variant="primary">Primary</Button><Button>Plain</Button><Button variant="quiet">Quiet</Button><Button variant="danger">Danger</Button></>} />
      <Card title="Badges, people, numbers">
        <Stack>
          <Row><Badge>Neutral</Badge><Badge tone="good">Paid</Badge><Badge tone="warn">Due soon</Badge><Badge tone="bad">Overdue</Badge><Badge tone="info">Sent</Badge><Avatar name="Sam Example" /></Row>
          <Row><Money value={1234.5} /><Money value={null} /><Hours seconds={5400} /><DateText value="2026-03-09" weekday /><DateText value="2026-03-09T14:05:00Z" /></Row>
          <Progress value={65} label="Progress" />
          <Facts items={[["Budget", <Money value={9000} />], ["Used", <Hours hours={41.25} />]]} />
          <RichText value={"**Bold**, *italic* and a [link](https://example.org).\n\n- one\n- two"} />
        </Stack>
      </Card>
      <Grid min={9}>
        <StatTile label="Unbilled" value={<Money value={4200} />} hint="3 clients" />
        <StatTile tone="good" label="Paid" value={<Money value={880} />} />
        <StatTile tone="bad" label="Overdue" value={<Money value={120} />} />
      </Grid>
      <Card title="Dialog, toast, menu">
        <Row>
          <Button onClick={() => setDialog("dialog")}>Open dialog</Button>
          <Button onClick={() => setDialog("delete")}>Delete something</Button>
          <Button onClick={() => toast("Saved", { undo: () => toast("Undone") })}>Toast with undo</Button>
          <Menu label="Actions" items={[{ label: "Duplicate" }, { label: "Delete", danger: true }]} />
        </Row>
        <Dialog open={dialog === "dialog"} title="A dialog" onClose={() => setDialog("")}><p>Esc or ✕ closes it.</p></Dialog>
        <ConfirmDelete open={dialog === "delete"} title="Delete the matter" lost="The matter and its 3 notes are lost." onClose={() => setDialog("")} onDelete={() => toast("Deleted")} />
      </Card>
      <Card title="Tabs, states">
        <Tabs label="Example" tabs={[{ id: "one", label: "Empty", content: <EmptyState title="No matters yet" text="Make the first one."><Button variant="primary">New matter</Button></EmptyState> }, { id: "two", label: "Loading", content: <Loading /> }, { id: "three", label: "Error", content: <ErrorBox error={new Error()} retry={() => {}} /> }]} />
      </Card>
      <Card title="Form">
        <Form noGuard fields={fields} values={{ rate: 120, time: 1.5 }} onSubmit={() => toast("Saved")} />
      </Card>
      <Card title="Table">
        <DataTable<Matter>
          id={`kit-${side}`}
          load={(params) => api.get<Page<Matter>>("/api/v1/kit/rows", params)}
          perPage={10}
          filters={[{ name: "open", label: "Open", options: [{ value: "true", label: "Yes" }, { value: "false", label: "No" }] }]}
          actions={[{ label: "Delete chosen", confirm: "The chosen matters are lost.", run: (ids) => api.del("/api/v1/kit/rows", { ids }) }]}
          exports={[{ label: "CSV", path: "/api/v1/kit/rows.csv" }]}
          columns={[
            { id: "name", label: "Name", sort: true, render: (r) => r.name },
            { id: "date", label: "Date", sort: true, render: (r) => <DateText value={r.date} /> },
            { id: "open", label: "Status", render: (r) => <Badge tone={r.open ? "info" : "good"}>{r.open ? "Open" : "Done"}</Badge> },
            { id: "amount", label: "Amount", sort: true, end: true, render: (r) => <Money value={r.amount} /> },
          ]}
          empty={{ title: "No matters yet", text: "Make the first one." }}
        />
      </Card>
      <Card title="Month">
        <CalendarNav title={monthTitle(month)} onPrevious={() => setMonth(addMonths(month, -1))} onNext={() => setMonth(addMonths(month, 1))} onToday={() => setMonth(today())} />
        <MonthGrid month={month} day={(date) => (date === today() ? <Badge tone="info">Court</Badge> : null)} />
      </Card>
      <Card title="Week">
        <TimeGrid days={[0, 1, 2, 3, 4].map((i) => addDays(monday, i))} fromHour={8} toHour={17} onSlot={() => toast("New entry")} blocks={[{ id: 1, date: monday, start: 540, end: 690, label: "Review" }, { id: 2, date: monday, start: 600, end: 720, label: "Call" }, { id: 3, date: addDays(monday, 2), start: 780, end: 900, label: "Filing" }]} />
      </Card>
      <Card title="Drag and drop">
        <Stack>
          <SortableList label="Steps" items={order} id={(x) => x} name={(x) => x} render={(x) => x} onReorder={setOrder} />
          <Board columns={[{ id: "todo", title: "To do" }, { id: "done", title: "Done" }].map((c) => ({ ...c, items: cards.filter((x) => x.column === c.id) }))} id={(x) => x.id} name={(x) => x.name} render={(x) => x.name}
            onMove={(id, column, index) => {
              const moved = { ...cards.find((x) => x.id === id)!, column };
              const rest = cards.filter((x) => x.id !== id);
              const before = rest.filter((x) => x.column === column)[index];
              rest.splice(before ? rest.indexOf(before) : rest.length, 0, moved);
              setCards(rest);
            }}
          />
        </Stack>
      </Card>
      <Card title="Charts">
        <Grid min={16}>
          <BarChart label="Hours by day" {...chart} />
          <LineChart label="Hours over time" {...chart} />
          <PieChart label="Share by client" categories={people.map((p) => p.label)} series={[{ name: "Hours", values: [12, 7, 4] }]} />
          <HeatMap label="Busy days" {...chart} />
        </Grid>
      </Card>
      <Card title="Files, print, timeline">
        <Stack>
          <FileDrop onFiles={(files) => toast(files.map((f) => f.name).join(", "))} />
          <PrintView><p>This part is printed.</p></PrintView>
          <Timeline items={[{ id: 1, at: "2026-03-09T09:00:00Z", title: "Bill sent", text: "To the client" }, { id: 2, at: "2026-03-01", title: "Matter opened" }]} />
        </Stack>
      </Card>
    </Stack>
  );
}

export default function KitPage() {
  return (
    <MeContext.Provider value={me}>
      <main style={{ padding: "1rem" }}>
        <h1>{t("Kit")}</h1>
        <Grid min={30}>
          {(["light", "dark"] as const).map((side) => (
            <div key={side} data-theme={side} data-raw="" style={{ background: "var(--bg)", padding: "1rem", minWidth: 0 }}>
              <Showcase side={side} />
            </div>
          ))}
        </Grid>
        <div data-raw="">
        <SettingsPage page={{ id: "kit", title: "Settings from the registry", scope: "office", path: "/api/v1/kit/settings", fields: () => [{ name: "office_name", label: "Office name", type: "text", required: true }, { name: "rounding_minutes", label: "Round to minutes", type: "number" }, { name: "idle", label: "Ask when idle", type: "switch" }] }} />
        </div>
      </main>
    </MeContext.Provider>
  );
}
