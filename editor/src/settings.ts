// The Settings dialog, behind the gear on the Profiles page.
//
// What belongs to the PC rather than to any profile: the window's theme and
// the key or controller button held to swap pages, both kept in
// settings.json, and the two
// things on this page that are not about one profile, Import and Manage
// Converter, moved here to keep the header short. Laid out like converter.ts.

import {
  biosTarget,
  boardAdd,
  boardPortForget,
  boardRemove,
  boardRemovePlan,
  boardsList,
  controllerCapture,
  controllerCaptureCancel,
  listModules,
  listSignals,
  settingsRead,
  settingsSave,
  sketchAdd,
  sketchPorts,
} from "./api";
import { confirmAction } from "./confirm";
import { signalPicker } from "./typeahead";
import type {
  BiosTarget,
  BoardsView,
  ControllerButton,
  ModifierKey,
  ModuleChoice,
  PageModifier,
  Settings,
  SettingsView,
  SignalView,
  SketchOutput,
  SketchPort,
  Theme,
} from "./types";

/**
 * What the dialog closed on: nothing, one of the dialogs it hands on to, or
 * "boards" when boards were added or removed and the device list is stale.
 */
export type SettingsExit = null | "import" | "converter" | "boards";

/** Draw the window in a theme. System leaves it to Windows, as the stylesheet always did. */
export function applyTheme(theme: Theme): void {
  if (theme === "system") document.documentElement.removeAttribute("data-theme");
  else document.documentElement.dataset.theme = theme;
}

/** Read the settings and draw the window in their theme, before the first screen. */
export async function loadTheme(): Promise<void> {
  try {
    applyTheme((await settingsRead()).theme);
  } catch {
    // The window follows Windows, as it did before there was a choice.
  }
}

/** A labelled dropdown, as the pickers lay one out. */
function choice<T extends string>(
  label: string,
  options: [T, string][],
  value: T,
): [HTMLLabelElement, HTMLSelectElement] {
  const field = document.createElement("label");
  field.className = "field";
  field.append(label);
  const select = document.createElement("select");
  for (const [v, text] of options) {
    const option = document.createElement("option");
    option.value = v;
    option.textContent = text;
    select.append(option);
  }
  select.value = value;
  field.append(select);
  return [field, select];
}

function note(text: string): HTMLParagraphElement {
  const p = document.createElement("p");
  p.className = "meta";
  p.textContent = text;
  return p;
}

/**
 * Open the dialog. Resolves once it is closed, with the dialog to open next
 * if Import or Manage Converter was pressed.
 *
 * A change is saved as it is made, so there is no Save to forget: the theme
 * shows at once, and a running converter picks up the modifier within about a
 * second, as it picks up a saved profile.
 */
export function showSettings(): Promise<SettingsExit> {
  return new Promise((resolve) => {
    void settingsRead().then(
      (view) => open(view, view.problem, resolve),
      (e) =>
        open(
          {
            page_modifier: "ctrl",
            theme: "system",
            problem: String(e),
            modifier_missing: false,
            dev: false,
          },
          String(e),
          resolve,
        ),
    );
  });
}

/** The dropdown's value for a modifier: the key's name, or "button". */
function modifierChoice(m: PageModifier): ModifierKey | "button" {
  return typeof m === "string" ? m : "button";
}

function buttonText(b: ControllerButton): string {
  return `${b.name} button ${b.button}`;
}

function missingText(b: ControllerButton): string {
  return `${b.name} not found. Page swapping is disabled until it's back or another modifier is selected.`;
}

const KEY_NOTE =
  "Hold it alone: with a second modifier held too, the press is left to DCS and nothing swaps. DCS still sees every press, so leave the combination you pick unbound in DCS, or one press will swap the page and do whatever it is bound to.";

const BUTTON_NOTE =
  "Pick the button you set as a modifier in DCS's controls, so DCS keeps it and a page key as a combination of their own, as it does Ctrl and a key. Hold it with no Ctrl, Shift or Alt. Its number is the one DCS gives it. A button DCS binds to something else does that too, on every swap.";

function open(
  current: SettingsView,
  problem: string | null | undefined,
  resolve: (exit: SettingsExit) => void,
): void {
  const settings: Settings = { page_modifier: current.page_modifier, theme: current.theme };
  const dialog = document.createElement("dialog");
  dialog.className = "picker confirm settings";

  const h2 = document.createElement("h2");
  h2.textContent = "Settings";
  dialog.append(h2);

  const state = note("");
  if (problem) {
    state.textContent = `The settings file could not be read, so these are the defaults. Changing one writes a new file. ${problem}`;
    state.classList.add("bad");
  }
  dialog.append(state);

  const save = (): void => {
    state.textContent = "";
    state.classList.remove("bad");
    void settingsSave(settings).catch((e: unknown) => {
      state.textContent = e instanceof Error ? e.message : String(e);
      state.classList.add("bad");
    });
  };

  const [themeField, theme] = choice<Theme>(
    "Appearance",
    [
      ["system", "Follow Windows"],
      ["light", "Light"],
      ["dark", "Dark"],
    ],
    settings.theme,
  );
  theme.addEventListener("change", () => {
    settings.theme = theme.value as Theme;
    applyTheme(settings.theme);
    save();
  });
  dialog.append(themeField);

  const [modifierField, modifier] = choice<ModifierKey | "button">(
    "Page keys",
    [
      ["ctrl", "Ctrl + page key"],
      ["shift", "Shift + page key"],
      ["alt", "Alt + page key"],
      ["button", "Controller button + page key..."],
    ],
    modifierChoice(settings.page_modifier),
  );
  const buttonOption = modifier.querySelector<HTMLOptionElement>('option[value="button"]')!;
  const missing = note("");
  missing.classList.add("bad");
  const modifierNote = note("");
  const another = document.createElement("button");
  another.textContent = "Press another button...";
  const anotherRow = document.createElement("div");
  anotherRow.append(another);

  // What the dropdown, its notes and Press another say for the setting now.
  const showModifier = (): void => {
    const m = settings.page_modifier;
    buttonOption.textContent =
      typeof m === "string" ? "Controller button + page key..." : `${buttonText(m)} + page key`;
    modifier.value = modifierChoice(m);
    modifierNote.textContent = typeof m === "string" ? KEY_NOTE : BUTTON_NOTE;
    anotherRow.hidden = typeof m === "string";
  };
  showModifier();
  const pm = settings.page_modifier;
  missing.hidden = !(current.modifier_missing && typeof pm !== "string");
  if (!missing.hidden && typeof pm !== "string") missing.textContent = missingText(pm);

  let waiting = false;
  // Wait for a button on any controller. Nothing pressed in time leaves the
  // modifier as it was.
  const capture = async (): Promise<void> => {
    if (waiting) return;
    waiting = true;
    modifier.disabled = true;
    another.disabled = true;
    modifierNote.textContent =
      "Press the button to hold with page keys, on any controller. Waiting 10 seconds...";
    let pressed: ControllerButton | null = null;
    let failed: string | null = null;
    try {
      pressed = await controllerCapture();
    } catch (e) {
      failed = e instanceof Error ? e.message : String(e);
    }
    waiting = false;
    if (done) return;
    modifier.disabled = false;
    another.disabled = false;
    if (pressed) {
      settings.page_modifier = pressed;
      missing.hidden = true;
      save();
    }
    showModifier();
    if (!pressed) {
      modifierNote.textContent =
        failed ?? "No button was pressed, so the page modifier is unchanged.";
    }
  };

  modifier.addEventListener("change", () => {
    if (modifier.value === "button") {
      void capture();
      return;
    }
    settings.page_modifier = modifier.value as ModifierKey;
    missing.hidden = true;
    showModifier();
    save();
  });
  another.addEventListener("click", () => void capture());
  dialog.append(modifierField, missing, modifierNote, anotherRow);

  // Development checkouts only, until a board has been flown.
  let boardsChanged = false;
  if (current.dev) {
    dialog.append(
      boardsSection(() => {
        boardsChanged = true;
      }),
    );
  }

  const importButton = document.createElement("button");
  importButton.textContent = "Import profile...";
  const converterButton = document.createElement("button");
  converterButton.textContent = "Manage Converter...";
  const close = document.createElement("button");
  close.className = "primary";
  close.textContent = "Close";

  // The two hand-offs to the left, Close alone on the right where every
  // dialog's action sits.
  const actions = document.createElement("div");
  actions.className = "actions";
  actions.append(importButton, converterButton, close);
  dialog.append(actions);

  let done = false;
  const finish = (exit: SettingsExit): void => {
    if (done) return;
    done = true;
    if (waiting) void controllerCaptureCancel();
    dialog.close();
    dialog.remove();
    resolve(exit);
  };

  close.addEventListener("click", () => finish(boardsChanged ? "boards" : null));
  importButton.addEventListener("click", () => finish("import"));
  converterButton.addEventListener("click", () => finish("converter"));
  dialog.addEventListener("close", () => finish(boardsChanged ? "boards" : null));
  dialog.addEventListener("click", (e) => {
    if (e.target !== dialog) return;
    const r = dialog.getBoundingClientRect();
    const inside =
      e.clientX >= r.left && e.clientX <= r.right && e.clientY >= r.top && e.clientY <= r.bottom;
    if (!inside) finish(boardsChanged ? "boards" : null);
  });

  document.body.append(dialog);
  dialog.showModal();
  close.focus();
}

const BOARDS_NOTE =
  "Development only. Adding asks the board what it has, which resets a serial board, and keeps what it said. A serial port is allowed for the converter as it is added.";

/**
 * Boards the user adds: where one could be, and those added. Two kinds: a
 * board that describes itself, asked what it has, and one running a stock
 * DCS-BIOS sketch, declared light by light.
 */
function boardsSection(changed: () => void): HTMLDivElement {
  const section = document.createElement("div");
  const [kindField, kind] = choice<"dsc" | "sketch">(
    "Boards (development)",
    [
      ["dsc", "Board that describes itself (DscDevice)"],
      ["sketch", "DCS-BIOS Arduino sketch"],
    ],
    "dsc",
  );
  const [field, place] = choice<string>("Place", [], "");
  const add = document.createElement("button");
  add.textContent = "Add board";
  const forget = document.createElement("button");
  forget.textContent = "Forget port";
  const buttons = document.createElement("div");
  buttons.append(add, forget);
  const dsc = document.createElement("div");
  dsc.append(field, buttons, note(BOARDS_NOTE));
  const status = note("");
  const saved = document.createElement("div");
  const sketch = sketchForm(
    (text, bad) => say(text, bad),
    () => {
      changed();
      void refresh();
    },
  );
  sketch.node.hidden = true;
  section.append(kindField, dsc, sketch.node, status, saved);
  kind.addEventListener("change", () => {
    const isSketch = kind.value === "sketch";
    dsc.hidden = isSketch;
    sketch.node.hidden = !isSketch;
    say("");
    if (isSketch) sketch.show();
  });

  let view: BoardsView = { places: [], saved: [] };

  const say = (text: string, bad = false): void => {
    status.textContent = text;
    status.classList.toggle("bad", bad);
  };

  const draw = (): void => {
    const was = place.value;
    place.replaceChildren();
    for (const p of view.places) {
      const option = document.createElement("option");
      option.value = p.place;
      const where = p.serial ? p.place : "HID";
      option.textContent = `${where}${p.what ? ` ${p.what}` : ""}${p.allowed ? " (allowed)" : ""}`;
      place.append(option);
    }
    if (view.places.some((p) => p.place === was)) place.value = was;
    const chosen = view.places.find((p) => p.place === place.value);
    add.disabled = !chosen;
    forget.hidden = !chosen?.allowed;
    saved.replaceChildren();
    for (const b of view.saved) {
      const row = document.createElement("div");
      const text = note(
        `${b.display_name}, ${b.lamps} lamps${b.port ? `, on ${b.port}` : ""}${
          b.missing
            ? `. ${b.port} is not plugged in; if the board's cable moved to another USB socket, add it again on its new port.`
            : ""
        }`,
      );
      const remove = document.createElement("button");
      remove.className = "small";
      remove.textContent = "Remove";
      remove.addEventListener("click", () => void removeBoard(b.key, b.display_name));
      row.append(text, remove);
      saved.append(row);
    }
  };

  // Profiles that bind the board lose those rows first, so none is left
  // naming a device that is gone; asked about by name beforehand.
  const removeBoard = async (key: string, name: string): Promise<void> => {
    try {
      const profiles = await boardRemovePlan(key);
      if (profiles.length > 0) {
        const ok = await confirmAction(
          `Remove ${name}?\n\nIts lamps and screens come out of these profiles:\n${profiles.join("\n")}\n\nAdding the board again does not bring them back.`,
          "Remove",
          profiles,
        );
        if (!ok) return;
      }
      const touched = await boardRemove(key);
      changed();
      say(
        touched.length > 0
          ? `${name} removed, and taken out of ${touched.join(", ")}.`
          : `${name} removed.`,
      );
      await refresh();
    } catch (e) {
      say(String(e), true);
    }
  };

  const refresh = async (): Promise<void> => {
    try {
      view = await boardsList();
      draw();
    } catch (e) {
      say(String(e), true);
    }
  };

  place.addEventListener("change", draw);
  add.addEventListener("click", () => {
    const chosen = place.value;
    add.disabled = true;
    say(`Asking ${chosen.startsWith("COM") ? chosen : "the board"}...`);
    void boardAdd(chosen).then(
      (b) => {
        changed();
        say(
          b.replaced
            ? `${b.display_name} was already added; its lamps were updated, ${b.lamps} lamps. If this is a second board, give it its own unit in its sketch.`
            : `${b.display_name} added, ${b.lamps} lamps.`,
        );
        void refresh();
      },
      (e: unknown) => {
        say(String(e), true);
        add.disabled = false;
      },
    );
  });
  forget.addEventListener("click", () => {
    void boardPortForget(place.value).then(
      () => {
        say(`${place.value} is no longer opened by the converter.`);
        void refresh();
      },
      (e: unknown) => say(String(e), true),
    );
  });

  void refresh();
  return section;
}

const SKETCH_NOTE =
  "A DCS-BIOS sketch cannot say what it has, so each light is declared here: the DCS-BIOS output its sketch was built to read. Close DCSBIOSBridge, or take this port out of it: only one program can hold a COM port.";

/** A number typed as 0x hex or decimal; NaN for anything else. */
function typedNumber(text: string): number {
  const t = text.trim();
  if (/^0x[0-9a-f]+$/i.test(t)) return parseInt(t.slice(2), 16);
  if (/^\d+$/.test(t)) return parseInt(t, 10);
  return NaN;
}

const hex = (n: number): string => `0x${n.toString(16).toUpperCase().padStart(4, "0")}`;

/** A labelled text input, as the dialog lays one out. */
function textField(label: string, placeholder = ""): [HTMLLabelElement, HTMLInputElement] {
  const field = document.createElement("label");
  field.className = "field";
  field.append(label);
  const input = document.createElement("input");
  input.type = "text";
  input.spellcheck = false;
  input.autocomplete = "off";
  input.placeholder = placeholder;
  field.append(input);
  return [field, input];
}

/** One light being declared, and how to read it back. */
interface LightRow {
  node: HTMLElement;
  module: () => string;
  /** The output, or why it cannot be one yet. */
  read: () => SketchOutput | string;
}

/**
 * Adding a board running a DCS-BIOS Arduino sketch: the port it is on, a
 * name, and each light it has, picked from any aircraft's catalogue so the
 * address comes prefilled, or typed as a raw address. Nothing opens the port.
 */
function sketchForm(
  say: (text: string, bad?: boolean) => void,
  added: () => void,
): { node: HTMLDivElement; show: () => void } {
  const node = document.createElement("div");
  const [portField, port] = choice<string>("Port", [], "");
  const [nameField, name] = textField("Name", "as the profile page will list it");
  const lights = document.createElement("div");
  const more = document.createElement("button");
  more.className = "add";
  more.textContent = "+ light";
  const add = document.createElement("button");
  add.textContent = "Add board";
  node.append(portField, nameField, note(SKETCH_NOTE), lights, more, add);

  let ports: SketchPort[] = [];
  let modules: ModuleChoice[] | null = null;
  const signals = new Map<string, Promise<SignalView[]>>();
  const rows: LightRow[] = [];
  // Filled from the port until the user types a name of their own.
  let named = false;

  const signalsOf = (module: string): Promise<SignalView[]> => {
    let got = signals.get(module);
    if (!got) {
      got = listSignals(module).catch((e: unknown) => {
        signals.delete(module);
        throw e;
      });
      signals.set(module, got);
    }
    return got;
  };

  const drawPorts = (): void => {
    const was = port.value;
    port.replaceChildren();
    for (const p of ports) {
      const option = document.createElement("option");
      option.value = p.place;
      option.textContent = `${p.place}${p.what ? ` ${p.what}` : ""}${
        p.taken_by ? ` (${p.taken_by})` : ""
      }`;
      option.disabled = p.taken_by !== null;
      port.append(option);
    }
    const free = ports.filter((p) => !p.taken_by);
    port.value = free.some((p) => p.place === was) ? was : (free[0]?.place ?? "");
    if (!named) name.value = ports.find((p) => p.place === port.value)?.what ?? "";
    add.disabled = !port.value || rows.length === 0;
  };

  const newRow = (): LightRow => {
    const box = document.createElement("div");
    box.className = "sketch-light";
    const [labelField, label] = textField("Light", "as printed on the panel");
    const from = rows[rows.length - 1]?.module() ?? "";
    const [moduleField, module] = choice<string>(
      "Aircraft",
      [["", "Raw address"], ...(modules ?? []).map((m): [string, string] => [m.key, m.key])],
      from,
    );
    const pickerSlot = document.createElement("div");
    const [addressField, address] = textField("Address", "0x7546");
    const [maskField, mask] = textField("Mask", "0xFFFF");
    const [shiftField, shift] = textField("Shift", "0");
    mask.value = "0xFFFF";
    shift.value = "0";
    const where = document.createElement("div");
    where.className = "sketch-where";
    where.append(addressField, maskField, shiftField);
    const backlightBox = document.createElement("input");
    backlightBox.type = "checkbox";
    const backlight = document.createElement("label");
    backlight.className = "meta";
    backlight.append(backlightBox, " Backlight: dims with the panel's other backlights");
    const drop = document.createElement("button");
    drop.className = "icon danger";
    drop.title = "Remove this light";
    drop.textContent = "×";
    const head = document.createElement("div");
    head.className = "sketch-head";
    head.append(labelField, drop);
    box.append(head, moduleField, pickerSlot, where, backlight);

    // What the pick filled in. Kept only while the address still matches it,
    // so a hand-edited address is not saved under a signal it no longer is.
    let picked: BiosTarget | null = null;

    const drawPicker = (): void => {
      pickerSlot.replaceChildren();
      const m = module.value;
      if (!m) return;
      void signalsOf(m).then(
        (list) => {
          if (module.value !== m) return;
          pickerSlot.replaceChildren(
            signalPicker({
              signals: list.filter((s) => !s.text),
              value: picked?.module === m ? (picked.signal ?? "") : "",
              learn: false,
              onPick: (id) => {
                void biosTarget(m, id).then(
                  (t) => {
                    picked = t;
                    address.value = hex(t.address);
                    mask.value = hex(t.mask);
                    shift.value = String(t.shift);
                    if (!label.value.trim()) {
                      label.value = list.find((s) => s.id === id)?.description ?? id;
                    }
                    say(
                      `${id} is at ${hex(t.address)}, mask ${hex(t.mask)}, shift ${t.shift} in your DCS-BIOS. Check it against the sketch.`,
                    );
                  },
                  (e: unknown) => say(String(e), true),
                );
              },
            }),
          );
        },
        (e: unknown) => say(String(e), true),
      );
    };
    module.addEventListener("change", drawPicker);
    drawPicker();

    const row: LightRow = {
      node: box,
      module: () => module.value,
      read: () => {
        const n = rows.indexOf(row) + 1;
        const a = typedNumber(address.value);
        const k = typedNumber(mask.value);
        const s = typedNumber(shift.value);
        if (!(a >= 0 && a <= 0xffff))
          return `Light ${n}: the address is a number from 0 to 0xFFFF.`;
        if (!(k >= 0 && k <= 0xffff)) return `Light ${n}: the mask is a number from 0 to 0xFFFF.`;
        if (!(s >= 0 && s <= 15)) return `Light ${n}: the shift is a number from 0 to 15.`;
        const same = picked && picked.address === a && picked.mask === k && picked.shift === s;
        return {
          label: label.value,
          backlight: backlightBox.checked,
          target: same && picked ? picked : { address: a, mask: k, shift: s },
        };
      },
    };
    drop.addEventListener("click", () => {
      rows.splice(rows.indexOf(row), 1);
      box.remove();
      add.disabled = !port.value || rows.length === 0;
    });
    return row;
  };

  const addRow = async (): Promise<void> => {
    if (!modules) {
      try {
        modules = await listModules();
      } catch (e) {
        say(String(e), true);
        modules = [];
      }
    }
    const row = newRow();
    rows.push(row);
    lights.append(row.node);
    add.disabled = !port.value;
  };

  const loadPorts = async (): Promise<void> => {
    try {
      ports = await sketchPorts();
      drawPorts();
      if (ports.length === 0) say("No USB serial port is there. Plug the board in.", true);
    } catch (e) {
      say(String(e), true);
    }
  };

  name.addEventListener("input", () => {
    named = name.value.trim() !== "";
  });
  port.addEventListener("change", drawPorts);
  more.addEventListener("click", () => void addRow());
  add.addEventListener("click", () => {
    const outputs: SketchOutput[] = [];
    for (const row of rows) {
      const out = row.read();
      if (typeof out === "string") {
        say(out, true);
        return;
      }
      outputs.push(out);
    }
    add.disabled = true;
    void sketchAdd(name.value, port.value, outputs).then(
      (b) => {
        say(
          `${b.display_name} added, ${b.lamps} ${b.lamps === 1 ? "light" : "lights"}. Bind them in each profile, where it is listed under Active User Devices.`,
        );
        rows.splice(0).forEach((r) => r.node.remove());
        named = false;
        added();
        void loadPorts();
      },
      (e: unknown) => {
        say(String(e), true);
        add.disabled = false;
      },
    );
  });

  add.disabled = true;
  return {
    node,
    show: () => {
      void loadPorts();
      if (rows.length === 0) void addRow();
    },
  };
}
