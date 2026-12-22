/** State of a digital channel */
export type Bit = 0 | 1;

export interface LightConfig {
  id: string;
  name: string;
  area: string | null;
  output: number;
  /** Input with the push button of the light */
  input: number | null;
}

export interface Light extends LightConfig {
  on: boolean;
}

/** The server has rejected a setting of a device. */
export class InvalidSetting extends Error {
  constructor(
    readonly field: string,
    readonly code: string,
    message: string,
  ) {
    super(message);
  }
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
  return send("PUT", `/api/v1/io/input/${number}`, value);
}

/** Turns a light on or off. The new state arrives through `followState`. */
export function setLight(id: string, on: boolean): Promise<void> {
  return send("PUT", lightUrl(id), { on });
}

/** Adds a light. The new list arrives through `followState`. */
export function addLight(light: LightConfig): Promise<void> {
  return send("POST", "/api/v1/lights", light);
}

/** Replaces the configuration of a light, which may include its `id`. */
export function updateLight(id: string, light: LightConfig): Promise<void> {
  return send("PUT", `${lightUrl(id)}/config`, light);
}

export function deleteLight(id: string): Promise<void> {
  return send("DELETE", lightUrl(id));
}

function lightUrl(id: string): string {
  return `/api/v1/lights/${encodeURIComponent(id)}`;
}

async function send(
  method: string,
  url: string,
  body?: unknown,
): Promise<void> {
  const response = await fetch(url, {
    method,
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(body),
  });
  if (!response.ok) {
    if (response.headers.get("Content-Type") === "application/json") {
      const { field, code, message } = await response.json();
      throw new InvalidSetting(field, code, message);
    }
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
