// User devices, beside New profile on the Profiles page.
//
// Boards the user owns that this release does not ship. For now that is a
// board running a stock DCS-BIOS Arduino sketch, which cannot say what it
// has, so its lights are declared here one by one. The dialog lists the
// boards added, each with a pencil to edit it and a trash can to remove it,
// and New device under the list. New and edit open the same form in the
// dialog, with Cancel and Save in a bar along its foot.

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
} from "./types";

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
      body.replaceChildren(list, add);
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
      meta.textContent = `${b.lamps} ${b.lamps === 1 ? "light" : "lights"}${
        b.missing ? ", not plugged in" : b.port ? `, on ${b.port}` : ""
      }`;
      text.append(strong, document.createElement("br"), meta);
      const actions = document.createElement("div");
      actions.className = "row-actions";
      actions.append(
        iconButton("pencil", "✎", `Edit ${b.display_name}`, () => {
          void boardSetup(b.key).then(
            (setup) => showForm(setup),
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

    const showForm = (setup: BoardSetup | null): void => {
      inForm = true;
      h2.textContent = setup ? `Edit ${setup.display_name}` : "New device";
      say("");
      const cancel = button("Cancel");
      const save = button(setup ? "Save" : "Add device", "primary");
      cancel.addEventListener("click", showList);
      bar.replaceChildren(cancel, save);
      const form = sketchForm(setup, say, save, () => {
        changed = true;
        finish();
      });
      const parts: HTMLElement[] = [];
      // Only one type so far; an edited board stays the type it is.
      if (!setup) {
        parts.push(choice<"sketch">("Type", [["sketch", "DCS-BIOS Arduino sketch"]], "sketch")[0]);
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
  board: string | null,
  outputs: SketchOutput[],
): { paras: string[]; flagged: string[] } {
  const paras: string[] = [];
  const flagged: string[] = [];
  if (name.trim() !== setup.display_name) {
    paras.push(`Name: ${name.trim()} (was ${setup.display_name})`);
  }
  if (board) paras.push(`Board: ${board}`);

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
 * An edited board's own port is the empty choice, "where it is", so it can
 * be saved while it is not plugged in. Its lights carry their lamp names, so
 * every profile's rows stay bound through a new label.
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
  // Said under the port when another board already added is on it, since an
  // option that cannot be chosen cannot say why.
  const taken = note("");
  taken.classList.add("bad");
  taken.hidden = true;
  node.append(portField, taken, nameField, note(SKETCH_NOTE), lights, more);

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

  /** Another added board on this port, by name; never the one being edited. */
  const takenBy = (p: SketchPort | undefined): string | null =>
    p?.taken_by && p.taken_key !== setup?.key ? p.taken_by : null;
  /** The edited board's own port, when it is plugged in. */
  const own = (): SketchPort | undefined =>
    setup ? ports.find((p) => p.taken_key === setup.key) : undefined;

  /** Save waits for a free port and at least one light. */
  const sync = (): void => {
    const keep = setup && port.value === "";
    const chosen = ports.find((p) => p.place === port.value);
    const other = keep ? null : takenBy(chosen);
    taken.hidden = !other;
    taken.textContent = other
      ? `This board is already added as ${other}. Remove it from your user devices to add it again.`
      : "";
    save.disabled = (!keep && (!chosen || !!other)) || rows.length === 0;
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
          ? `${here.what || "Unnamed board"} (${here.place}), where it is`
          : `Where it is: not plugged in, last on ${setup.last_port || "no port"}`,
      );
    }
    for (const p of ports) {
      if (setup && p.taken_key === setup.key) continue;
      const other = takenBy(p);
      // The board's own name first; the port only tells two apart.
      option(
        p.place,
        `${p.what || "Unnamed board"} (${p.place})${other ? `, added as ${other}` : ""}`,
      );
    }
    if (setup) {
      port.value = ports.some((p) => p.place === was) ? was : "";
    } else {
      // The port picked before, else the first free one, else the first.
      const free = ports.find((p) => !p.taken_by);
      port.value = ports.some((p) => p.place === was) ? was : ((free ?? ports[0])?.place ?? "");
      if (!named) name.value = ports.find((p) => p.place === port.value)?.what ?? "";
    }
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
      ports = await sketchPorts();
      drawPorts();
      if (ports.length === 0 && !setup) say("No USB serial board is plugged in.", true);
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
      await sketchCheck(setup?.key ?? null, name.value, port.value, outputs);
      const restart = "A running converter restarts to drive it: the panels blink once.";
      if (setup) {
        const moved =
          port.value === "" ? null : `${boardText()}, was on ${setup.port ?? setup.last_port}`;
        const { paras, flagged } = editSummary(setup, name.value, moved, outputs);
        if (paras.length === 0) {
          say("Nothing has changed.");
          return;
        }
        const message = [`Save ${name.value.trim()}?`, ...paras, restart].join("\n\n");
        if (!(await confirmAction(message, "Save", flagged, false, true))) return;
        await sketchEdit(setup.key, name.value, port.value, outputs);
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
