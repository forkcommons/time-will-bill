// A calendar connection (nothing is called: it does not sync by itself).
import type { WalkOffice } from "../../app/walk-kit.ts";

export async function seed(o: WalkOffice) {
  const id = await o.make("the CalDAV connection", "/api/v1/calendar-integrations/caldav", {
    server_url: "https://caldav.example.test/dav/",
    calendar_url: "https://caldav.example.test/dav/walk/Calendar/",
    calendar_name: "Walk calendar",
    username: "walk-user",
    password: "walk-password",
    auto_sync: false,
  }, "integration", "id");
  o.sample("/calendar/integrations/1", id);
}
