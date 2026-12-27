// The shared office that the walk makes, as the area walk.ts files see it.
export type WalkJson = { [key: string]: WalkJson } | WalkJson[] | string | number | boolean | null;

export interface WalkReply {
  status(): number;
  ok(): boolean;
  json(): Promise<WalkJson>;
}

export interface WalkOffice {
  /** Ids of the shared office rows (client, project, task, timeEntry, bill, payment, ...). */
  ids: Record<string, number | null>;
  /** The area name, put before each failure message. */
  area: string;
  post(path: string, body?: unknown): Promise<WalkReply>;
  put(path: string, body?: unknown): Promise<WalkReply>;
  patch(path: string, body?: unknown): Promise<WalkReply>;
  get(path: string): Promise<WalkReply>;
  del(path: string): Promise<WalkReply>;
  /** Reads a reply; a status outside `allowed` is a recorded failure and gives null. */
  need(reply: WalkReply, what: string, allowed?: number[]): Promise<WalkJson | null>;
  /** Gives the number at the path through the reply object, or null. */
  pick(body: WalkJson | null, ...keys: string[]): number | null;
  /** Records a seeding failure (the walk goes on and counts it). */
  fail(message: string): void;
}
