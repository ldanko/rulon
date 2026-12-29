/** State of a digital channel */
export type Bit = 0 | 1;

/** Channels of a module in one direction */
export interface Channels {
  /** Number of the first channel */
  first: number;
  count: number;
}

/** I/O module on the rail */
export interface IoModule {
  /** Place on the rail, counted from 1 */
  position: number;
  /** Code reported by the module, such as `0x8801` */
  type_code: string;
  inputs: Channels | null;
  outputs: Channels | null;
}

/** Settings that devices of every class have */
export interface DeviceConfig {
  id: string;
  name: string;
  area: string | null;
  /** False keeps the device off and blocks its control. */
  enabled: boolean;
  /** Text for the user, also with many lines */
  note: string | null;
}

/** Settings of devices with one output that is on or off */
export interface SingleOutputConfig extends DeviceConfig {
  output: number;
  /** Power that the device takes when it is on, without the multiplier */
  power_watts: number | null;
  /** Multiplier of the power, such as the number of bulbs. `null` means 1. */
  power_multiplier: number | null;
}

export interface LightConfig extends SingleOutputConfig {
  /** Input with the push button of the light */
  input: number | null;
  /**
   * Longest outage in minutes after which the light returns to its previous
   * state. It always returns with `null` and never with 0.
   */
  max_outage_minutes: number | null;
}

/**
 * Longest time in minutes that a switch may have (MAX_SWITCH_MINUTES in
 * rulon/src/config.rs)
 */
export const MAX_SWITCH_MINUTES = 23 * 60;

export interface SwitchConfig extends SingleOutputConfig {
  /** How long a request to turn on is valid. It has no end with `null`. */
  request_valid_minutes: number | null;
  /** Longest time on. New requests do not extend it. */
  max_on_minutes: number | null;
  /** How long the switch stays off after `max_on_minutes` */
  pause_minutes: number | null;
}

export interface CoverConfig extends DeviceConfig {
  output_open: number;
  output_close: number;
  /** Time of the whole way, with the turn of the slats */
  travel_open_seconds: number;
  travel_close_seconds: number;
  /** How much longer than the whole way the output stays on */
  travel_margin_seconds: number;
  /** Time of the turn of the slats. Both are `null` without slats. */
  tilt_open_seconds: number | null;
  tilt_close_seconds: number | null;
  /** Inputs with the push buttons. They are set together with `hold_ms`. */
  input_open: number | null;
  input_close: number | null;
  /** How long a button must be held to move the cover only until the release */
  hold_ms: number | null;
  /** Pause with both outputs off before a change of the direction */
  direction_pause_ms: number;
}

/** Configuration of a device in each class */
export interface Configs {
  light: LightConfig;
  switch: SwitchConfig;
  cover: CoverConfig;
}

export type DeviceClass = keyof Configs;

export interface Light extends LightConfig {
  class: "light";
  on: boolean;
}

export interface Switch extends SwitchConfig {
  class: "switch";
  on: boolean;
  /** When and why the switch turns off by itself. Times are in Unix seconds. */
  turns_off: { at: number; reason: "request_expired" | "limit" } | null;
  /** End of the pause after `max_on_minutes`, in Unix seconds */
  paused_until: number | null;
}

/** Movement of a cover. It is `stopped` also during the pause before one. */
export type Motion = "stopped" | "opening" | "closing";

export interface Cover extends CoverConfig {
  class: "cover";
  motion: Motion;
}

export type Device = Light | Switch | Cover;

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
  /** Receives all modules in their order on the rail. */
  onModules(modules: IoModule[]): void;
  /** Receives all inputs. The index is the channel number. */
  onInputs(inputs: Bit[]): void;
  /** Receives all outputs. The index is the channel number. */
  onOutputs(outputs: Bit[]): void;
  onLights(lights: Light[]): void;
  onSwitches(switches: Switch[]): void;
  onCovers(covers: Cover[]): void;
  onLost(): void;
}

/** Changes an input. The new state arrives through `followState`. */
export function setInput(number: number, value: Bit): Promise<void> {
  return send("PUT", `/api/v1/io/input/${number}`, value);
}

/** Turns a light on or off. The new state arrives through `followState`. */
export function setLight(id: string, on: boolean): Promise<void> {
  return send("PUT", deviceUrl("light", id), { on });
}

/**
 * Turns a switch on or off. The new state arrives through `followState`. The
 * server rejects turning on during a pause, unless the request overrides it.
 */
export function setSwitch(
  id: string,
  on: boolean,
  overridePause: boolean,
): Promise<void> {
  const request = { on, override_pause: overridePause };
  return send("PUT", deviceUrl("switch", id), request);
}

/**
 * Moves or stops a cover. The new state arrives through `followState`. The
 * server rejects a movement while the push buttons block it.
 */
export function controlCover(
  id: string,
  action: "open" | "close" | "stop",
): Promise<void> {
  return send("PUT", deviceUrl("cover", id), { action });
}

/** Adds a device. The new list arrives through `followState`. */
export function addDevice<C extends DeviceClass>(
  deviceClass: C,
  config: Configs[C],
): Promise<void> {
  return send("POST", CLASS_URLS[deviceClass], config);
}

/** Replaces the configuration of a device, which may include its `id`. */
export function updateDevice<C extends DeviceClass>(
  deviceClass: C,
  id: string,
  config: Configs[C],
): Promise<void> {
  return send("PUT", `${deviceUrl(deviceClass, id)}/config`, config);
}

export function deleteDevice(
  deviceClass: DeviceClass,
  id: string,
): Promise<void> {
  return send("DELETE", deviceUrl(deviceClass, id));
}

/** Address that returns the device file as a download */
export const DEVICE_FILE_URL = "/api/v1/devices.toml";

/**
 * Replaces all devices with those from the file. The new list arrives through
 * `followState`.
 */
export function replaceDeviceFile(file: File): Promise<void> {
  return request("PUT", DEVICE_FILE_URL, "application/toml", file);
}

const CLASS_URLS: Record<DeviceClass, string> = {
  light: "/api/v1/lights",
  switch: "/api/v1/switches",
  cover: "/api/v1/covers",
};

function deviceUrl(deviceClass: DeviceClass, id: string): string {
  return `${CLASS_URLS[deviceClass]}/${encodeURIComponent(id)}`;
}

function send(method: string, url: string, body?: unknown): Promise<void> {
  return request(method, url, "application/json", JSON.stringify(body));
}

async function request(
  method: string,
  url: string,
  contentType: string,
  body: BodyInit,
): Promise<void> {
  const response = await fetch(url, {
    method,
    headers: { "Content-Type": contentType },
    body,
  });
  if (!response.ok) {
    if (response.headers.get("Content-Type") === "application/json") {
      const { field, code, message } = await response.json();
      throw new InvalidSetting(field, code, message);
    }
    throw new Error(await response.text());
  }
}

// The server sends a ping every 5 seconds (PING_INTERVAL in
// rulon/src/http/api.rs). Two missed pings mean a lost connection.
const TIMEOUT_MS = 12_000;
// Delay before reconnecting after an error
const RETRY_MS = 2_000;

/**
 * Follows the state of modules, channels and devices and reconnects until the
 * returned function is called. A silent connection counts as lost, for example
 * after a power cut.
 */
export function followState(handlers: Handlers): () => void {
  let source: EventSource;
  let timer: number;

  function connect() {
    source = new EventSource("/api/v1/events");
    source.addEventListener("modules", (event) => {
      alive();
      handlers.onModules(JSON.parse(event.data));
    });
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
      const lights: Omit<Light, "class">[] = JSON.parse(event.data).lights;
      handlers.onLights(lights.map((light) => ({ ...light, class: "light" })));
    });
    source.addEventListener("switches", (event) => {
      alive();
      const switches: Omit<Switch, "class">[] = JSON.parse(event.data).switches;
      handlers.onSwitches(
        switches.map((state) => ({ ...state, class: "switch" })),
      );
    });
    source.addEventListener("covers", (event) => {
      alive();
      const covers: Omit<Cover, "class">[] = JSON.parse(event.data).covers;
      handlers.onCovers(covers.map((cover) => ({ ...cover, class: "cover" })));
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
