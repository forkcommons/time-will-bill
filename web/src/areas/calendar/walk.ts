// One calendar event.
import type { WalkOffice } from "../../app/walk-kit.ts";

export async function seed(o: WalkOffice) {
  const id = await o.make("the event", "/api/v1/calendar/events", {
    title: "Team meeting",
    description: "Made by the walk.",
    start_time: "2026-03-04T09:00:00Z",
    end_time: "2026-03-04T10:00:00Z",
    event_type: "meeting",
    location: "Room 2",
    reminder_minutes: 15,
  }, "event", "id");
  o.sample("/calendar/1", id);
  o.sample("/calendar/1/edit", id);
}
