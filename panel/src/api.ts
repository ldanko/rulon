export interface Channel {
  number: number;
  value: boolean;
}

export interface Channels {
  inputs: Channel[];
  outputs: Channel[];
}

/** Changes an input. The new state arrives through `followChannels`. */
export async function setInput(number: number, value: boolean): Promise<void> {
  const response = await fetch(`/api/v1/inputs/${number}`, {
    method: "PUT",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ value }),
  });
  if (!response.ok) {
    throw new Error(await response.text());
  }
}

// The server sends an event at least every 5 seconds.
const TIMEOUT_MS = 12_000;
const RETRY_MS = 2_000;

/**
 * Follows the channel state and reconnects until the returned function is
 * called. A silent connection counts as lost, for example after a power cut.
 */
export function followChannels(
  onChannels: (channels: Channels) => void,
  onLost: () => void,
): () => void {
  let source: EventSource;
  let timer: number;

  function connect() {
    source = new EventSource("/api/v1/events");
    source.addEventListener("channels", (event) => {
      alive();
      onChannels(JSON.parse(event.data));
    });
    source.addEventListener("ping", alive);
    source.onerror = () => lost(RETRY_MS);
    alive();
  }

  function alive() {
    clearTimeout(timer);
    timer = setTimeout(() => lost(0), TIMEOUT_MS);
  }

  function lost(retryMs: number) {
    source.close();
    clearTimeout(timer);
    onLost();
    timer = setTimeout(connect, retryMs);
  }

  connect();
  return () => {
    source.close();
    clearTimeout(timer);
  };
}
