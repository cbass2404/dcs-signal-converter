// Editing what drives one lamp.
//
// A binding carries a *list* of conditions and every one of them must hold. The
// single-condition case is the common one but not the shape: the A-10C
// half-flaps lamp needs the lever at MVR and the gauge inside the half window,
// because the flaps travel through that window on the way to DN and the lamp
// would otherwise flash on the way past.

import { confirmAction } from "./confirm";
import { flagSlot } from "./flags";
import { colourName, colourOptions } from "./lamp-colours";
import { noteEditor } from "./note";
import { isLampSignal, storedSignal, storedSignals } from "./stored";
import { hintFor, infoIcon, replacedNote, signalPicker } from "./typeahead";
import type {
  Binding,
  BlinkRate,
  Branch,
  Condition,
  Led,
  NamedScale,
  OnWhen,
  SignalView,
} from "./types";

type TestKind = "equals" | "not_equals" | "in" | "gte" | "lte" | "between" | "scale";

const TEST_LABELS: Record<TestKind, string> = {
  equals: "is exactly",
  not_equals: "is not",
  in: "is one of",
  gte: "is at least",
  lte: "is at most",
  between: "is between",
  scale: "scaled across",
};

function el<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  attrs: Record<string, string> = {},
  ...children: (Node | string)[]
): HTMLElementTagNameMap[K] {
  const node = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs)) {
    if (k === "class") node.className = v;
    else node.setAttribute(k, v);
  }
  node.append(...children);
  return node;
}

/**
 * A one-glyph button: `pencil` opens a thing for editing, `done` keeps the
 * edit and `cancel` puts it back. Shared with the profile header's rename.
 */
export function iconButton(
  cls: string,
  glyph: string,
  title: string,
  onClick: () => void,
): HTMLButtonElement {
  const button = el(
    "button",
    { class: `icon ${cls}`, type: "button", title, "aria-label": title },
    glyph,
  );
  button.addEventListener("click", onClick);
  return button;
}

export function testKind(w: OnWhen): TestKind {
  return Object.keys(w)[0] as TestKind;
}

/**
 * A sensible test for a signal the user has just chosen, so that picking the
 * signal is usually the only step.
 *
 * A one-bit signal is on or off. A wide signal onto a lamp that can dim is
 * almost always meant to follow it, which is what backlights do. Anything else
 * gets a threshold the user can adjust.
 */
export function defaultTest(signal: SignalView | undefined, led: Led): OnWhen {
  if (!signal) return { equals: 1 };
  if (signal.max_value <= 1) return { equals: 1 };
  if (led.dimmable) return { scale: [0, signal.max_value] };
  return { gte: Math.round(signal.max_value / 2) };
}

/** Rebuild a test of a different kind, keeping any numbers that still apply. */
function convert(w: OnWhen, kind: TestKind, signal: SignalView | undefined): OnWhen {
  const max = signal?.max_value ?? 65535;
  const current = numbersOf(w);
  const first = current[0] ?? 1;
  switch (kind) {
    case "equals":
      return { equals: first };
    case "not_equals":
      return { not_equals: first };
    case "in":
      return { in: current.length > 0 ? current : [first] };
    case "gte":
      return { gte: first };
    case "lte":
      return { lte: first };
    case "between":
      return { between: [current[0] ?? 0, current[1] ?? max] };
    case "scale":
      return scaleWhen({ dimmest: current[0] ?? 0, full: current[1] ?? max });
  }
}

/** A scale in either of its written forms, as its three numbers. */
function scaleOf(scale: [number, number] | NamedScale): NamedScale {
  return Array.isArray(scale) ? { dimmest: scale[0], full: scale[1] } : scale;
}

/** A scale written as `dsc-config` writes it: the pair whenever that says it all. */
function scaleWhen(s: NamedScale): OnWhen {
  if (s.dark_below === undefined && s.dimmest <= s.full) return { scale: [s.dimmest, s.full] };
  const named: NamedScale = { dimmest: s.dimmest, full: s.full };
  if (s.dark_below !== undefined) named.dark_below = s.dark_below;
  return { scale: named };
}

function numbersOf(w: OnWhen): number[] {
  if ("equals" in w) return [w.equals];
  if ("not_equals" in w) return [w.not_equals];
  if ("in" in w) return w.in;
  if ("gte" in w) return [w.gte];
  if ("lte" in w) return [w.lte];
  if ("between" in w) return w.between;
  const s = scaleOf(w.scale);
  return [s.dimmest, s.full];
}

function numberInput(value: number, max: number, onChange: (n: number) => void): HTMLInputElement {
  const input = el("input", {
    type: "number",
    class: "value",
    min: "0",
    max: String(max),
    value: String(value),
  });
  input.addEventListener("change", () => {
    const n = Number(input.value);
    onChange(Number.isFinite(n) ? n : 0);
  });
  return input;
}

/**
 * The value side of a condition.
 *
 * A signal with labelled positions gets a dropdown of exactly those positions,
 * so the user cannot ask for a value the signal is incapable of reporting.
 */
function valueControls(
  condition: Condition,
  signal: SignalView | undefined,
  onChange: () => void,
): HTMLElement {
  const kind = testKind(condition.on_when);
  const max = signal?.max_value ?? 65535;
  const wrap = el("span", { class: "values-row" });

  const discrete = signal && signal.values.length > 0;

  if ((kind === "equals" || kind === "not_equals") && discrete && signal) {
    const select = el("select", { class: "value" });
    for (const v of signal.values) {
      const option = el("option", { value: String(v.value) }, `${v.value} = ${v.label}`);
      select.append(option);
    }
    select.value = String(numbersOf(condition.on_when)[0] ?? 0);
    select.addEventListener("change", () => {
      const n = Number(select.value);
      condition.on_when = kind === "equals" ? { equals: n } : { not_equals: n };
      onChange();
    });
    wrap.append(select);
    return wrap;
  }

  if (kind === "in") {
    const current = numbersOf(condition.on_when);
    const input = el("input", {
      type: "text",
      class: "value wide",
      value: current.join(", "),
      placeholder: "1, 2",
    });
    input.addEventListener("change", () => {
      const parsed = input.value
        .split(",")
        .map((part) => Number(part.trim()))
        .filter((n) => Number.isFinite(n));
      condition.on_when = { in: parsed.length > 0 ? parsed : [0] };
      onChange();
    });
    wrap.append(input);
    return wrap;
  }

  if ("scale" in condition.on_when) {
    const s = scaleOf(condition.on_when.scale);
    const set = (change: Partial<NamedScale>): void => {
      const now = "scale" in condition.on_when ? scaleOf(condition.on_when.scale) : s;
      const next = { ...now, ...change };
      if (next.dark_below === undefined) delete next.dark_below;
      condition.on_when = scaleWhen(next);
      onChange();
    };
    const dimmest = numberInput(s.dimmest, max, (n) => set({ dimmest: n }));
    dimmest.title = "Where the lamp is dimmest";
    const full = numberInput(s.full, max, (n) => set({ full: n }));
    full.title = "Where the lamp is fully bright";
    // Empty for no cut-off, which is every scale before there was one.
    const dark = el("input", {
      type: "number",
      class: "value",
      min: "0",
      max: String(max),
      placeholder: "none",
      value: s.dark_below === undefined ? "" : String(s.dark_below),
    });
    dark.title = "Below this the lamp is off";
    dark.addEventListener("change", () => {
      const n = Number(dark.value);
      set({ dark_below: dark.value.trim() === "" || !Number.isFinite(n) ? undefined : n });
    });
    wrap.append(
      dimmest,
      el("span", { class: "sep" }, "to"),
      full,
      el("span", { class: "sep" }, "dark below"),
      dark,
      infoIcon(
        "About scales",
        "The lamp is dimmest at the first number and fully bright at the second. Put the " +
          "higher number first for a knob that dims as it turns up, as some warbird " +
          "rheostats do. Dark below keeps the lamp off under that value, for a knob that " +
          "goes from off straight to full. Leave it empty for no cut-off.",
      ),
    );
    return wrap;
  }

  if (kind === "between") {
    const [lo, hi] = numbersOf(condition.on_when);
    wrap.append(
      numberInput(lo ?? 0, max, (n) => {
        condition.on_when = { between: [n, numbersOf(condition.on_when)[1] ?? max] };
        onChange();
      }),
      el("span", { class: "sep" }, "to"),
      numberInput(hi ?? max, max, (n) => {
        condition.on_when = { between: [numbersOf(condition.on_when)[0] ?? 0, n] };
        onChange();
      }),
    );
    return wrap;
  }

  wrap.append(
    numberInput(numbersOf(condition.on_when)[0] ?? 0, max, (n) => {
      condition.on_when =
        kind === "equals"
          ? { equals: n }
          : kind === "not_equals"
            ? { not_equals: n }
            : kind === "gte"
              ? { gte: n }
              : { lte: n };
      onChange();
    }),
  );
  return wrap;
}

/** A lamp a mirror can point at, on this device or another. */
export interface MirrorTarget {
  device: string;
  deviceName: string;
  led: Led;
}

export interface BindingEditorOptions {
  binding: Binding;
  led: Led;
  signals: SignalView[];
  /**
   * The lamps this one could match, this device's first. Filtered to dimmers
   * by the caller, since only they can mirror or be mirrored. Asked for on
   * each draw, because matching one lamp takes it out of every other list.
   */
  targets: () => MirrorTarget[];
  /** A device's name as the window shows it, for a mirror on another panel. */
  deviceName: (key: string) => string;
  /**
   * This lamp as the shipped profile has it, when there is one. Drives the
   * per-lamp revert, so one lamp can be put back without discarding every other
   * edit in the profile the way the profile-level Reset does.
   */
  shipped?: Binding | undefined;
  /**
   * This lamp as the profile was last saved. Drives the per-lamp undo, asked
   * for on each draw because a save moves it. Undefined before the first
   * baseline is taken.
   */
  saved?: () => Binding | undefined;
  /** Hands over the editor's redraw, for a change made outside it: a save, or the lamp's output. */
  onRedraw?: (redraw: () => void) => void;
  /**
   * Conditions and alternatives only, for a stored signal of lamp conditions:
   * no always on, no matching another lamp, no lamp of its own to reset, and
   * its note is the signal's, shown by the signal.
   */
  conditionsOnly?: boolean;
  /** Called whenever the binding changes, so the window can mark itself dirty. */
  onChange: () => void;
  /**
   * Called when a change is settled: a condition kept with its tick or
   * deleted, or a form chosen that has no edit step (always on, matching
   * another lamp, a revert). Not called while a condition is being edited, nor
   * on cancel, which only returns to what was already counted.
   */
  onCommit: () => void;
}

/** `extra` appended inside `field`, which is returned. */
function under(field: HTMLElement, extra: HTMLElement): HTMLElement {
  field.append(extra);
  return field;
}

/** What a revert compares and copies. The device and lamp never change. */
function meaningfulPart(b: Binding): string {
  return JSON.stringify({
    conditions: b.conditions,
    any_of: b.any_of ?? [],
    pick: b.pick ?? "brightest",
    blink: b.blink ?? "steady",
    colour: b.colour ?? null,
    always: b.always ?? false,
    same_as: b.same_as ?? null,
    same_as_device: b.same_as_device ?? null,
    signal: b.signal ?? null,
    on: b.on ?? null,
    off: b.off,
    note: b.note ?? "",
  });
}

/**
 * A condition in words, for a row that is not being edited.
 *
 * Labelled positions are spelled out, because `is exactly 1` says nothing and
 * `is exactly 1, MVR` says the whole thing. The A-10C lever ordering is the
 * reverse of what the DCS-BIOS description implies, which is exactly the sort
 * of detail nobody should have to hold in their head while reading a profile.
 */
function describeTest(w: OnWhen, signal: SignalView | undefined): string {
  const label = (n: number): string => {
    const hit = signal?.values.find((v) => v.value === n);
    return hit ? `${n}, ${hit.label}` : String(n);
  };
  if ("equals" in w) return `is exactly ${label(w.equals)}`;
  if ("not_equals" in w) return `is not ${label(w.not_equals)}`;
  if ("in" in w) return `is one of ${w.in.map(label).join("; ")}`;
  if ("gte" in w) return `is at least ${w.gte}`;
  if ("lte" in w) return `is at most ${w.lte}`;
  if ("between" in w) return `is between ${w.between[0]} and ${w.between[1]}`;
  const s = scaleOf(w.scale);
  const dims = s.dimmest > s.full ? ", dimming as it turns up" : "";
  const dark = s.dark_below === undefined ? "" : `, dark below ${s.dark_below}`;
  return `follows it, scaled from ${s.dimmest} to ${s.full}${dims}${dark}`;
}

/**
 * The editable cell for one lamp: every condition, and a control to add one.
 *
 * Conditions read as a sentence until the pencil is clicked. A profile is read
 * far more often than it is changed, and a wall of dropdowns is harder to check
 * at a glance than a line of text. Editing is deliberate, and the delete button
 * exists only while a row is open, so nothing is one stray click from gone.
 *
 * Rebuilt wholesale on each change rather than patched. A binding has a handful
 * of conditions, so the cost is nothing, and it removes a class of bug where
 * the controls and the data drift apart.
 */
/**
 * The groups of conditions in force, as one list either way.
 *
 * A binding is either a single AND group in `conditions` or a list of
 * alternatives in `any_of`, never both. Normalising here means the rest of the
 * editor has one shape to draw, and the arrays are shared rather than copied,
 * so editing a group edits the binding.
 */
function groupsOf(binding: Binding): Branch[] {
  if (binding.any_of && binding.any_of.length > 0) return binding.any_of;
  return [{ conditions: binding.conditions }];
}

/**
 * Where a block's flash is kept: on the alternative, or for a lamp's own
 * conditions, which are not a branch, on the lamp.
 */
function flashOf(binding: Binding, group: Branch): { blink?: BlinkRate } {
  return binding.any_of && binding.any_of.length > 0 ? group : binding;
}

const FLASH_WORDS: Record<BlinkRate, string> = {
  slow: "flashing slowly",
  fast: "flashing fast",
};

/**
 * A whole lamp in words, a line per condition, for a question that has to say
 * what a change will do before it is made rather than leave the user to find
 * out after.
 */
function describeBinding(
  b: Binding,
  byId: Map<string, SignalView>,
  deviceName: (key: string) => string,
): string {
  const lines: string[] = [];
  const groups = groupsOf(b).filter((g) => g.conditions.length > 0);
  const condition = (c: Condition): string =>
    c.source
      ? `${c.source} ${describeTest(c.on_when, byId.get(c.source))}`
      : "an unfinished condition";
  const flash = (g: { blink?: BlinkRate; colour?: string }): string =>
    (g.blink ? `, ${FLASH_WORDS[g.blink]}` : "") + (g.colour ? `, in ${colourName(g.colour)}` : "");
  if (b.always) lines.push("Always on, reading no signal");
  else if (b.signal) {
    lines.push(`Lights by the shared conditions ${storedSignal(b.signal)?.name ?? b.signal}`);
    // What the lamp adds: alternatives of its own, or conditions that must
    // also hold. Its own groups are never the plain single-group form here.
    if (b.any_of && b.any_of.length > 0) {
      const how = b.pick === "latest" ? "the one that changed last wins" : "the brightest wins";
      lines.push(`or any of these, ${how}:`);
      for (const g of b.any_of)
        lines.push(`- ${g.conditions.map(condition).join(" and ")}${flash(g)}`);
    } else if (b.conditions.length > 0) {
      lines.push(`and ${b.conditions.map(condition).join("\nand ")}`);
      if (b.blink) lines.push(`Lit ${FLASH_WORDS[b.blink]}`);
    }
  } else if (b.same_as) {
    const elsewhere = b.same_as_device && b.same_as_device !== b.device;
    lines.push(`Matches ${b.same_as}${elsewhere ? ` on ${deviceName(b.same_as_device!)}` : ""}`);
  } else if (groups.length === 0) lines.push("Unassigned, so driven off");
  else if (groups.length === 1) {
    lines.push(groups[0]!.conditions.map(condition).join("\nand "));
    if (b.blink) lines.push(`Lit ${FLASH_WORDS[b.blink]}`);
  } else {
    const how = b.pick === "latest" ? "the one that changed last wins" : "the brightest wins";
    lines.push(`Any of these, ${how}:`);
    for (const g of groups) lines.push(`- ${g.conditions.map(condition).join(" and ")}${flash(g)}`);
  }
  // The row's colour: its own conditions', always or a mirror's, and any
  // alternative naming none.
  if (b.colour) lines.push(`In ${colourName(b.colour)}`);
  if (b.on !== null) lines.push(`Lit at ${b.on}`);
  if (b.off !== 0) lines.push(`Off at ${b.off}`);
  if (b.note) lines.push(`Note: ${b.note}`);
  return lines.join("\n");
}

/**
 * The editable cell for one lamp: every condition, and the controls to add one.
 *
 * Conditions read as a sentence until the pencil is clicked. A profile is read
 * far more often than it is changed, and a wall of dropdowns is harder to check
 * at a glance than a line of text. Editing is deliberate, and the delete button
 * exists only while a row is open, so nothing is one stray click from gone.
 *
 * Rebuilt wholesale on each change rather than patched. A binding has a handful
 * of conditions, so the cost is nothing, and it removes a class of bug where
 * the controls and the data drift apart.
 */
export function bindingEditor(opts: BindingEditorOptions): HTMLElement {
  const { binding, led, signals } = opts;
  const byId = new Map(signals.map((s) => [s.id, s]));
  // The lamp's own colour, on a lamp that has colour. A stored signal's
  // conditions are not a lamp's and carry none.
  const ownColour = opts.conditionsOnly ? null : (led.colour ?? null);
  const host = el("div", { class: "binding" });

  // Keyed on the condition itself rather than its index, so deleting one does
  // not silently open whichever row slid up into its place.
  //
  // The value is how the condition looked when editing began, which is what
  // cancel restores. `null` means it did not exist before, so cancelling a
  // freshly added condition removes it rather than restoring an empty row.
  const editing = new Map<Condition, Condition | null>();

  function changed(): void {
    opts.onChange();
    render();
  }

  function committed(): void {
    opts.onCommit();
    changed();
  }

  /**
   * Drop empty alternatives, and collapse a single survivor back to a plain
   * condition list.
   *
   * `any_of` with one branch means exactly what `conditions` means, and leaving
   * the file in that state would ship two spellings of one thing. Not on a lamp
   * lit by shared conditions, where one alternative of its own is an OR beside
   * them and its own conditions are an AND.
   */
  function normalise(): void {
    const branches = binding.any_of ?? [];
    for (let i = branches.length - 1; i >= 0; i -= 1) {
      if ((branches[i]?.conditions.length ?? 0) === 0) branches.splice(i, 1);
    }
    if (branches.length === 1 && !binding.signal) {
      binding.conditions = branches[0]?.conditions ?? [];
      // The survivor's flash goes with its conditions.
      const blink = branches[0]?.blink;
      if (blink) binding.blink = blink;
      else delete binding.blink;
      // Its colour too. One naming none goes on showing the row's.
      const colour = branches[0]?.colour;
      if (colour) binding.colour = colour;
      binding.any_of = [];
    }
    // Choosing between alternatives means nothing without two of them, and
    // the profile check rejects it. The shared conditions are one.
    if (branches.length < (binding.signal ? 1 : 2)) delete binding.pick;
  }

  function viewRow(condition: Condition, signal: SignalView | undefined): HTMLElement {
    const text = el("div", { class: "grow" });
    if (signal) {
      text.append(
        el("div", { class: "named desc" }, signal.description, hintFor(signal)),
        el(
          "span",
          { class: "sub" },
          el("code", {}, condition.source),
          el("span", { class: "test" }, describeTest(condition.on_when, signal)),
        ),
      );
      const replaced = replacedNote(signal);
      if (replaced) text.append(replaced);
    } else {
      // A signal this module does not have is called out rather than quietly
      // rendered, because the lamp it drives will never light.
      text.append(
        el("span", { class: "bad" }, `${condition.source} is not a signal in this module`),
        el(
          "span",
          { class: "sub" },
          el("span", { class: "test" }, describeTest(condition.on_when, undefined)),
        ),
      );
    }

    // Under the signal, so the reason sits with what it is about.
    text.append(flagSlot(condition));
    const row = el("div", { class: "condition-view" }, text);
    row.append(
      iconButton("pencil", "\u270E", "Edit this condition", () => {
        editing.set(condition, structuredClone(condition));
        render();
      }),
    );
    return row;
  }

  function editRow(
    group: Branch,
    condition: Condition,
    signal: SignalView | undefined,
  ): HTMLElement {
    const select = el("select", { class: "test" });
    for (const kind of Object.keys(TEST_LABELS) as TestKind[]) {
      select.append(el("option", { value: kind }, TEST_LABELS[kind]));
    }
    select.value = testKind(condition.on_when);
    select.addEventListener("change", () => {
      condition.on_when = convert(condition.on_when, select.value as TestKind, signal);
      changed();
    });

    return el(
      "div",
      { class: "condition-edit" },
      // The flag goes inside the picker's column. As a sibling it would be
      // another item in this flex row and squeeze the picker to nothing.
      under(
        signalPicker({
          // Text signals are hidden here. A condition compares a number, so one
          // that reports characters could never satisfy it, and offering it would
          // be offering a choice that silently never lights the lamp. They belong
          // to display fields, which is where they are offered.
          signals: signals.filter((s) => !s.text),
          value: condition.source,
          onPick: (id) => {
            const wasUnset = condition.source === "";
            condition.source = id;
            // Only fill in a test for a condition that never had one chosen, so
            // swapping the signal under a tuned window does not discard it.
            if (wasUnset) condition.on_when = defaultTest(byId.get(id), led);
            changed();
          },
        }),
        flagSlot(condition),
      ),
      el("div", { class: "test-row" }, select, valueControls(condition, signal, changed)),
      el(
        "div",
        { class: "row-actions" },
        iconButton("done", "\u2713", "Keep these changes", () => {
          editing.delete(condition);
          opts.onCommit();
          render();
        }),
        iconButton("cancel", "\u2715", "Discard changes to this condition", () => {
          const before = editing.get(condition);
          editing.delete(condition);
          if (before === null || before === undefined) {
            // It was added during this edit, so undoing that means removing it.
            const at = group.conditions.indexOf(condition);
            if (at >= 0) group.conditions.splice(at, 1);
            normalise();
          } else {
            // Restored in place, so the list keeps its order and the object
            // identity the editing map is keyed on stays valid.
            condition.source = before.source;
            condition.on_when = structuredClone(before.on_when);
          }
          changed();
        }),
        iconButton("trash", "\u{1F5D1}", "Delete this condition", () => {
          // Asked for the same way the profile-level Reset asks, and for the
          // same reason: it is a small red button next to two harmless ones,
          // and a misclick would otherwise be silent and unrecoverable once
          // the profile is saved.
          const what = condition.source
            ? `${condition.source} ${describeTest(condition.on_when, signal)}`
            : "this unfinished condition";
          const groups = groupsOf(binding);
          const last = groups.length === 1 && group.conditions.length === 1;
          const consequence = !last
            ? `\n\n${led.name} will still need its other condition(s) to light.`
            : binding.signal
              ? `\n\n${led.name} will light by the shared conditions alone.`
              : `\n\n${led.name} will be left unassigned, which means it is driven off.`;
          void confirmAction(`Delete this condition?\n\n${what}${consequence}`, "Delete").then(
            (ok) => {
              if (!ok) return;
              const at = group.conditions.indexOf(condition);
              if (at >= 0) group.conditions.splice(at, 1);
              editing.delete(condition);
              normalise();
              committed();
            },
          );
        }),
      ),
    );
  }

  /**
   * The lamp is simply on, with no signal behind it.
   *
   * Shown as its own row rather than as a condition, because it is the absence
   * of one. Brightness still comes from the Output column on a lamp that dims,
   * so "always on" and "always on at 40" are the same control.
   */
  function alwaysRow(): HTMLElement {
    const text = el(
      "div",
      { class: "grow" },
      el("span", { class: "desc" }, "Always on"),
      el(
        "span",
        { class: "sub" },
        el("span", { class: "test" }, "lit whenever this aircraft is loaded, reading no signal"),
      ),
    );
    const row = el("div", { class: "condition-view always" }, text);
    row.append(
      iconButton("cancel", "\u2715", "Stop driving this lamp", () => {
        binding.always = false;
        committed();
      }),
    );
    return row;
  }

  /**
   * This lamp follows another one.
   *
   * Shown as a row of its own rather than as a condition, because it reads no
   * signal: it takes whatever the other lamp resolved to.
   */
  function mirrorRow(target: string): HTMLElement {
    const on = binding.same_as_device ?? binding.device;
    const targets = opts.targets();
    const known = targets.some((t) => t.device === on && t.led.name === target);
    const where = on === binding.device ? "" : ` on ${opts.deviceName(on)}`;
    const text = el("div", { class: "grow" });
    if (known) {
      text.append(
        el("span", { class: "desc" }, `${target}${where}`),
        el("span", { class: "sub" }, el("span", { class: "test" }, "lit the same as that lamp")),
      );
    } else {
      text.append(
        el(
          "span",
          { class: "bad" },
          `${target} is not a lamp that dims on ${where ? opts.deviceName(on) : "this device"}`,
        ),
      );
    }

    const row = el("div", { class: "condition-view always" }, text);
    if (targets.length > 1) {
      // Grouped by panel, since the same lamp name turns up on several. The
      // value is the position in the list: a lamp name can hold a slash.
      const pick = el("select", { class: "test" });
      let group: HTMLElement | null = null;
      for (const [i, t] of targets.entries()) {
        if (!group || group.getAttribute("label") !== t.deviceName) {
          group = el("optgroup", { label: t.deviceName });
          pick.append(group);
        }
        group.append(el("option", { value: String(i) }, t.led.label || t.led.name));
      }
      pick.value = String(targets.findIndex((t) => t.device === on && t.led.name === target));
      pick.addEventListener("change", () => {
        const chosen = targets[Number(pick.value)];
        if (!chosen) return;
        pointAt(chosen);
        committed();
      });
      row.append(pick);
    }
    row.append(
      iconButton("cancel", "\u2715", "Stop matching another lamp", () => {
        binding.same_as = null;
        delete binding.same_as_device;
        committed();
      }),
    );
    return row;
  }

  /**
   * This lamp lights by a stored signal of lamp conditions.
   *
   * A row of its own, like a mirror: the conditions are the signal's, edited
   * in Shared Conditions at the top of the profile, and this lamp brings its
   * own brightness and whatever it adds below them.
   */
  function signalRow(id: string): HTMLElement {
    const lamps = storedSignals().filter(isLampSignal);
    const chosen = lamps.find((s) => s.id === id);
    const text = el("div", { class: "grow" });
    if (chosen) {
      text.append(
        el("span", { class: "desc" }, chosen.name),
        el(
          "span",
          { class: "sub" },
          el("span", { class: "test" }, chosen.note || "shared conditions"),
        ),
      );
    } else {
      text.append(el("span", { class: "bad" }, `${id} is not among the shared conditions here`));
    }
    text.append(flagSlot(binding));
    const row = el("div", { class: "condition-view always" }, text);
    if (lamps.length > 1) {
      const pick = el("select", { class: "test" });
      for (const s of lamps) pick.append(el("option", { value: s.id }, s.name));
      pick.value = id;
      pick.addEventListener("change", () => {
        binding.signal = pick.value;
        committed();
      });
      row.append(pick);
    }
    row.append(
      iconButton("cancel", "\u2715", "Stop lighting by the shared conditions", () => {
        // Whatever the lamp added stays, as its own conditions.
        delete binding.signal;
        normalise();
        committed();
      }),
    );
    return row;
  }

  /** The device is written only when it is another one, as the file has it. */
  function pointAt(t: MirrorTarget): void {
    binding.same_as = t.led.name;
    if (t.device === binding.device) delete binding.same_as_device;
    else binding.same_as_device = t.device;
  }

  function addCondition(group: Branch): void {
    const fresh: Condition = { source: "", on_when: defaultTest(undefined, led) };
    group.conditions.push(fresh);
    editing.set(fresh, null);
    changed();
  }

  /**
   * Start a second, independent way for the lamp to light.
   *
   * The first alternative has to move the existing conditions into `any_of`,
   * because a binding carries one form or the other and never both. Beside
   * shared conditions there is nothing to move: they are the first.
   */
  function addAlternative(): void {
    const fresh: Condition = { source: "", on_when: defaultTest(undefined, led) };
    if (binding.signal) {
      binding.any_of = [...(binding.any_of ?? []), { conditions: [fresh] }];
    } else if (!binding.any_of || binding.any_of.length === 0) {
      // The lamp's flash goes with its conditions into the first alternative.
      const first: Branch = { conditions: binding.conditions };
      if (binding.blink) first.blink = binding.blink;
      // And its colour, so the new alternative starts at the lamp's own
      // rather than quietly taking the first one's.
      if (binding.colour) first.colour = binding.colour;
      binding.any_of = [first, { conditions: [fresh] }];
      binding.conditions = [];
      delete binding.blink;
      delete binding.colour;
    } else {
      binding.any_of.push({ conditions: [fresh] });
    }
    editing.set(fresh, null);
    changed();
  }

  function groupBlock(group: Branch, alternatives: boolean): HTMLElement {
    const block = el("div", { class: alternatives ? "group alt" : "group" });
    for (const [i, condition] of group.conditions.entries()) {
      const signal = byId.get(condition.source);
      // A condition with no signal yet has nothing to read, so it opens itself.
      const open = editing.has(condition) || condition.source === "";

      // "and" between conditions, because that is exactly what they mean and a
      // stacked list without it reads like a choice between them.
      if (i > 0) block.append(el("div", { class: "and" }, "and"));
      block.append(open ? editRow(group, condition, signal) : viewRow(condition, signal));
    }
    const add = el("button", { class: "add", type: "button" }, "+ Add condition (and)");
    add.title = "Another test that must also hold for this alternative to light the lamp.";
    add.addEventListener("click", () => addCondition(group));
    block.append(add);
    if (group.conditions.length > 0) {
      block.append(flashRow(flashOf(binding, group), colourFallback(alternatives)));
    }
    return block;
  }

  /**
   * What a block left at "the lamp's colour" shows, or null where no colour
   * is offered: on a lamp without colour, and on the lamp's own conditions
   * beside shared ones, whose colour is the row's, set under the shared
   * conditions.
   */
  function colourFallback(alternatives: boolean): string | null {
    if (!ownColour) return null;
    if (!alternatives) return binding.signal ? null : ownColour;
    return binding.colour ?? ownColour;
  }

  /** A colour for `holder`, or the colour it falls back to, named. */
  function colourSelect(holder: { colour?: string }, fallback: string): HTMLSelectElement {
    const pick = el("select", { class: "test" });
    pick.append(el("option", { value: "" }, `the lamp's colour (${colourName(fallback)})`));
    for (const [hex, name] of colourOptions(holder.colour)) {
      pick.append(el("option", { value: hex }, name));
    }
    pick.value = holder.colour?.toUpperCase() ?? "";
    pick.addEventListener("change", () => {
      if (pick.value) holder.colour = pick.value;
      else delete holder.colour;
      committed();
    });
    return pick;
  }

  const COLOUR_INFO =
    "On a light that has colour. The group lighting the lamp gives the colour, and between " +
    "two holding at once the first listed wins, so list the one that matters most first. " +
    "The lamp's colour is the one set for this light in User Devices. Dark is dark in any colour.";

  /**
   * The row's colour where it has no blocks to carry one: always on, matching
   * another lamp, which keeps its own colour whatever that lamp shows, or lit
   * by shared conditions, which carry none.
   */
  function colourRow(): HTMLElement {
    return el(
      "div",
      { class: "meta with-info" },
      "Lit in ",
      colourSelect(binding, ownColour!),
      infoIcon(
        "About colour",
        binding.same_as
          ? "A lamp matching another takes its brightness and keeps its own colour, since the " +
              "lamp it follows may have none."
          : COLOUR_INFO,
      ),
    );
  }

  /**
   * As DCS shows it or flashing, at the end of a block of conditions. On a
   * stored signal's blocks it is the flash of every lamp lit by the signal.
   * No flash is not "steady": the lamp still follows a signal DCS flashes.
   */
  function flashRow(
    holder: { blink?: BlinkRate; colour?: string },
    colour: string | null,
  ): HTMLElement {
    const pick = el("select", { class: "test" });
    pick.append(
      el("option", { value: "" }, "as DCS shows it"),
      el("option", { value: "slow" }, "flashing slowly, twice a second"),
      el("option", { value: "fast" }, "flashing fast, three times a second"),
    );
    pick.value = holder.blink ?? "";
    pick.addEventListener("change", () => {
      if (pick.value === "slow" || pick.value === "fast") holder.blink = pick.value;
      else delete holder.blink;
      committed();
    });
    const row = el(
      "div",
      { class: "meta with-info" },
      "While this holds, the lamp is ",
      pick,
      infoIcon(
        "About flashing",
        "For a lamp DCS does not flash itself. Where the cockpit lamp flashes, its signal " +
          "flashes too and the lamp already follows it; a flash set here on top beats " +
          "against it and looks broken. Every lamp flashing at one rate flashes in step.",
      ),
    );
    if (colour !== null) {
      row.append(" in ", colourSelect(holder, colour), infoIcon("About colour", COLOUR_INFO));
    }
    return row;
  }

  function render(): void {
    host.replaceChildren();

    // Always-on and conditions are mutually exclusive: one reads signals and
    // the other deliberately reads none, so showing both would be a lie about
    // which one is in force.
    if (binding.always) {
      host.append(alwaysRow());
      if (ownColour) host.append(colourRow());
      appendFooter();
      return;
    }

    if (binding.same_as) {
      host.append(mirrorRow(binding.same_as));
      if (ownColour) host.append(colourRow());
      appendFooter();
      return;
    }

    if (binding.signal) {
      host.append(signalRow(binding.signal));
      if (ownColour) host.append(colourRow());
      appendAdded();
      appendFooter();
      return;
    }

    const groups = groupsOf(binding);
    const alternatives = groups.length > 1;

    if (groups.every((g) => g.conditions.length === 0)) {
      // An undecided lamp gets the two ways to start. Always-on is not offered
      // on a configured lamp, where choosing it would discard existing work.
      const assign = el(
        "button",
        { class: "add", type: "button" },
        opts.conditionsOnly ? "+ Add condition" : "Assign a signal",
      );
      const first = groups[0] ?? { conditions: binding.conditions };
      assign.title = opts.conditionsOnly
        ? "Add a test on a DCS-BIOS signal that lights these conditions."
        : "Light this lamp from a DCS-BIOS signal, such as a cockpit lamp or a dimmer.";
      assign.addEventListener("click", () => addCondition(first));
      // A stored signal's conditions have nothing but conditions to offer.
      if (opts.conditionsOnly) {
        host.append(el("div", { class: "choices" }, assign));
        return;
      }
      const on = el("button", { class: "add", type: "button" }, "Always on");
      on.title = "Light this lamp whenever the aircraft is loaded, with no signal behind it.";
      on.addEventListener("click", () => {
        binding.always = true;
        committed();
      });
      const choices = el("div", { class: "choices" }, assign, on);

      // Only between lamps that dim, and only where there is another one to
      // point at, on this panel or any other.
      if (opts.targets().length > 0) {
        const match = el("button", { class: "add", type: "button" }, "Match another lamp");
        match.title = "Follow another dimmer, on this panel or another, so both move together.";
        match.addEventListener("click", () => {
          // Asked again: another lamp may have started following this one
          // since the button was drawn, and matching now would be a loop.
          const first = opts.targets()[0];
          if (first) pointAt(first);
          committed();
        });
        choices.append(match);
      }

      // One set of conditions for every lamp repeating a cockpit lamp,
      // offered where the module has any.
      const lamps = storedSignals().filter(isLampSignal);
      if (lamps.length > 0) {
        const use = el("button", { class: "add", type: "button" }, "Use shared conditions");
        use.title = "Light by shared conditions, made once in Shared Conditions.";
        use.addEventListener("click", () => {
          binding.signal = lamps[0]?.id;
          committed();
        });
        choices.append(use);
      }

      host.append(choices);
      appendFooter();
      return;
    }

    for (const [i, group] of groups.entries()) {
      // "or" between alternatives: any one of them lighting the lamp is enough.
      if (i > 0) host.append(el("div", { class: "or" }, "or"));
      host.append(groupBlock(group, alternatives));
    }

    host.append(alternativeButton());

    if (alternatives) {
      appendPick();
    } else if ((groups[0]?.conditions.length ?? 0) > 1) {
      host.append(el("div", { class: "meta" }, "The lamp lights only when every condition holds."));
    }

    appendFooter();
  }

  function alternativeButton(): HTMLElement {
    const alt = el("button", { class: "add", type: "button" }, "+ Add alternative (or)");
    alt.title = "Another way for this lamp to light, independent of the conditions above.";
    alt.addEventListener("click", addAlternative);
    return alt;
  }

  /** How the alternatives are picked between, under the last of them. */
  function appendPick(): void {
    // Brightest is OR for on/off tests. Latest is for a lamp that follows one
    // of several knobs with nothing saying which is in use: two seats with a
    // lighting knob each, where brightest would mean turning both down.
    const pick = el("select", { class: "test" });
    pick.append(
      el("option", { value: "brightest" }, "the brightest one"),
      el("option", { value: "latest" }, "the one whose signal moved last"),
    );
    pick.value = binding.pick ?? "brightest";
    pick.addEventListener("change", () => {
      if (pick.value === "latest") binding.pick = "latest";
      else delete binding.pick;
      changed();
    });
    host.append(
      el(
        "div",
        { class: "meta with-info" },
        "When more than one alternative could light the lamp, use ",
        pick,
        infoIcon(
          "About picking an alternative",
          "The one whose signal moved last suits a knob per seat with no signal for which seat is in use: the knob turned last drives the lamp. Until one moves, the brightest does.",
        ),
      ),
      el("div", { class: "meta" }, "Within an alternative, every condition must hold."),
    );
  }

  /**
   * What a lamp lit by shared conditions adds of its own: conditions that
   * must hold as well (and), or alternatives that light it too (or). Both
   * are offered until one is used, and then only that one extends; taking
   * its last condition away offers both again.
   */
  function appendAdded(): void {
    const own = binding.any_of ?? [];
    if (own.length > 0) {
      for (const group of own) {
        host.append(el("div", { class: "or" }, "or"));
        host.append(groupBlock(group, true));
      }
      host.append(alternativeButton());
      appendPick();
      return;
    }
    // Shared with the binding, so adding to it adds to the lamp's own.
    const mine: Branch = { conditions: binding.conditions };
    if (mine.conditions.length > 0) {
      host.append(el("div", { class: "and" }, "and"));
      host.append(groupBlock(mine, false));
      host.append(
        el(
          "div",
          { class: "meta" },
          "The lamp lights only when the shared conditions and every condition here hold.",
        ),
      );
      return;
    }
    const and = el("button", { class: "add", type: "button" }, "+ Add condition (and)");
    and.title = "A test that must hold as well as the shared conditions for this lamp to light.";
    and.addEventListener("click", () => addCondition(mine));
    host.append(el("div", { class: "choices" }, and, alternativeButton()));
  }

  /**
   * What sits under every lamp whatever form its binding takes.
   *
   * The note belongs on all of them, the unassigned ones most of all: six
   * lamps in the A-10C default are left unassigned with the reasoning in a
   * note, and a lamp with no conditions is exactly the one a reader has the
   * most questions about.
   */
  function appendFooter(): void {
    if (opts.conditionsOnly) return;
    // The note on the left, Reset alone in the corner. Reset is the only
    // control in this cell that throws work away, and it was sitting at the
    // bottom of the same stack as the buttons that add things, one slip from
    // the last of them.
    const footer = el("div", { class: "binding-footer" });
    footer.append(noteEditor(binding, "lamp", opts.onChange));
    appendRevert(footer);
    host.append(footer);
  }

  /**
   * The ways back for this lamp, in the same place on every lamp.
   *
   * Undo unsaved changes puts it back the way the profile was last saved, and
   * is there only while there is something to undo. Reset this lamp puts it
   * back the way it shipped, on every lamp with a shipped version, and is
   * disabled while the lamp already matches so it is never a no-op. A profile
   * the user made has only the first; a shipped one with edits has both.
   */
  function appendRevert(into: HTMLElement): void {
    const saved = opts.saved?.();
    if (saved && meaningfulPart(saved) !== meaningfulPart(binding)) {
      const undo = el("button", { class: "add revert", type: "button" }, "Undo unsaved changes");
      undo.title =
        "Put this lamp back the way the profile was last saved. No other lamp is touched.";
      undo.addEventListener("click", () => void confirmPutBack(saved, "saved"));
      into.append(undo);
    }
    const shipped = opts.shipped;
    if (!shipped) return;
    const revert = el("button", { class: "add revert", type: "button" }, "Reset this lamp");
    if (meaningfulPart(shipped) === meaningfulPart(binding)) {
      revert.disabled = true;
      revert.title = "This lamp matches how it shipped.";
    } else {
      revert.title = "Put this lamp back the way it shipped. No other lamp is touched.";
      revert.addEventListener("click", () => void confirmPutBack(shipped, "shipped"));
    }
    into.append(revert);
  }

  /** Asks first, showing both setups, so neither way back is taken blind. */
  async function confirmPutBack(to: Binding, how: "shipped" | "saved"): Promise<void> {
    const question =
      (how === "shipped"
        ? `Reset ${led.name} to how it shipped?\n\n`
        : `Undo the unsaved changes to ${led.name}?\n\n`) +
      `Now:\n${describeBinding(binding, byId, opts.deviceName)}\n\n` +
      `${how === "shipped" ? "Shipped" : "Saved"}:\n${describeBinding(to, byId, opts.deviceName)}\n\n` +
      "No other lamp is touched.";
    if (!(await confirmAction(question, how === "shipped" ? "Reset" : "Undo"))) return;
    binding.conditions = structuredClone(to.conditions);
    binding.any_of = structuredClone(to.any_of ?? []);
    if (to.pick) binding.pick = to.pick;
    else delete binding.pick;
    if (to.blink) binding.blink = to.blink;
    else delete binding.blink;
    if (to.colour) binding.colour = to.colour;
    else delete binding.colour;
    binding.always = to.always ?? false;
    if (to.signal) binding.signal = to.signal;
    else delete binding.signal;
    binding.same_as = to.same_as ?? null;
    if (to.same_as_device) binding.same_as_device = to.same_as_device;
    else delete binding.same_as_device;
    binding.on = to.on;
    binding.off = to.off;
    binding.note = to.note;
    editing.clear();
    committed();
  }

  render();
  opts.onRedraw?.(render);
  return host;
}
