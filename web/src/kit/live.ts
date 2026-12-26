// Live updates (server-sent events at /api/v1/live). One connection for the whole program.
import { useEffect, useRef } from "react";

export interface LiveEvent {
  event: string;
  data: unknown;
}
type Listener = (event: LiveEvent) => void;

const listeners = new Set<Listener>();
let source: EventSource | null = null;

function open() {
  if (source || typeof EventSource === "undefined") return;
  source = new EventSource("/api/v1/live");
  source.onmessage = (message) => {
    try {
      const event = JSON.parse(String(message.data)) as LiveEvent;
      listeners.forEach((listener) => listener(event));
    } catch {
      // A message that is not JSON is a sign of life only.
    }
  };
}

export function closeLive() {
  source?.close();
  source = null;
}

/** useLive("invoice.", reload) calls reload for every event whose name starts with "invoice.". */
export function useLive(prefix: string, onEvent: (event: LiveEvent) => void) {
  const handler = useRef(onEvent);
  useEffect(() => {
    handler.current = onEvent;
  });
  useEffect(() => {
    const listener: Listener = (e) => e.event.startsWith(prefix) && handler.current(e);
    listeners.add(listener);
    open();
    return () => {
      listeners.delete(listener);
      if (!listeners.size) closeLive();
    };
  }, [prefix]);
}
