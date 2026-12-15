// What the window knows, and the actions that change it.

import { api, type Preset, type Property, type Settings, type SettingsView, type Snapshot } from "./api";

export interface Toast {
  id: number;
  kind: "error" | "info";
  text: string;
}

const EMPTY: Snapshot = {
  status: "disconnected",
  demo: false,
  model: "",
  link: "",
  properties: [],
  controls: [],
  error: null,
};

export const app = $state({
  ready: false,
  snapshot: EMPTY,
  presets: [] as Preset[],
  settings: null as SettingsView | null,
  /** Codes of settings with a change in flight. */
  busy: {} as Record<number, boolean>,
  /** Name of the action in flight, e.g. "record" or "preset:Evening". */
  working: null as string | null,
  toasts: [] as Toast[],
});

let nextToast = 1;

export function toast(text: string, kind: Toast["kind"] = "info") {
  const id = nextToast++;
  app.toasts.push({ id, kind, text });
  setTimeout(() => dismiss(id), kind === "error" ? 7000 : 4000);
}

export function dismiss(id: number) {
  const at = app.toasts.findIndex((t) => t.id === id);
  if (at >= 0) app.toasts.splice(at, 1);
}

function fail(error: unknown) {
  toast(typeof error === "string" ? error : String((error as Error)?.message ?? error), "error");
}

export async function start() {
  await api.onSnapshot((snapshot) => (app.snapshot = snapshot));
  try {
    [app.snapshot, app.presets, app.settings] = await Promise.all([
      api.snapshot(),
      api.presets(),
      api.settings(),
    ]);
  } catch (error) {
    fail(error);
  }
  app.ready = true;
}

export function prop(key: string): Property | undefined {
  return app.snapshot.properties.find((p) => p.key === key);
}

export function has(control: string): boolean {
  return app.snapshot.controls.includes(control);
}

/** Run an action that locks one setting while it is in flight. */
async function change(p: Property, action: () => Promise<{ reached: boolean; text: string }>, wanted?: string) {
  if (app.busy[p.code]) return;
  app.busy[p.code] = true;
  try {
    const result = await action();
    if (!result.reached && wanted !== undefined) {
      toast(`${p.name} stopped at ${result.text}. The camera would not go to ${wanted} in its current mode.`);
    }
  } catch (error) {
    fail(error);
  } finally {
    delete app.busy[p.code];
  }
}

export function setValue(p: Property, value: number) {
  const wanted = p.options.find((o) => o.value === value)?.label ?? String(value);
  return change(p, () => api.set(p.code, value), wanted);
}

export function nudge(p: Property, notches: number) {
  return change(p, () => api.nudge(p.code, notches));
}

/** Run a one-off action, showing it as in progress under `name`. */
export async function act<T>(name: string, action: () => Promise<T>): Promise<T | undefined> {
  if (app.working) return undefined;
  app.working = name;
  try {
    return await action();
  } catch (error) {
    fail(error);
    return undefined;
  } finally {
    app.working = null;
  }
}

export const connect = (id?: string) => act("connect", () => api.connect(id));
export const disconnect = () => act("connect", () => api.disconnect());

export const toggleRecording = () => act("record", () => api.toggleMovie());

export async function takeStill() {
  const saved = await act("still", () => api.captureStill());
  if (saved === undefined) return;
  toast(saved.length ? `Saved ${saved.join(", ")}` : "Still taken. It is on the camera's card.");
}

export async function button(key: string, down: boolean) {
  try {
    await api.button(key, down);
  } catch (error) {
    fail(error);
  }
}

export async function focusNudge(amount: number) {
  try {
    await api.focusNudge(amount);
  } catch (error) {
    fail(error);
  }
}

export async function savePreset(name: string) {
  const presets = await act("preset:save", () => api.savePreset(name));
  if (presets) {
    app.presets = presets;
    toast(`Saved preset "${name.trim()}".`);
  }
  return presets !== undefined;
}

export async function applyPreset(name: string) {
  const notes = await act(`preset:${name}`, () => api.applyPreset(name));
  if (notes === undefined) return;
  if (notes.length) toast(`"${name}" applied, except: ${notes.join("; ")}.`);
}

export async function deletePreset(name: string) {
  const presets = await act("preset:delete", () => api.deletePreset(name));
  if (presets) app.presets = presets;
}

export async function updateSettings(patch: Partial<Settings>) {
  if (!app.settings) return;
  const { effectiveCaptureDir: _, ...current } = app.settings;
  try {
    app.settings = await api.updateSettings({ ...current, ...patch });
  } catch (error) {
    fail(error);
  }
}
