// One chat channel.
import type { WalkOffice } from "../../app/walk-kit.ts";

export async function seed(o: WalkOffice) {
  const id = await o.make("the channel", "/api/chat/channels", { name: "Walk channel", description: "Made by the walk." }, "channel", "id");
  o.sample("/chat/channels/1", id);
}
