/** State of a digital channel */
export type Bit = 0 | 1;

export interface Light {
  id: string;
  name: string;
  area: string | null;
  on: boolean;
}

export interface Handlers {
  /** Receives all inputs. The index is the channel number. */
  onInputs(inputs: Bit[]): void;
  /** Receives all outputs. The index is the channel number. */
  onOutputs(outputs: Bit[]): void;
  onLights(lights: Light[]): void;
  onLost(): void;
}

/** Changes an input. The new state arrives through `followState`. */
export function setInput(number: number, value: Bit): Promise<void> {
  return put(`/api/v1/io/input/${number}`, value);
}

/** Turns a light on or off. The new state arrives through `followState`. */
export function setLight(id: string, on: boolean): Promise<void> {
  return put(`/api/v1/lights/${encodeURIComponent(id)}`, { on });
}

async function put(url: string, body: unknown): Promise<void> {
  const response = await fetch(url, {
    method: "PUT",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(body),
  });
  if (!response.ok) {
    throw new Error(await response.text());
  }
}

// The server sends a ping after 5 seconds without changes (PING_INTERVAL in
// rulon/src/http/api.rs). Two missed pings mean a lost connection.
const TIMEOUT_MS = 12_000;
// Delay before reconnecting after an error
const RETRY_MS = 2_000;

/**
 * Follows the state of channels and lights and reconnects until the returned
 * function is called. A silent connection counts as lost, for example after
 * a power cut.
 */
export function followState(handlers: Handlers): () => void {
  let source: EventSource;
  let timer: number;

  function connect() {
    source = new EventSource("/api/v1/events");
    source.addEventListener("input", (event) => {
      alive();
      handlers.onInputs(JSON.parse(event.data));
    });
    source.addEventListener("output", (event) => {
      alive();
      handlers.onOutputs(JSON.parse(event.data));
    });
    source.addEventListener("lights", (event) => {
      alive();
      handlers.onLights(JSON.parse(event.data).lights);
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
    handlers.onLost();
    timer = setTimeout(connect, retryMs);
  }

  connect();
  return () => {
    source.close();
    clearTimeout(timer);
  };
}
