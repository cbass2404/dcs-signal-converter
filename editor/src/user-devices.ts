// User devices, beside New profile on the Profiles page.
//
// Devices the user owns that this release does not ship: a board running a
// stock DCS-BIOS Arduino sketch, or a VIRPIL Controls device. Neither can say
// what it has, so its lights are declared here one by one. The dialog lists
// the devices added, each with a pencil to edit it and a trash can to remove
// it, and New device under the list. New and edit open a form for the
// device's type in the dialog, with Cancel and Save in a bar along its foot.

import {
  biosTarget,
  boardRemove,
  boardRemovePlan,
  boardSetup,
  boardsList,
  listModules,
  listSignals,
  sketchAdd,
  sketchCheck,
  sketchEdit,
  sketchPorts,
  virpilAdd,
  virpilCheck,
  virpilEdit,
  virpilSetup,
  virpilUnits,
} from "./api";
import { iconButton } from "./binding";
import { confirmAction } from "./confirm";
import { choice, note } from "./settings";
import { signalPicker } from "./typeahead";
import type {
  BiosTarget,
  BoardSetup,
  ModuleChoice,
  SavedBoard,
  SignalView,
  SketchOutput,
  SketchPort,
  VirpilBoard,
  VirpilLight,
  VirpilSetup,
  VirpilUnit,
} from "./types";

/** The types of device the dialog adds. */
type Kind = "sketch" | "virpil";

/** A device being edited, with the setup its form starts from. */
type Editing = { kind: "sketch"; setup: BoardSetup } | { kind: "virpil"; setup: VirpilSetup };

/**
 * Open the dialog. Resolves once it is closed: true when a board was added,
 * changed or removed, so the device list everything else read is stale.
 *
 * It does not close on a click outside it, unlike the smaller dialogs: a
 * board's lights take a while to declare, and a stray click would lose them.
 * Escape in the form is Cancel, back to the list.
 */
export function showUserDevices(): Promise<boolean> {
  return new Promise((resolve) => {
    const dialog = document.createElement("dialog");
    dialog.className = "picker user-devices";

    const h2 = document.createElement("h2");
    const body = document.createElement("div");
    const status = note("");
    const say = (text: string, bad = false): void => {
      status.textContent = text;
      status.classList.toggle("bad", bad);
    };
    const bar = document.createElement("div");
    bar.className = "actions bar";
    dialog.append(h2, body, status, bar);

    let changed = false;
    let inForm = false;
    // The type New device opens on: one with a device free to add.
    let preferred: Kind = "sketch";
    let done = false;
    const finish = (): void => {
      if (done) return;
      done = true;
      dialog.close();
      dialog.remove();
      resolve(changed);
    };

    const button = (text: string, cls = ""): HTMLButtonElement => {
      const b = document.createElement("button");
      b.textContent = text;
      if (cls) b.className = cls;
      return b;
    };

    const showList = (): void => {
      inForm = false;
      h2.textContent = "User devices";
      say("");
      const list = document.createElement("ul");
      list.className = "profiles";
      const add = button("New device");
      add.addEventListener("click", () => void showForm(null));
      // New device waits for a device plugged in that is not added yet, and
      // says why under it while it waits.
      add.disabled = true;
      const why = note("");
      why.classList.add("bad");
      why.hidden = true;
      body.replaceChildren(list, add, why);
      void Promise.all([sketchPorts(), virpilUnits()]).then(
        ([ports, units]) => {
          const freeSketch = ports.some((p) => !p.taken_key);
          const freeVirpil = units.some((u) => !u.taken_key);
          preferred = freeVirpil && !freeSketch ? "virpil" : "sketch";
          if (freeSketch || freeVirpil) {
            add.disabled = false;
            return;
          }
          why.textContent =
            ports.length + units.length > 0
              ? "Every device plugged in is already added."
              : "No USB serial board or VIRPIL device is plugged in.";
          why.hidden = false;
        },
        (e: unknown) => say(String(e), true),
      );
      const close = button("Close", "primary");
      close.addEventListener("click", finish);
      bar.replaceChildren(close);

      void boardsList().then(
        (boards) => {
          if (boards.length === 0) {
            list.replaceWith(note("No devices added yet."));
            return;
          }
          list.replaceChildren(...boards.map(boardRow));
        },
        (e: unknown) => say(String(e), true),
      );
    };

    const boardRow = (b: SavedBoard): HTMLLIElement => {
      const li = document.createElement("li");
      const text = document.createElement("div");
      text.className = "grow";
      const strong = document.createElement("strong");
      strong.textContent = b.display_name;
      const meta = document.createElement("span");
      meta.className = "meta";
      const where = b.kind === "virpil" ? `, serial ${b.port}` : `, on ${b.port}`;
      meta.textContent = `${b.lamps} ${b.lamps === 1 ? "light" : "lights"}${
        b.missing ? ", not plugged in" : b.port ? where : ""
      }`;
      text.append(strong, document.createElement("br"), meta);
      const actions = document.createElement("div");
      actions.className = "row-actions";
      actions.append(
        iconButton("pencil", "✎", `Edit ${b.display_name}`, () => {
          const opened: Promise<Editing> =
            b.kind === "virpil"
              ? virpilSetup(b.key).then((setup) => ({ kind: "virpil", setup }))
              : boardSetup(b.key).then((setup) => ({ kind: "sketch", setup }));
          void opened.then(
            (edit) => showForm(edit),
            (e: unknown) => say(String(e), true),
          );
        }),
        iconButton("trash", "\u{1F5D1}", `Remove ${b.display_name}`, () => {
          void removeBoard(b);
        }),
      );
      li.append(text, actions);
      return li;
    };

    // Profiles that bind the board lose those rows first, so none is left
    // naming a device that is gone; asked about by name beforehand.
    const removeBoard = async (b: SavedBoard): Promise<void> => {
      try {
        const profiles = await boardRemovePlan(b.key);
        const paras = [`Remove ${b.display_name}?`];
        paras.push(
          profiles.length > 0
            ? `Its lights come out of these profiles:\n${profiles.join("\n")}\n\nAdding the board again does not bring them back.`
            : "No profile binds it.",
        );
        if (!(await confirmAction(paras.join("\n\n"), "Remove", profiles))) return;
        await boardRemove(b.key);
        changed = true;
        showList();
        say(`${b.display_name} removed.`);
      } catch (e) {
        say(String(e), true);
      }
    };

    // A new device's type picks its form; changing it starts the form again.
    const showForm = (edit: Editing | null, kind: Kind = edit?.kind ?? preferred): void => {
      inForm = true;
      h2.textContent = edit ? `Edit ${edit.setup.display_name}` : "New device";
      say("");
      const cancel = button("Cancel");
      const save = button(edit ? "Save" : "Add device", "primary");
      cancel.addEventListener("click", showList);
      bar.replaceChildren(cancel, save);
      const saved = (): void => {
        changed = true;
        finish();
      };
      const form =
        kind === "virpil"
          ? virpilForm(edit?.kind === "virpil" ? edit.setup : null, say, save, saved)
          : sketchForm(edit?.kind === "sketch" ? edit.setup : null, say, save, saved);
      const parts: HTMLElement[] = [];
      // An edited device stays the type it is.
      if (!edit) {
        const [typeField, type] = choice<Kind>(
          "Type",
          [
            ["sketch", "DCS-BIOS Arduino sketch"],
            ["virpil", "VIRPIL Controls device"],
          ],
          kind,
        );
        type.addEventListener("change", () => showForm(null, type.value as Kind));
        parts.push(typeField);
      }
      body.replaceChildren(...parts, form.node);
      dialog.scrollTop = 0;
      form.show();
    };

    // Escape fires `cancel` and then closes: in the form it goes back to the
    // list instead. `close` covers any other way out.
    dialog.addEventListener("cancel", (e) => {
      if (!inForm) return;
      e.preventDefault();
      showList();
    });
    dialog.addEventListener("close", finish);

    document.body.append(dialog);
    dialog.showModal();
    showList();
  });
}

const SKETCH_NOTE =
  "A DCS-BIOS sketch cannot say what it has, so each light is declared here: the DCS-BIOS output its sketch was built to read. The board is found by its USB identity, on whatever COM port Windows gives it. Close DCSBIOSBridge, or take the board out of it: only one program can hold its port.";

/** A number typed as 0x hex or decimal; NaN for anything else. */
function typedNumber(text: string): number {
  const t = text.trim();
  if (/^0x[0-9a-f]+$/i.test(t)) return parseInt(t.slice(2), 16);
  if (/^\d+$/.test(t)) return parseInt(t, 10);
  return NaN;
}

const hex = (n: number): string => `0x${n.toString(16).toUpperCase().padStart(4, "0")}`;

/** Where a light reads, as the confirm says it. */
function reads(t: BiosTarget): string {
  const where = `${hex(t.address)}, mask ${hex(t.mask)}, shift ${t.shift}`;
  return t.signal ? `${t.signal} in ${t.module} (${where})` : `raw address ${where}`;
}

const sameTarget = (a: BiosTarget, b: BiosTarget): boolean =>
  a.address === b.address &&
  a.mask === b.mask &&
  a.shift === b.shift &&
  (a.module ?? "") === (b.module ?? "") &&
  (a.signal ?? "") === (b.signal ?? "");

/** One line per light: its name, what it reads, and whether it is a backlight. */
function lightLine(o: SketchOutput): string {
  return `- ${o.label.trim()}: ${reads(o.target)}${o.backlight ? ", backlight" : ""}`;
}

/**
 * What an edit changes, one paragraph per kind of change, and the lines that
 * take something away, to draw in red. Empty when nothing changed.
 */
function editSummary(
  setup: BoardSetup,
  name: string,
  outputs: SketchOutput[],
): { paras: string[]; flagged: string[] } {
  const paras: string[] = [];
  const flagged: string[] = [];
  if (name.trim() !== setup.display_name) {
    paras.push(`Name: ${name.trim()} (was ${setup.display_name})`);
  }

  const before = new Map(setup.lights.map((l) => [l.name, l]));
  const changed: string[] = [];
  const added: string[] = [];
  for (const o of outputs) {
    const was = o.name ? before.get(o.name) : undefined;
    if (!was) {
      added.push(lightLine(o));
      continue;
    }
    const what: string[] = [];
    if (o.label.trim() !== was.label) what.push(`renamed from ${was.label}`);
    if (!sameTarget(o.target, was.target)) {
      what.push(`reads ${reads(o.target)}, was ${reads(was.target)}`);
    }
    if (o.backlight !== was.backlight) {
      what.push(o.backlight ? "now a backlight" : "no longer a backlight");
    }
    if (what.length > 0) changed.push(`- ${o.label.trim()}: ${what.join("; ")}`);
  }
  const kept = new Set(outputs.map((o) => o.name).filter(Boolean));
  const removed = setup.lights.filter((l) => !kept.has(l.name)).map((l) => `- ${l.label}`);

  if (changed.length > 0) paras.push(`Changed:\n${changed.join("\n")}`);
  if (added.length > 0) paras.push(`Added:\n${added.join("\n")}`);
  if (removed.length > 0) {
    paras.push(`Removed, and taken out of every profile that binds them:\n${removed.join("\n")}`);
    flagged.push(...removed);
  }
  return { paras, flagged };
}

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
 * A board running a DCS-BIOS Arduino sketch, new or as `setup` has it: the
 * port it is on, a name, and each light it has, picked from any aircraft's
 * catalogue so the address comes prefilled, or typed as a raw address.
 * Nothing opens the port.
 *
 * An edited board stays the board it is: the picker shows it, locked, and
 * saves with no port, so it can be edited while it is not plugged in. Its
 * lights carry their lamp names, so every profile's rows stay bound through
 * a new label.
 */
function sketchForm(
  setup: BoardSetup | null,
  say: (text: string, bad?: boolean) => void,
  save: HTMLButtonElement,
  saved: () => void,
): { node: HTMLDivElement; show: () => void } {
  const node = document.createElement("div");
  const [portField, port] = choice<string>("Board", [], "");
  const [nameField, name] = textField("Name", "as the profile page will list it");
  const lights = document.createElement("div");
  const more = document.createElement("button");
  more.className = "add";
  more.textContent = "+ light";
  node.append(portField, nameField, note(SKETCH_NOTE), lights, more);

  // The USB serial ports there now, less those another added board is on:
  // a board already added is edited, not added again.
  let ports: SketchPort[] = [];
  let modules: ModuleChoice[] | null = null;
  const signals = new Map<string, Promise<SignalView[]>>();
  const rows: LightRow[] = [];
  // The name the board reports for itself, until the user types their own.
  // An edited board has its name already.
  let named = !!setup;
  if (setup) name.value = setup.display_name;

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

  /** The edited board's own port, when it is plugged in. */
  const own = (): SketchPort | undefined =>
    setup ? ports.find((p) => p.taken_key === setup.key) : undefined;

  /** Save waits for a board and at least one light. */
  const sync = (): void => {
    const chosen = !!setup || ports.some((p) => p.place === port.value);
    save.disabled = !chosen || rows.length === 0;
  };

  const drawPorts = (): void => {
    const was = port.value;
    port.replaceChildren();
    const option = (value: string, text: string): void => {
      const o = document.createElement("option");
      o.value = value;
      o.textContent = text;
      port.append(o);
    };
    if (setup) {
      const here = own();
      option(
        "",
        here
          ? `${here.what || "Unnamed board"} (${here.place})`
          : `Not plugged in, last on ${setup.last_port || "no port"}`,
      );
      port.disabled = true;
      sync();
      return;
    }
    for (const p of ports) {
      // The board's own name first; the port only tells two apart.
      option(p.place, `${p.what || "Unnamed board"} (${p.place})`);
    }
    // The port picked before, else the first.
    port.value = ports.some((p) => p.place === was) ? was : (ports[0]?.place ?? "");
    if (!named) name.value = ports.find((p) => p.place === port.value)?.what ?? "";
    sync();
  };

  const newRow = (from?: SketchOutput & { name: string }): LightRow => {
    const box = document.createElement("div");
    box.className = "sketch-light";
    const [labelField, label] = textField("Light", "as printed on the panel");
    const module0 = from ? (from.target.module ?? "") : (rows[rows.length - 1]?.module() ?? "");
    const [moduleField, module] = choice<string>(
      "Aircraft",
      [["", "Raw address"], ...(modules ?? []).map((m): [string, string] => [m.key, m.key])],
      module0,
    );
    const pickerSlot = document.createElement("div");
    const [addressField, address] = textField("Address", "0x0000");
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
    backlight.append(
      backlightBox,
      " Backlight: in every profile, follows what its other backlights follow",
    );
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
    if (from) {
      label.value = from.label;
      address.value = hex(from.target.address);
      mask.value = hex(from.target.mask);
      shift.value = String(from.target.shift);
      backlightBox.checked = from.backlight;
      if (from.target.signal) picked = from.target;
    }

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
              learnFrom: {
                module: m,
                aircraft: modules?.find((x) => x.key === m)?.aircraft ?? [],
              },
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
        const out: SketchOutput = {
          label: label.value,
          backlight: backlightBox.checked,
          target: same && picked ? picked : { address: a, mask: k, shift: s },
        };
        if (from) out.name = from.name;
        return out;
      },
    };
    drop.addEventListener("click", () => {
      rows.splice(rows.indexOf(row), 1);
      box.remove();
      sync();
    });
    return row;
  };

  const loadModules = async (): Promise<void> => {
    if (modules) return;
    try {
      modules = await listModules();
    } catch (e) {
      say(String(e), true);
      modules = [];
    }
  };

  const addRow = async (from?: SketchOutput & { name: string }): Promise<void> => {
    await loadModules();
    const row = newRow(from);
    rows.push(row);
    lights.append(row.node);
    sync();
  };

  const loadPorts = async (): Promise<void> => {
    try {
      const all = await sketchPorts();
      ports = all.filter((p) => !p.taken_key || p.taken_key === setup?.key);
      drawPorts();
      // New device opens only with one there; it may have gone since.
      if (ports.length === 0 && !setup)
        say("No board that is not already added is plugged in.", true);
    } catch (e) {
      say(String(e), true);
    }
  };

  name.addEventListener("input", () => {
    named = name.value.trim() !== "";
  });
  port.addEventListener("change", drawPorts);
  more.addEventListener("click", () => void addRow());
  save.addEventListener("click", () => {
    const outputs: SketchOutput[] = [];
    for (const row of rows) {
      const out = row.read();
      if (typeof out === "string") {
        say(out, true);
        return;
      }
      outputs.push(out);
    }
    save.disabled = true;
    void confirmAndSave(outputs).finally(sync);
  });

  /** The board on the port picked, as the confirm names it. */
  const boardText = (): string => {
    const chosen = ports.find((p) => p.place === port.value);
    return `${chosen?.what || "Unnamed board"} on ${port.value}`;
  };

  // Checked as saving checks it first, so a refusal comes before the
  // summary rather than after it, then summed up for the user to confirm:
  // the whole board when it is new, only what changed when it is edited.
  const confirmAndSave = async (outputs: SketchOutput[]): Promise<void> => {
    try {
      await sketchCheck(setup?.key ?? null, name.value, setup ? "" : port.value, outputs);
      const restart = "A running converter restarts to drive it: the panels blink once.";
      if (setup) {
        const { paras, flagged } = editSummary(setup, name.value, outputs);
        if (paras.length === 0) {
          say("Nothing has changed.");
          return;
        }
        const message = [`Save ${name.value.trim()}?`, ...paras, restart].join("\n\n");
        if (!(await confirmAction(message, "Save", flagged, false, true))) return;
        await sketchEdit(setup.key, name.value, "", outputs);
      } else {
        const message = [
          `Add ${name.value.trim()}?`,
          `Board: ${boardText()}`,
          `Lights:\n${outputs.map(lightLine).join("\n")}`,
          restart,
        ].join("\n\n");
        if (!(await confirmAction(message, "Add device", [], false, true))) return;
        await sketchAdd(name.value, port.value, outputs);
      }
      saved();
    } catch (e) {
      say(String(e), true);
    }
  };

  save.disabled = true;
  return {
    node,
    show: () => {
      void loadPorts();
      if (setup) {
        void (async () => {
          for (const light of setup.lights) await addRow(light);
        })();
      } else if (rows.length === 0) {
        void addRow();
      }
    },
  };
}

const VIRPIL_NOTE =
  "A VIRPIL device cannot say what its LEDs light, so each light is declared here: its board and LED number, as VIRPIL's VPC_LED_Control.exe numbers them, and its colour at full. The brightness a profile gives a light dims its colour in three steps. The device is found by its serial number, in whichever USB port. When the converter stops, every LED goes back to the colours saved in VPC.";

const VIRPIL_BOARDS: [VirpilBoard, string][] = [
  ["slave", "Slave (a grip or add-on board)"],
  ["on-board", "On-board (the board on the USB cable)"],
  ["extra", "Extra"],
];

/** The colours offered, at full: each channel one of VIRPIL's four levels. */
const VIRPIL_COLOURS: [string, string][] = [
  ["00FF00", "Green"],
  ["FF0000", "Red"],
  ["FF8000", "Amber"],
  ["FFFF00", "Yellow"],
  ["FFFFFF", "White"],
  ["0000FF", "Blue"],
  ["00FFFF", "Cyan"],
  ["FF00FF", "Magenta"],
];

/** A colour as the confirm says it: its name, or its hex when it has none. */
const colourName = (hex: string): string =>
  VIRPIL_COLOURS.find(([h]) => h === hex.toUpperCase())?.[1] ?? hex.toUpperCase();

/** Where a VIRPIL light is, as the confirm says it. */
const virpilAt = (l: VirpilLight): string => `${l.board} LED ${l.led}`;

/** One line per light: its name, where it is, its colour, whether it is a backlight. */
function virpilLine(l: VirpilLight): string {
  return `- ${l.label.trim()}: ${virpilAt(l)}, ${colourName(l.colour)}${l.backlight ? ", backlight" : ""}`;
}

/** What an edit of a VIRPIL device changes, as `editSummary` says it for a board. */
function virpilSummary(
  setup: VirpilSetup,
  name: string,
  lights: VirpilLight[],
): { paras: string[]; flagged: string[] } {
  const paras: string[] = [];
  const flagged: string[] = [];
  if (name.trim() !== setup.display_name) {
    paras.push(`Name: ${name.trim()} (was ${setup.display_name})`);
  }
  const before = new Map(setup.lights.map((l) => [l.name, l]));
  const changed: string[] = [];
  const added: string[] = [];
  for (const l of lights) {
    const was = l.name ? before.get(l.name) : undefined;
    if (!was) {
      added.push(virpilLine(l));
      continue;
    }
    const what: string[] = [];
    if (l.label.trim() !== was.label) what.push(`renamed from ${was.label}`);
    if (l.board !== was.board || l.led !== was.led) {
      what.push(`now ${virpilAt(l)}, was ${virpilAt(was)}`);
    }
    if (l.colour.toUpperCase() !== was.colour.toUpperCase()) {
      what.push(`now ${colourName(l.colour)}, was ${colourName(was.colour)}`);
    }
    if (l.backlight !== was.backlight) {
      what.push(l.backlight ? "now a backlight" : "no longer a backlight");
    }
    if (what.length > 0) changed.push(`- ${l.label.trim()}: ${what.join("; ")}`);
  }
  const kept = new Set(lights.map((l) => l.name).filter(Boolean));
  const removed = setup.lights.filter((l) => !kept.has(l.name)).map((l) => `- ${l.label}`);
  if (changed.length > 0) paras.push(`Changed:\n${changed.join("\n")}`);
  if (added.length > 0) paras.push(`Added:\n${added.join("\n")}`);
  if (removed.length > 0) {
    paras.push(`Removed, and taken out of every profile that binds them:\n${removed.join("\n")}`);
    flagged.push(...removed);
  }
  return { paras, flagged };
}

/** One VIRPIL light being declared, and how to read it back. */
interface VirpilRow {
  node: HTMLElement;
  read: () => VirpilLight;
}

/**
 * A VIRPIL device, new or as `setup` has it: which device plugged in it is,
 * a name, and each light: its board, LED number and colour. Nothing opens
 * the device.
 *
 * An edited device stays the device it is: the picker shows it, locked, and
 * saves with no place, so it can be edited while it is not plugged in. Its
 * lights carry their lamp names, so every profile's rows stay bound through
 * a new label, LED or colour.
 */
function virpilForm(
  setup: VirpilSetup | null,
  say: (text: string, bad?: boolean) => void,
  save: HTMLButtonElement,
  saved: () => void,
): { node: HTMLDivElement; show: () => void } {
  const node = document.createElement("div");
  const [unitField, unit] = choice<string>("Device", [], "");
  const [nameField, name] = textField("Name", "as the profile page will list it");
  const lights = document.createElement("div");
  const more = document.createElement("button");
  more.className = "add";
  more.textContent = "+ light";
  node.append(unitField, nameField, note(VIRPIL_NOTE), lights, more);

  // The VIRPIL devices there now, less those already added as another.
  let units: VirpilUnit[] = [];
  const rows: VirpilRow[] = [];
  // The name the device reports, until the user types their own.
  let named = !!setup;
  if (setup) name.value = setup.display_name;

  const sync = (): void => {
    const chosen = !!setup || units.some((u) => u.place === unit.value);
    save.disabled = !chosen || rows.length === 0;
  };

  const drawUnits = (): void => {
    const was = unit.value;
    unit.replaceChildren();
    const option = (value: string, text: string): void => {
      const o = document.createElement("option");
      o.value = value;
      o.textContent = text;
      unit.append(o);
    };
    if (setup) {
      const serial = setup.serial ? `serial ${setup.serial}` : "no serial number";
      option("", setup.what ? `${setup.what} (${serial})` : `Not plugged in (${serial})`);
      unit.disabled = true;
      sync();
      return;
    }
    for (const u of units) option(u.place, `${u.what || "VIRPIL device"} (${u.place})`);
    unit.value = units.some((u) => u.place === was) ? was : (units[0]?.place ?? "");
    if (!named) name.value = units.find((u) => u.place === unit.value)?.what ?? "";
    sync();
  };

  const newRow = (from?: VirpilLight): VirpilRow => {
    const box = document.createElement("div");
    box.className = "sketch-light";
    const [labelField, label] = textField("Light", "what it lights, as printed on the grip");
    const [boardField, board] = choice<VirpilBoard>("Board", VIRPIL_BOARDS, from?.board ?? "slave");
    const leds: [string, string][] = Array.from({ length: 20 }, (_, i) => [
      String(i + 1),
      String(i + 1),
    ]);
    const [ledField, led] = choice<string>("LED", leds, String(from?.led ?? 1));
    const colour0 = (from?.colour ?? "00FF00").toUpperCase();
    const colours = VIRPIL_COLOURS.some(([h]) => h === colour0)
      ? VIRPIL_COLOURS
      : [...VIRPIL_COLOURS, [colour0, colour0] as [string, string]];
    const [colourField, colour] = choice<string>("Colour", colours, colour0);
    const where = document.createElement("div");
    where.className = "sketch-where";
    where.append(boardField, ledField, colourField);
    const backlightBox = document.createElement("input");
    backlightBox.type = "checkbox";
    backlightBox.checked = from?.backlight ?? true;
    const backlight = document.createElement("label");
    backlight.className = "meta";
    backlight.append(
      backlightBox,
      " Backlight: in every profile, follows what its other backlights follow",
    );
    const drop = document.createElement("button");
    drop.className = "icon danger";
    drop.title = "Remove this light";
    drop.textContent = "×";
    const head = document.createElement("div");
    head.className = "sketch-head";
    head.append(labelField, drop);
    box.append(head, where, backlight);
    if (from) label.value = from.label;

    const read = (): VirpilLight => {
      const out: VirpilLight = {
        label: label.value,
        board: board.value as VirpilBoard,
        led: Number(led.value),
        colour: colour.value,
        backlight: backlightBox.checked,
      };
      if (from?.name) out.name = from.name;
      return out;
    };
    const row: VirpilRow = { node: box, read };
    drop.addEventListener("click", () => {
      rows.splice(rows.indexOf(row), 1);
      box.remove();
      sync();
    });
    return row;
  };

  const addRow = (from?: VirpilLight): void => {
    const row = newRow(from);
    rows.push(row);
    lights.append(row.node);
    sync();
  };

  // A new light starts on the board and colour of the one above it, at the
  // next LED, since a grip's lights are usually declared in order.
  const addNext = (): void => {
    const above = rows[rows.length - 1]?.read();
    addRow(
      above && {
        label: "",
        board: above.board,
        led: Math.min(above.led + 1, 20),
        colour: above.colour,
        backlight: above.backlight,
      },
    );
  };

  const loadUnits = async (): Promise<void> => {
    try {
      const all = await virpilUnits();
      units = all.filter((u) => !u.taken_key || u.taken_key === setup?.key);
      drawUnits();
      if (units.length === 0 && !setup)
        say("No VIRPIL device that is not already added is plugged in.", true);
    } catch (e) {
      say(String(e), true);
    }
  };

  name.addEventListener("input", () => {
    named = name.value.trim() !== "";
  });
  unit.addEventListener("change", drawUnits);
  more.addEventListener("click", addNext);
  save.addEventListener("click", () => {
    save.disabled = true;
    void confirmAndSave(rows.map((r) => r.read())).finally(sync);
  });

  const unitText = (): string => {
    const chosen = units.find((u) => u.place === unit.value);
    return `${chosen?.what || "VIRPIL device"} (${unit.value})`;
  };

  // Checked first, so a refusal comes before the summary, then summed up for
  // the user to confirm: the whole device when new, what changed when edited.
  const confirmAndSave = async (declared: VirpilLight[]): Promise<void> => {
    try {
      await virpilCheck(setup?.key ?? null, name.value, setup ? "" : unit.value, declared);
      const restart = "A running converter restarts to drive it: the panels blink once.";
      if (setup) {
        const { paras, flagged } = virpilSummary(setup, name.value, declared);
        if (paras.length === 0) {
          say("Nothing has changed.");
          return;
        }
        const message = [`Save ${name.value.trim()}?`, ...paras, restart].join("\n\n");
        if (!(await confirmAction(message, "Save", flagged, false, true))) return;
        await virpilEdit(setup.key, name.value, "", declared);
      } else {
        const message = [
          `Add ${name.value.trim()}?`,
          `Device: ${unitText()}`,
          `Lights:\n${declared.map(virpilLine).join("\n")}`,
          restart,
        ].join("\n\n");
        if (!(await confirmAction(message, "Add device", [], false, true))) return;
        await virpilAdd(name.value, unit.value, declared);
      }
      saved();
    } catch (e) {
      say(String(e), true);
    }
  };

  save.disabled = true;
  return {
    node,
    show: () => {
      void loadUnits();
      if (setup) {
        for (const light of setup.lights) addRow(light);
      } else if (rows.length === 0) {
        addRow();
      }
    },
  };
}
