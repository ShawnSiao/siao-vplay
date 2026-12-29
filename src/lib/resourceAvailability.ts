import type { LocalResourceCapabilityState } from "../types";

export function isCapabilityUsable(state: LocalResourceCapabilityState | null | undefined) {
  return state === "ready" || state === "update_available";
}
