// One event: its time, place, links, reminder, repeat and its history; edit or delete it.
import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Link, useNavigate, useParams } from "react-router";
import {
  api,
  Badge,
  Button,
  Card,
  ConfirmDelete,
  Data,
  DateText,
  ErrorBox,
  Facts,
  Hours,
  LinkButton,
  Loading,
  PageHead,
  Stack,
  t,
  useSettings,
  useToast,
} from "../../kit";
import { EventTypeBadge, calendarApi, localParts, reminderText, timeText } from "./parts.tsx";
import type { Event, OptionsReply } from "./types/index.ts";

export default function EventDetail() {
  const params = useParams();
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const settings = useSettings();
  const [asking, setAsking] = useState(false);
  const eventQuery = useQuery({
    queryKey: ["calendar", "event", params.id],
    queryFn: () => api.get<{ event: Event }>(`${calendarApi}/events/${params.id}`),
  });
  const options = useQuery({ queryKey: ["calendar", "options"], queryFn: () => api.get<OptionsReply>(`${calendarApi}/options`) });
  if (eventQuery.isPending || options.isPending) return <Loading />;
  if (eventQuery.error) return <ErrorBox error={eventQuery.error} retry={() => void eventQuery.refetch()} />;
  const event = eventQuery.data.event;
  const data = options.data;
  const project = data?.projects.find((p) => p.id === event.projectId);
  const task = data?.tasks.find((t) => t.id === event.taskId);
  const clientName = data?.clients.find((c) => c.id === event.clientId);
  const sameDay = localParts(event.start, settings.timezone).date === localParts(event.end, settings.timezone).date;
  const seconds = Math.max(0, Math.round((Date.parse(event.end) - Date.parse(event.start)) / 1000));
  const ruleEnd = event.recurrenceEndDate ? localParts(event.recurrenceEndDate, settings.timezone).date : "";

  const remove = async () => {
    await api.del(`${calendarApi}/events/${event.id}`);
    await client.invalidateQueries({ queryKey: ["calendar"] });
    toast(t("Event deleted successfully"));
    await navigate("/calendar");
  };

  const items: [string, React.ReactNode][] = [
    [
      t("Date & Time"),
      event.allDay ? (
        <span>
          <DateText value={localParts(event.start, settings.timezone).date} />
          {!sameDay && (
            <>
              {" – "}
              <DateText value={localParts(event.end, settings.timezone).date} />
            </>
          )}{" "}
          <Badge tone="info">{t("All Day")}</Badge>
        </span>
      ) : (
        <span>
          <DateText value={event.start} />
          {" – "}
          {sameDay ? <span data-fmt="">{timeText(event.end, settings)}</span> : <DateText value={event.end} />}
        </span>
      ),
    ],
    [t("Duration"), <Hours seconds={seconds} />],
    [t("Type"), <EventTypeBadge type={event.eventType} />],
  ];
  if (event.isPrivate) items.push([t("Privacy"), <Badge tone="neutral">{t("Private")}</Badge>]);
  if (event.description) {
    items.push([
      t("Description"),
      <span className="richtext" style={{ whiteSpace: "pre-wrap" }}>
        <Data>{event.description}</Data>
      </span>,
    ]);
  }
  if (event.location) items.push([t("Location"), <Data>{event.location}</Data>]);
  if (project) {
    items.push([
      t("Project"),
      <Link to={`/projects/${project.id}`}>
        <Data>{project.name}</Data>
      </Link>,
    ]);
  }
  if (task) {
    items.push([
      t("Task"),
      <Link to={`/tasks/${task.id}`}>
        <Data>{task.name}</Data>
      </Link>,
    ]);
  }
  if (clientName) {
    items.push([
      t("Client"),
      <Link to={`/clients/${clientName.id}`}>
        <Data>{clientName.name}</Data>
      </Link>,
    ]);
  }
  if (event.reminderMinutes !== null) items.push([t("Reminder"), reminderText(event.reminderMinutes)]);
  if (event.isRecurring) {
    items.push([
      t("Recurring"),
      <span>
        {event.recurrenceRule ? <Data>{event.recurrenceRule}</Data> : t("Yes")}
        {ruleEnd && (
          <>
            {" "}
            <span className="muted">
              {t("Until")}: <DateText value={ruleEnd} />
            </span>
          </>
        )}
      </span>,
    ]);
  }
  items.push([t("Created"), <DateText value={event.createdAt} />]);
  items.push([t("Last Updated"), <DateText value={event.updatedAt} />]);

  return (
    <Stack gap="large">
      <PageHead
        title={event.title}
        raw
        sub={event.location ? <Data>{event.location}</Data> : undefined}
        back={{ to: "/calendar", label: t("Back to Calendar") }}
        actions={
          <>
            <LinkButton to={`/calendar/${event.id}/edit`} variant="primary">
              {t("Edit")}
            </LinkButton>
            <Button variant="danger" onClick={() => setAsking(true)}>
              {t("Delete")}
            </Button>
          </>
        }
      />
      <Card>
        <Facts items={items} />
      </Card>
      <ConfirmDelete
        open={asking}
        title={t("Delete Event")}
        lost={t("This event will be deleted. This cannot be undone.")}
        label={t("Delete")}
        onClose={() => setAsking(false)}
        onDelete={remove}
      />
    </Stack>
  );
}
