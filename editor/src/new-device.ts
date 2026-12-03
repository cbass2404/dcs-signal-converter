// New device, beside New profile on the Profiles page.
//
// Adds a board the user owns that this release does not ship. For now that
// is a board running a stock DCS-BIOS Arduino sketch, which cannot say what
// it has, so its lights are declared here one by one. Boards added are
// managed (removed) in Settings.

import { biosTarget, listModules, listSignals, sketchAdd, sketchAddPlan, sketchPorts } from "./api";
import { confirmAction } from "./confirm";
import { choice, note } from "./settings";
import { signalPicker } from "./typeahead";
import type {
  BiosTarget,
  ModuleChoice,
  SavedBoard,
  SignalView,
  SketchOutput,
  SketchPort,
} from "./types";

/**
 * Open the dialog. Resolves with the board added, or null when it was
 * closed without adding one.
 *
 * It does not close on a click outside it, unlike the smaller dialogs: a
 * board's lights take a while to declare, and a stray click would lose them.
 */
export function showNewDevice(): Promise<SavedBoard | null> {
  return new Promise((resolve) => {
    const dialog = document.createElement("dialog");
    dialog.className = "picker new-device";

    const h2 = document.createElement("h2");
    h2.textContent = "New device";
    const [kindField] = choice<"sketch">("Type", [["sketch", "DCS-BIOS Arduino sketch"]], "sketch");
    const status = note("");
    const say = (text: string, bad = false): void => {
      status.textContent = text;
      status.classList.toggle("bad", bad);
    };

    const cancel = document.createElement("button");
    cancel.textContent = "Cancel";
    const add = document.createElement("button");
    add.className = "primary";
    add.textContent = "Add device";
    const actions = document.createElement("div");
    actions.className = "actions";
    actions.append(cancel, add);

    let done = false;
    const finish = (board: SavedBoard | null): void => {
      if (done) return;
      done = true;
      dialog.close();
      dialog.remove();
      resolve(board);
    };

    const form = sketchForm(say, add, (b) => finish(b));
    dialog.append(h2, kindField, form.node, status, actions);
    cancel.addEventListener("click", () => finish(null));
    // Escape fires `cancel` and then closes; `close` covers any other way out.
    dialog.addEventListener("close", () => finish(null));

    document.body.append(dialog);
    dialog.showModal();
    form.show();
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
  add: HTMLButtonElement,
  added: (board: SavedBoard) => void,
): { node: HTMLDivElement; show: () => void } {
  const node = document.createElement("div");
  const [portField, port] = choice<string>("Board", [], "");
  const [nameField, name] = textField("Name", "as the profile page will list it");
  const lights = document.createElement("div");
  const more = document.createElement("button");
  more.className = "add";
  more.textContent = "+ light";
  // Said under the port when a board already added is on it, since an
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

  /** Add waits for a free port and at least one light. */
  const sync = (): void => {
    const chosen = ports.find((p) => p.place === port.value);
    taken.hidden = !chosen?.taken_by;
    taken.textContent = chosen?.taken_by
      ? `This board is already added as ${chosen.taken_by}. Remove it in Settings to add it again.`
      : "";
    add.disabled = !chosen || !!chosen.taken_by || rows.length === 0;
  };

  const drawPorts = (): void => {
    const was = port.value;
    port.replaceChildren();
    for (const p of ports) {
      const option = document.createElement("option");
      option.value = p.place;
      // The board's own name first; the port only tells two apart.
      option.textContent = `${p.what || "Unnamed board"} (${p.place})${
        p.taken_by ? `, added as ${p.taken_by}` : ""
      }`;
      port.append(option);
    }
    // The port picked before, else the first free one, else the first.
    const free = ports.find((p) => !p.taken_by);
    port.value = ports.some((p) => p.place === was) ? was : ((free ?? ports[0])?.place ?? "");
    if (!named) name.value = ports.find((p) => p.place === port.value)?.what ?? "";
    sync();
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
      sync();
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
    sync();
  };

  const loadPorts = async (): Promise<void> => {
    try {
      ports = await sketchPorts();
      drawPorts();
      if (ports.length === 0) say("No USB serial board is plugged in.", true);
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
    void confirmAndAdd(outputs).finally(sync);
  });

  /** One line per light: its name, what it reads, and whether it is a backlight. */
  const lightLine = (o: SketchOutput): string => {
    const t = o.target;
    const where = `${hex(t.address)}, mask ${hex(t.mask)}, shift ${t.shift}`;
    const reads = t.signal ? `${t.signal} in ${t.module} (${where})` : `raw address ${where}`;
    return `- ${o.label.trim()}: ${reads}${o.backlight ? ", backlight" : ""}`;
  };

  // Checked as adding checks it first, so a refusal comes before the
  // summary rather than after it, then summed up for the user to confirm.
  const confirmAndAdd = async (outputs: SketchOutput[]): Promise<void> => {
    try {
      const plan = await sketchAddPlan(name.value, port.value, outputs);
      const chosen = ports.find((p) => p.place === port.value);
      const board = `${chosen?.what || "Unnamed board"} on ${port.value}`;
      const paras = [
        `Add ${name.value.trim()}?`,
        `Board: ${board}`,
        `Lights:\n${outputs.map(lightLine).join("\n")}`,
      ];
      if (outputs.some((o) => o.backlight)) {
        paras.push(
          plan.length > 0
            ? `Its backlight follows, in each profile:\n${plan
                .map((p) => `- ${p.profile}: ${p.follows}`)
                .join("\n")}`
            : "No profile has a backlight set up, so its backlight starts unbound.",
        );
      }
      if (outputs.some((o) => !o.backlight)) {
        paras.push("Its other lights start unbound: bind them in each profile.");
      }
      paras.push("A running converter restarts to drive it: the panels blink once.");
      const ok = await confirmAction(paras.join("\n\n"), "Add device", [], false, true);
      if (!ok) return;
      added(await sketchAdd(name.value, port.value, outputs));
    } catch (e) {
      say(String(e), true);
    }
  };

  add.disabled = true;
  return {
    node,
    show: () => {
      void loadPorts();
      if (rows.length === 0) void addRow();
    },
  };
}
