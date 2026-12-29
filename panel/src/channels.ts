import type { Device } from "./api";

/** Channel of a device */
export interface UsedChannel {
  number: number;
  /** Movement that the channel controls. Only channels of a cover have it. */
  direction?: "opening" | "closing";
}

/** Returns the outputs of a device. */
export function outputsOf(device: Device): UsedChannel[] {
  if (device.class !== "cover") return [{ number: device.output }];
  return [
    { number: device.output_open, direction: "opening" },
    { number: device.output_close, direction: "closing" },
  ];
}

/** Returns the inputs with the push buttons of a device. */
export function inputsOf(device: Device): UsedChannel[] {
  switch (device.class) {
    case "light":
      return device.input === null ? [] : [{ number: device.input }];
    case "switch":
      return [];
    case "cover":
      // A cover has both buttons or none.
      if (device.input_open === null || device.input_close === null) return [];
      return [
        { number: device.input_open, direction: "opening" },
        { number: device.input_close, direction: "closing" },
      ];
  }
}
