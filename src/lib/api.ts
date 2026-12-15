// The Rust side of the app, as the window sees it.

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

export interface Choice {
  value: number;
  label: string;
}

export interface Range {
  min: number;
  max: number;
  step: number;
}

export interface Property {
  code: number;
  key: string;
  name: string;
  group: "exposure" | "color" | "focus" | "image" | "status" | "control" | "other";
  value: number | null;
  text: string;
  /** The camera accepts a change right now. */
  enabled: boolean;
  /** The setting can be changed at all. */
  writable: boolean;
  /** Changed by notching up and down. */
  stepped: boolean;
  options: Choice[];
  range: Range | null;
}

export interface Snapshot {
  status: "disconnected" | "connected";
  demo: boolean;
  model: string;
  link: string;
  properties: Property[];
  controls: string[];
  error: string | null;
}

export interface SetResult {
  reached: boolean;
  text: string;
}

export interface PresetValue {
  key: string;
  value: number;
  label: string;
}

export interface Preset {
  name: string;
  values: PresetValue[];
}

export interface Settings {
  autoConnect: boolean;
  pollMs: number;
  alwaysOnTop: boolean;
  captureDir: string;
}

export interface SettingsView extends Settings {
  effectiveCaptureDir: string;
}

export const DEMO_ID = "demo";

export const api = {
  snapshot: () => invoke<Snapshot>("get_snapshot"),
  onSnapshot: (handler: (snapshot: Snapshot) => void) =>
    listen<Snapshot>("camera", (event) => handler(event.payload)),
  connect: (id?: string) => invoke<void>("connect", { id: id ?? null }),
  disconnect: () => invoke<void>("disconnect"),
  set: (code: number, value: number) => invoke<SetResult>("set_property", { code, value }),
  nudge: (code: number, notches: number) => invoke<SetResult>("nudge_property", { code, notches }),
  button: (key: string, down: boolean) => invoke<void>("press_button", { key, down }),
  toggleMovie: () => invoke<boolean>("toggle_movie"),
  focusNudge: (amount: number) => invoke<void>("focus_nudge", { amount }),
  captureStill: () => invoke<string[]>("capture_still"),
  presets: () => invoke<Preset[]>("list_presets"),
  savePreset: (name: string) => invoke<Preset[]>("save_preset", { name }),
  applyPreset: (name: string) => invoke<string[]>("apply_preset", { name }),
  deletePreset: (name: string) => invoke<Preset[]>("delete_preset", { name }),
  settings: () => invoke<SettingsView>("get_settings"),
  updateSettings: (settings: Settings) => invoke<SettingsView>("update_settings", { settings }),
};
