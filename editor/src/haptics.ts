// Editing a haptic profile: a card for each effect, with a Try button on the
// card and what can be adjusted inside it. Opened from Grip vibration. See
// docs/HAPTICS.md, "Editing" and "Try".

import {
  hapticsDelete,
  hapticsEffect,
  hapticsExport,
  hapticsFamily,
  hapticsGive,
  hapticsImport,
  hapticsImportPick,
  hapticsMatch,
  hapticsOpen,
  hapticsSave,
  hapticsSaveAs,
  hapticsSaved,
  hapticsTry,
  hapticsTryStop,
  hapticsUsers,
  openDiscord,
} from "./api";
import { confirmAction } from "./confirm";
import { hapticGraph, type HapticGraph } from "./haptic-graph";
import type {
  GripKind,
  HapticChoice,
  HapticEdits,
  HapticEffect,
  HapticImport,
  HapticKind,
  HapticOpened,
  HapticSettings,
  HapticUser,
} from "./types";

/** What each effect is called and when it plays, in the order listed. */
const EFFECTS: [string, string, string][] = [
  ["Leaf_fireCannonShells", "Cannon", "Each round fired"],
  ["Leaf_payloadStations", "Weapon release", "A bomb, missile or tank leaving"],
  ["Leaf_gearTouchGorund", "Touchdown", "Wheels meeting the ground"],
  ["Leaf_gearInFlight", "Gear moving", "Gear on its way up or down"],
  ["Leaf_dscGearBuffet", "Gear buffet", "Gear down in flight, stronger with speed"],
  ["Leaf_speedbrakes", "Speedbrakes", "Speedbrakes out, stronger with speed"],
  ["Leaf_angleOfAttackWithPayload", "Angle of attack, with stores", "High angle of attack"],
  ["Leaf_angleOfAttackWithNoPayload", "Angle of attack, no stores", "High angle of attack"],
  ["Leaf_dscTurbulence", "Turbulence", "Rough air and a bumpy runway"],
  ["Leaf_verticalVelocity", "Climb and descent", "A fast climb or dive"],
  ["Leaf_trueAirSpeed", "Airspeed", "True airspeed"],
  ["Leaf_engineThrust", "Acceleration", "Speeding up and slowing down"],
  ["Leaf_elevatorSurface", "Elevator", "Elevator movement"],
  ["Leaf_elevonSurface", "Ailerons", "Aileron movement"],
  ["Leaf_rudderSurface", "Rudder", "Rudder movement"],
  ["Leaf_rateOfAngleOfAttackWithPayload", "Pitch rate, with stores", "Angle of attack changing"],
  ["Leaf_rateOfAngleOfAttackWithNoPayload", "Pitch rate, no stores", "Angle of attack changing"],
  ["Leaf_xNormalWithPayload", "Forward G, with stores", "G along the aircraft"],
  ["Leaf_xNormalWithNoPayload", "Forward G, no stores", "G along the aircraft"],
  ["Leaf_yNormalWithPayload", "Vertical G, with stores", "G through the seat"],
  ["Leaf_yNormalWithNoPayload", "Vertical G, no stores", "G through the seat"],
  ["Leaf_zNormalWithPayload", "Side G, with stores", "G across the aircraft"],
  ["Leaf_zNormalWithNoPayload", "Side G, no stores", "G across the aircraft"],
];

const GEAR_BUFFET = "Leaf_dscGearBuffet";

/** Those the profile plays first, each group in the order above. */
function inOrder(effects: HapticEffect[]): HapticEffect[] {
  const place = (e: HapticEffect): number => {
    const at = EFFECTS.findIndex(([key]) => key === e.key);
    return (e.now.enable ? 0 : 1000) + (at < 0 ? EFFECTS.length : at);
  };
  return [...effects].sort((a, b) => place(a) - place(b));
}

type Child = Node | string;

function el<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  cls: string,
  ...children: Child[]
): HTMLElementTagNameMap[K] {
  const node = document.createElement(tag);
  if (cls) node.className = cls;
  node.append(...children);
  return node;
}

function button(text: string, cls = ""): HTMLButtonElement {
  const b = el("button", cls, text);
  b.type = "button";
  return b;
}

/** The shipped profiles, as the dropdowns name them. */
export const SHIPPED: [HapticChoice["profile"], string][] = [
  ["fixed-wing", "Fixed wing"],
  ["rotary-gear-buffet", "Rotary (gear buffet)"],
  ["rotary", "Rotary (no gear buffet)"],
];

/** Each Rotary, and what the other is called. */
const TWINS: [HapticChoice["profile"], string][] = [
  ["rotary", "Rotary (gear buffet)"],
  ["rotary-gear-buffet", "Rotary (no gear buffet)"],
];

/** What a shipped profile is for. Null for a name that is not one of them. */
function kindOf(shipped: string | undefined): HapticKind | null {
  if (shipped === "rotary-gear-buffet") return "rotary";
  return shipped === "rotary" || shipped === "fixed-wing" ? shipped : null;
}

/**
 * Whether a profile, shipped or made from `base`, is for aircraft of `kind`.
 * One that does not say what it was made from is for any, and so is every
 * profile while the kind is not known.
 */
export function suits(base: string | undefined, kind: HapticKind | null): boolean {
  const its = kindOf(base);
  return kind === null || its === null || its === kind;
}

/** The shipped profiles offered for an aircraft. */
export function shippedFor(kind: HapticKind | null, fixedGear: boolean): typeof SHIPPED {
  // The converter leaves gear buffet out for gear that is always down.
  return SHIPPED.filter(
    ([value]) => suits(value, kind) && !(fixedGear && value === "rotary-gear-buffet"),
  );
}

/** What the window needs to know about where it was opened from. */
export interface HapticEditing {
  choice: HapticChoice;
  /** The aircraft's own file. */
  file: string;
  /** What the choice is called in the dropdown. */
  name: string;
  grip: GripKind;
  /** The aircraft's gear is fixed, so gear buffet is not offered. */
  fixedGear: boolean;
  /** A new profile was saved: choose it for these grips of the aircraft. */
  chosen: (choice: HapticChoice, grips: GripKind[]) => void;
  /** The profile open has another name, which the dropdowns show. */
  renamed: () => void;
  /** A saved profile was deleted, and what plays in its place wherever it was. */
  deleted: (id: string, replacement: HapticChoice) => void;
}

/**
 * Confirm keeping a new profile and what to call it, starting from `suggested`,
 * with `more` under the name. A name `save` refuses is said here, with the box
 * still open to change it, and so is what is `wrong` with the one suggested.
 */
function askName(
  title: string,
  action: string,
  suggested: string,
  more: Child[],
  save: (name: string) => Promise<void>,
  wrong = "",
): void {
  const dialog = el("dialog", "picker confirm");
  const input = el("input", "");
  input.value = suggested;
  input.spellcheck = false;
  const problem = el("p", "meta bad");
  problem.textContent = wrong;
  problem.hidden = wrong === "";
  const cancel = button("Cancel");
  const go = button(action, "primary");
  dialog.append(
    el("h2", "", title),
    el("label", "field", "Name", input),
    ...more,
    problem,
    el("div", "actions", cancel, go),
  );
  const ready = (): void => {
    go.disabled = input.value.trim() === "";
  };
  let saving = false;
  const submit = async (): Promise<void> => {
    if (saving || go.disabled) return;
    saving = true;
    try {
      await save(input.value.trim());
      dialog.close();
    } catch (e) {
      problem.textContent = String(e);
      problem.hidden = false;
      input.focus();
    }
    saving = false;
  };
  input.addEventListener("input", () => {
    problem.hidden = true;
    ready();
  });
  input.addEventListener("keydown", (e) => {
    if (e.key !== "Enter") return;
    // Or the same press goes on to the button of whatever is asked next.
    e.preventDefault();
    if (!e.repeat) void submit();
  });
  go.addEventListener("click", () => void submit());
  cancel.addEventListener("click", () => dialog.close());
  dialog.addEventListener("close", () => dialog.remove());
  document.body.append(dialog);
  dialog.showModal();
  ready();
  input.select();
}

/** The other aircraft of a profile's kind, for each kind of grip. */
interface Family {
  grip: GripKind;
  kind: string;
  others: HapticUser[];
}

const GRIPS: [GripKind, string][] = [
  ["throttle", "Throttle grip"],
  ["stick", "Stick grip"],
];

/** Those `made` is for besides the one in `file`, which is empty for none. */
async function familiesOf(made: HapticChoice, file: string): Promise<Family[]> {
  return Promise.all(
    GRIPS.map(async ([grip]) => {
      const { kind, others } = await hapticsFamily(made, grip, file);
      return { grip, kind: kind.toLowerCase(), others };
    }),
  );
}

/**
 * Ask which aircraft play a profile just kept, and on which grips: every one
 * of its kind, or only `one`, the aircraft open or none. Names those that would
 * lose a choice somebody made for them. Null when closed without an answer.
 */
function askWhere(
  name: string,
  one: string,
  families: Family[],
): Promise<{ all: boolean; grips: GripKind[] } | null> {
  return new Promise((resolve) => {
    const kind = families[0]?.kind ?? "";
    const only = button(one);
    const all = button(`All ${kind} aircraft`, "primary");
    const boxes = GRIPS.map(([grip, label]) => {
      const box = el("input", "");
      box.type = "checkbox";
      box.checked = true;
      box.addEventListener("change", () => sync());
      return { grip, box, row: el("label", "", box, el("span", "", label)) };
    });
    const what = el("p", "meta");
    const lost = el("p", "meta");
    const dialog = el(
      "dialog",
      "picker confirm",
      el("h2", "", `Which aircraft should play ${name}?`),
      el("div", "checklist", ...boxes.map((b) => b.row)),
      what,
      lost,
      el("div", "actions", only, all),
    );
    const ticked = (): GripKind[] => boxes.filter((b) => b.box.checked).map((b) => b.grip);
    const sync = (): void => {
      const chosen = families.filter((f) => ticked().includes(f.grip));
      const count = new Set(chosen.flatMap((f) => f.others.map((o) => o.file))).size;
      only.disabled = chosen.length === 0;
      all.disabled = count === 0;
      what.textContent =
        chosen.length === 0
          ? "Tick at least one grip."
          : count === 0
            ? `No other ${kind} aircraft would change.`
            : `All ${kind} aircraft changes ${count}${one === THIS ? " more" : ""}, and saves ${count === 1 ? "it" : "them"} now. Any turned off stay off.`;
      const own = chosen
        .flatMap((f) => f.others)
        .filter((o) => o.own !== undefined)
        .map((o) => `${o.name} (${o.own ?? ""})`);
      lost.hidden = own.length === 0;
      lost.textContent = `These play a profile you chose, which it replaces: ${[...new Set(own)].join(", ")}.`;
    };
    let answer: { all: boolean; grips: GripKind[] } | null = null;
    all.addEventListener("click", () => {
      answer = { all: true, grips: ticked() };
      dialog.close();
    });
    only.addEventListener("click", () => {
      answer = { all: false, grips: ticked() };
      dialog.close();
    });
    dialog.addEventListener("close", () => {
      dialog.remove();
      resolve(answer);
    });
    sync();
    document.body.append(dialog);
    dialog.showModal();
    only.focus();
  });
}

const THIS = "Only this aircraft";

/** Have the others play `made` on `grips`. Returns how many do, and which do not and why. */
async function giveTo(
  made: HapticChoice,
  families: Family[],
  grips: GripKind[],
): Promise<{ given: number; failed: string[] }> {
  const files = new Set<string>();
  const failed = new Set<string>();
  // In turn: both grips are in the same files.
  for (const f of families.filter((f) => grips.includes(f.grip))) {
    for (const o of f.others) files.add(o.file);
    const names = f.others.map((o) => o.file);
    for (const why of await hapticsGive(made, f.grip, names)) failed.add(why);
  }
  return { given: files.size - failed.size, failed: [...failed] };
}

/**
 * A profile just kept from the aircraft in `file`, with `grip` open: ask which
 * aircraft play it and on which grips, have this one do so with `chosen`, and
 * `say` how it went. `how` is what was done. Closed without an answer, it is
 * for the grip it was opened from.
 */
async function offer(
  how: string,
  made: HapticChoice,
  called: string,
  grip: GripKind,
  file: string,
  chosen: (choice: HapticChoice, grips: GripKind[]) => void,
  say: (text: string, bad?: boolean) => void,
): Promise<void> {
  const kept = `${how} as ${called}`;
  say(`${kept}.`);
  let here = "";
  const play = (grips: GripKind[]): void => {
    chosen(made, grips);
    here = `${kept} and chosen for this aircraft's ${grips.join(" and ")}. Save the aircraft to fly with it.`;
    say(here);
  };
  try {
    const families = await familiesOf(made, file);
    const where = await askWhere(called, THIS, families);
    play(where?.grips ?? [grip]);
    if (!where?.all) return;
    const { given, failed } = await giveTo(made, families, where.grips);
    say(
      `${here} ${given} other ${families[0]?.kind ?? ""} aircraft play it from now on.` +
        (failed.length > 0 ? ` Not changed: ${failed.join("; ")}` : ""),
      failed.length > 0,
    );
  } catch (e) {
    if (here === "") play([grip]);
    say(`${here} The other aircraft were not changed: ${String(e)}`, true);
  }
}

/** The aircraft a file is imported for, and what to do with it. */
export interface HapticImporting {
  /** The aircraft's own file. */
  file: string;
  grip: GripKind;
  /** The shipped profiles it can be made for, those of the aircraft's kind. */
  bases: typeof SHIPPED;
  /** What the aircraft plays now, offered first where it is one of those. */
  now: HapticChoice;
  /** Play it on these grips of the aircraft. */
  chosen: (choice: HapticChoice, grips: GripKind[]) => void;
  say: (text: string) => void;
}

/**
 * Say why a file was not imported. One in a format nobody here knows may mean
 * SimAppPro has changed its own, so ask for the file.
 */
function sayRefused(path: string, refused: NonNullable<HapticImport["refused"]>): void {
  const problem = el("p", "meta bad");
  problem.hidden = true;
  const close = button("Close");
  const actions = el("div", "actions", close);
  const dialog = el(
    "dialog",
    "picker confirm",
    el("h2", "", "This file could not be imported"),
    el("p", "meta", refused.why),
    el("p", "meta path", path),
  );
  if (refused.unknown_format) {
    dialog.append(
      el(
        "p",
        "meta",
        "If it came from SimAppPro, its format may have changed. Please send the file in #help on Discord, so it can be supported.",
      ),
    );
    const ask = button("Open Discord", "primary");
    ask.addEventListener("click", () => {
      openDiscord().catch((e: unknown) => {
        problem.textContent = String(e);
        problem.hidden = false;
      });
    });
    actions.append(ask);
  }
  dialog.append(problem, actions);
  close.addEventListener("click", () => dialog.close());
  dialog.addEventListener("close", () => dialog.remove());
  document.body.append(dialog);
  dialog.showModal();
  close.focus();
}

/**
 * Copy in a haptic profile from a file, `path` or one asked for, once its name
 * and which of `bases` it is made for are confirmed. With no `now` to go by,
 * what it is for has to be chosen: nothing in the file says.
 */
async function copyIn(
  path: string | null,
  bases: typeof SHIPPED,
  now: HapticChoice | null,
  done: (made: HapticChoice, name: string) => void,
): Promise<void> {
  const picked = await hapticsImportPick(path);
  if (!picked) return;
  if (picked.refused) {
    sayRefused(picked.path, picked.refused);
    return;
  }
  const base = el("select", "", ...bases.map(([value, label]) => new Option(label, value)));
  const from = picked.base ?? now?.profile;
  if (!picked.base && !now) {
    const none = new Option("Choose one", "");
    none.disabled = true;
    base.prepend(none);
    base.value = "";
  } else if (bases.some(([value]) => value === from)) base.value = from ?? "";
  askName(
    "Import this haptic profile?",
    "Import",
    picked.suggested,
    [
      el("label", "field", "Made for", base),
      // One exported here has them all.
      picked.base
        ? ""
        : el(
            "p",
            "meta",
            "Gear buffet and turbulence, which SimAppPro does not have, are added as that profile has them. Any other effect the file leaves out is added turned off. The file itself is not changed.",
          ),
    ],
    async (name) => {
      if (base.value === "") throw "Choose what it is made for.";
      const id = await hapticsImport(picked.path, name, base.value as HapticChoice["profile"]);
      done({ profile: "custom", user: id }, name);
    },
    picked.taken,
  );
}

/** Copy in the file an aircraft plays, then ask where the copy is played. */
export function importHaptics(path: string, to: HapticImporting): Promise<void> {
  return copyIn(path, to.bases, to.now, (made, name) => {
    void offer("Imported", made, name, to.grip, to.file, to.chosen, to.say);
  });
}

/**
 * Import from the profile list, with no aircraft open: ask for a file, then
 * whether the aircraft it is made for play it, and on which grips.
 */
export function importToLibrary(
  say: (text: string) => void,
  failed: (e: unknown) => void,
): Promise<void> {
  return copyIn(null, SHIPPED, null, (made, name) => {
    void giveAll(made, name, say).catch(failed);
  });
}

async function giveAll(
  made: HapticChoice,
  name: string,
  say: (text: string) => void,
): Promise<void> {
  const here = `Imported as ${name}.`;
  say(`${here} Choose it under Grip vibration in an aircraft's profile.`);
  const families = await familiesOf(made, "");
  if (families.every((f) => f.others.length === 0)) return;
  const where = await askWhere(name, "Not yet", families);
  if (!where?.all) return;
  const { given, failed } = await giveTo(made, families, where.grips);
  if (failed.length > 0) throw `${here} Not changed: ${failed.join("; ")}`;
  say(`${here} ${given} ${families[0]?.kind ?? ""} aircraft play it from now on.`);
}

/**
 * Confirm deleting a saved profile, and what the aircraft that play it play
 * instead: the shipped one it was made from, or another of that kind. A refusal
 * is said here, with nothing deleted.
 */
async function askDelete(
  id: string,
  name: string,
  here: string,
  gone: (replacement: HapticChoice) => void,
): Promise<void> {
  const [saved, users] = await Promise.all([hapticsSaved(), hapticsUsers(id)]);
  const names = users.map((u) => u.name);
  // Chosen on the page and not saved yet still counts.
  if (!users.some((u) => u.file === here)) names.push("this aircraft (not saved yet)");
  const base = saved.find((s) => s.id === id)?.base;
  // Only those made for the same aircraft: several change at once, and the other
  // Rotary would take gear buffet from them, or bring it.
  const known = (b: string | undefined): boolean => SHIPPED.some(([value]) => value === b);
  const alike = (b: string | undefined): boolean => b === base || !known(b) || !known(base);
  const target = el(
    "select",
    "",
    ...SHIPPED.filter(([value]) => alike(value)).map(([value, label]) => new Option(label, value)),
    ...saved
      .filter((s) => s.id !== id && alike(s.base))
      .map((s) => new Option(s.name, `user:${s.id}`)),
  );
  const problem = el("p", "meta bad");
  problem.hidden = true;
  const cancel = button("Cancel");
  const go = button("Delete", "danger");
  const dialog = el(
    "dialog",
    "picker confirm",
    el("h2", "", `Delete ${name}?`),
    el("p", "meta", "The profile is removed and cannot be recovered."),
    el("p", "meta", `It is used by ${names.join(", ")}.`),
    el("label", "field", "Play this there instead", target),
    problem,
    el("div", "actions", cancel, go),
  );
  cancel.addEventListener("click", () => dialog.close());
  go.addEventListener("click", () => {
    const v = target.value;
    const replacement: HapticChoice = v.startsWith("user:")
      ? { profile: "custom", user: v.slice(5) }
      : { profile: v as HapticChoice["profile"] };
    go.disabled = true;
    hapticsDelete(id, replacement).then(
      () => {
        dialog.close();
        gone(replacement);
      },
      (e: unknown) => {
        problem.textContent = String(e);
        problem.hidden = false;
        go.disabled = false;
      },
    );
  });
  dialog.addEventListener("close", () => dialog.remove());
  document.body.append(dialog);
  dialog.showModal();
  cancel.focus();
}

/**
 * Edit the haptic profile chosen, one card per effect. Nothing is written until
 * Save or Save as new, and Try plays the changes before either.
 */
export function editHaptics(from: HapticEditing): void {
  const { grip, fixedGear } = from;
  let { choice, name } = from;
  let edits: HapticEdits = {};

  const dialog = el("dialog", "picker haptic-effects");
  const h2 = el("h2", "");
  const lead = el(
    "p",
    "meta",
    `Open a card to adjust it. Try plays it on the ${grip} as it is set here, saved or not. The converter has to be running; DCS does not.`,
  );
  const list = el("div", "effects");
  const status = el("p", "meta");
  status.hidden = true;
  const nameInput = el("input", "");
  nameInput.spellcheck = false;
  nameInput.setAttribute("aria-label", "Name of this profile");
  /** A free name for a new profile made from this one. */
  let suggested = "";
  /** The new name typed, for a profile saved here. Null while it is the same. */
  const newName = (): string | null => {
    const typed = nameInput.value.trim();
    return nameInput.readOnly || typed === name ? null : typed;
  };
  const close = button("Close");
  const saveAs = button("Save as new");
  const save = button("Save", "primary");
  // All of it in view however far the cards are scrolled.
  const bar = el(
    "div",
    "actions bar",
    status,
    el("label", "name", "Name", nameInput),
    saveAs,
    close,
    save,
  );
  // Only for one saved here: the shipped ones and a file elsewhere stay.
  const remove = button("Delete profile", "danger small");
  remove.hidden = true;
  const resetAll = button("Reset all", "small");
  resetAll.hidden = true;
  const share = button("Export...", "small");
  share.hidden = true;
  dialog.append(
    el("div", "title", h2, el("div", "actions", resetAll, share, remove)),
    lead,
    list,
    bar,
  );

  const say = (text: string, bad = false): void => {
    status.textContent = text;
    status.hidden = text === "";
    status.classList.toggle("bad", bad);
  };
  const dirty = (): boolean => Object.keys(edits).length > 0 || newName() !== null;
  /** Cards whose speeds do not make sense yet, which nothing can save or try. */
  const wrong = new Set<string>();
  const sync = (): void => {
    save.disabled = !dirty() || wrong.size > 0 || newName() === "";
    saveAs.disabled = wrong.size > 0;
    // What is exported is the file, which has none of these.
    share.disabled = dirty();
    share.title = dirty() ? "Save your changes first" : "Save a copy to share";
  };

  /** Graphs drawn, by effect, and whether each is showing. */
  const graphs = new Map<string, HapticGraph>();
  const advanced = new Set<string>();

  /** Each card's own reset, and whether it has anything to put back. */
  const resets = new Map<string, { changed: () => boolean; run: () => void }>();
  const syncReset = (): void => {
    resetAll.disabled = ![...resets.values()].some((r) => r.changed());
  };
  resetAll.addEventListener("click", () => {
    for (const r of resets.values()) if (r.changed()) r.run();
    // It has no card here, but other aircraft may play it.
    if (fixedGear) edits[GEAR_BUFFET] = { reset: true };
    sync();
    say(`Every effect is as ${resetAll.dataset.base ?? ""} has it. Save to keep it that way.`);
  });

  /** The button whose effect is playing, which reads Stop while it does. */
  let playing: HTMLButtonElement | null = null;
  const tryIt = (b: HTMLButtonElement, key: string): void => {
    if (playing === b) {
      void hapticsTryStop();
      return;
    }
    if (playing) playing.textContent = "Try";
    playing = b;
    b.textContent = "Stop";
    say("");
    const edit = edits[key];
    // With the graph showing, the curve chosen in it.
    const line = advanced.has(key) ? (graphs.get(key)?.line() ?? null) : null;
    void hapticsTry(choice, edit ? { [key]: edit } : {}, key, line, grip)
      .catch((e: unknown) => say(String(e), true))
      .finally(() => {
        if (playing !== b) return;
        playing = null;
        b.textContent = "Try";
      });
  };

  const card = (effect: HapticEffect, base: string | undefined): HTMLElement => {
    const { key, shipped } = effect;
    const known = EFFECTS.find(([k]) => k === key);
    const title = known?.[1] ?? key.replace(/^Leaf_/, "");
    let now: HapticSettings = structuredClone(effect.now);
    let changed = effect.changed;

    const state = el("span", "meta");
    const tryButton = button("Try", "small");
    tryButton.setAttribute("aria-label", `Try ${title}`);
    tryButton.disabled = effect.problem !== undefined;
    tryButton.addEventListener("click", (e) => {
      // Inside the card's heading, where a click would open or close it.
      e.preventDefault();
      tryIt(tryButton, key);
    });
    const details = el(
      "details",
      "effect",
      el(
        "summary",
        "",
        el(
          "div",
          "grow",
          el("div", "name", title),
          el("div", "meta", effect.problem ?? known?.[2] ?? ""),
        ),
        state,
        tryButton,
      ),
    );
    const body = el("div", "controls");
    details.append(body);

    const change = (edit: HapticEdits[string]): void => {
      edits[key] = { ...edits[key], ...edit };
      changed = true;
      say("");
      sync();
      show();
      void refresh();
    };

    /** Ask what the changes leave, one question at a time, for the graph and the rest. */
    let asking = false;
    let again = false;
    const refresh = async (): Promise<void> => {
      again = true;
      if (asking) return;
      asking = true;
      while (again) {
        again = false;
        try {
          const view = await hapticsEffect(choice, edits[key] ?? {}, key);
          // Changed since: the next answer is the one to show.
          if (again) continue;
          now = view.now;
          changed = view.changed;
          if (view.shape) graph?.set(view.shape);
          show();
        } catch (e) {
          say(String(e), true);
        }
      }
      asking = false;
    };

    const enable = el("input", "");
    enable.type = "checkbox";
    enable.addEventListener("change", () => {
      now.enable = enable.checked;
      change({ enable: now.enable });
    });
    body.append(el("label", "check", enable, "Play this effect"));

    const slider = el("input", "");
    slider.type = "range";
    slider.min = "0";
    slider.max = "100";
    const amount = el("span", "amount");
    slider.addEventListener("input", () => {
      now.strength = Number(slider.value);
      change({ strength: now.strength });
    });
    const strengthLine = el("label", "line", el("span", "", "Max Strength"), slider, amount);
    if (effect.shape) body.append(strengthLine);

    const speedInput = (): HTMLInputElement => {
      const input = el("input", "");
      input.type = "number";
      input.min = "0";
      input.step = "1";
      // Whole knots: a decimal is rounded once it is typed.
      input.addEventListener("change", () => {
        const typed = input.valueAsNumber;
        if (Number.isFinite(typed)) input.value = String(Math.round(typed));
      });
      return input;
    };
    const start = speedInput();
    const full = speedInput();
    const speedProblem = el("p", "meta bad", "Full strength has to be at a higher speed.");
    speedProblem.hidden = true;
    const speedsMakeSense = (ok: boolean): void => {
      speedProblem.hidden = ok;
      if (ok) wrong.delete(key);
      else wrong.add(key);
      tryButton.disabled = !ok || effect.problem !== undefined;
      sync();
    };
    const speedsChanged = (): void => {
      const [a, b] = [Math.round(start.valueAsNumber), Math.round(full.valueAsNumber)];
      const ok = a >= 0 && b > a;
      speedsMakeSense(ok);
      if (!ok) return;
      now.speeds = { start: a, full: b };
      change({ speeds: now.speeds });
    };
    start.addEventListener("input", speedsChanged);
    full.addEventListener("input", speedsChanged);
    const speedLine = el(
      "div",
      "line speeds",
      el("label", "", "Starts at ", start, " kt"),
      el("label", "", "Full strength at ", full, " kt"),
    );
    if (effect.shape) body.append(speedLine, speedProblem);

    let graph: HapticGraph | null = null;
    if (effect.shape) {
      const own = hapticGraph(effect.shape, title, (drawn) => {
        // Drawn as it plays, so the strength and speeds set before are in it.
        const { reset, enable: on } = edits[key] ?? {};
        edits[key] = {
          ...(reset ? { reset } : {}),
          ...(on === undefined ? {} : { enable: on }),
          drawn,
        };
        speedsMakeSense(true);
        change({});
      });
      graph = own;
      graphs.set(key, own);
      const toggle = button("Advanced", "small");
      const showGraph = (): void => {
        own.node.hidden = !advanced.has(key);
        toggle.setAttribute("aria-expanded", String(advanced.has(key)));
      };
      toggle.addEventListener("click", () => {
        if (!advanced.delete(key)) advanced.add(key);
        showGraph();
      });
      showGraph();
      body.append(toggle, own.node);
    }

    const reset = button(`Reset to ${base ?? ""}`, "small");
    const putBack = (): void => {
      if (!shipped) return;
      now = structuredClone(shipped);
      // What it was reset to is all there is to save: earlier changes go.
      edits[key] = { reset: true };
      changed = false;
      speedsMakeSense(true);
      say("");
      sync();
      show();
      void refresh();
    };
    reset.addEventListener("click", putBack);
    if (shipped) {
      body.append(reset);
      resets.set(key, { changed: () => changed, run: putBack });
    }

    /** A box being typed in keeps what is typed. */
    const put = (input: HTMLInputElement, value: number): void => {
      if (document.activeElement !== input) input.value = String(Math.round(value));
    };
    const show = (): void => {
      enable.checked = now.enable;
      details.classList.toggle("off", !now.enable);
      // A curve drawn flat at nothing has nothing to scale.
      strengthLine.hidden = now.strength === null;
      speedLine.hidden = now.speeds === null;
      const strength = Math.round(now.strength ?? 0);
      slider.value = String(strength);
      amount.textContent = `${strength} of 100`;
      state.textContent = now.enable
        ? now.strength === null
          ? ""
          : `Strength ${strength}`
        : "Off";
      // Speeds that make no sense stay as typed, to be put right.
      if (now.speeds && !wrong.has(key)) {
        put(start, now.speeds.start);
        put(full, now.speeds.full);
      }
      reset.disabled = !changed;
      syncReset();
    };
    show();
    return details;
  };

  /** Read the profile and draw it, keeping open the cards that are. */
  const load = async (): Promise<HapticOpened | null> => {
    h2.textContent = `${name}, ${grip} grip vibration`;
    const open = new Set(
      [...list.querySelectorAll<HTMLElement>("details[open]")].map((d) => d.dataset.key),
    );
    try {
      const opened = await hapticsOpen(choice, fixedGear);
      for (const graph of graphs.values()) graph.end();
      graphs.clear();
      resets.clear();
      list.replaceChildren(
        ...inOrder(opened.effects).map((effect) => {
          const node = card(effect, opened.base) as HTMLDetailsElement;
          node.dataset.key = effect.key;
          node.open = open.has(effect.key);
          return node;
        }),
      );
      resetAll.hidden = opened.base === undefined;
      resetAll.dataset.base = opened.base ?? "";
      resetAll.title = `Put every effect back to ${opened.base ?? ""}`;
      save.hidden = !opened.can_save;
      saveAs.classList.toggle("primary", !opened.can_save);
      suggested = opened.suggested;
      nameInput.value = name;
      // A shipped profile keeps its name, and a file elsewhere is not ours.
      nameInput.readOnly = choice.user === undefined;
      nameInput.title = nameInput.readOnly
        ? "Save as new to make a copy with a name of its own"
        : "Change it and Save to rename this profile";
      share.hidden = remove.hidden = choice.user === undefined;
      sync();
      return opened;
    } catch (e) {
      list.replaceChildren();
      save.hidden = true;
      saveAs.disabled = true;
      say(String(e), true);
      return null;
    }
  };

  save.addEventListener("click", () => {
    void (async () => {
      try {
        const called = newName();
        await hapticsSave(choice, edits, called);
        if (called !== null) {
          name = called;
          from.renamed();
        }
        edits = {};
        await load();
        const saved = "Saved. A converter that is running plays it now.";
        say(saved);
        // Only a development checkout saves over these, which are one profile
        // but for gear buffet. Fixed wing has speeds of its own.
        const twin = TWINS.find(([value]) => value === choice.profile)?.[1];
        if (
          twin !== undefined &&
          (await confirmAction(
            `Change ${twin} to match?\n\nIt becomes the same as this one, but keeps gear buffet ${choice.profile === "rotary" ? "on" : "off"}.`,
            "Match",
            [],
            false,
            true,
          ))
        ) {
          await hapticsMatch(choice);
          say(`${saved} ${twin} matches it.`);
        }
      } catch (e) {
        say(String(e), true);
      }
    })();
  });
  saveAs.addEventListener("click", () => {
    // A name already typed in the bar is taken as the new profile's.
    askName("Save as a new profile?", "Save", newName() || suggested, [], async (called) => {
      const id = await hapticsSaveAs(choice, edits, called);
      edits = {};
      choice = { profile: "custom", user: id };
      name = called;
      await load();
      void offer("Saved", choice, called, grip, from.file, from.chosen, say);
    });
  });
  nameInput.addEventListener("input", sync);
  nameInput.addEventListener("keydown", (e) => {
    if (e.key === "Enter" && !e.repeat) save.click();
  });

  let done = false;
  const finish = (): void => {
    if (done) return;
    done = true;
    void hapticsTryStop();
    for (const graph of graphs.values()) graph.end();
    dialog.close();
    dialog.remove();
  };
  share.addEventListener("click", () => {
    if (choice.user === undefined) return;
    hapticsExport(choice.user).then(
      (to) => {
        if (to !== null) say(`Exported to ${to}.`);
      },
      (e: unknown) => say(String(e), true),
    );
  });
  remove.addEventListener("click", () => {
    const id = choice.user;
    if (id === undefined) return;
    void askDelete(id, name, from.file, (replacement) => {
      from.deleted(id, replacement);
      finish();
    }).catch((e: unknown) => say(String(e), true));
  });
  const leave = async (): Promise<void> => {
    if (
      dirty() &&
      !(await confirmAction(
        `Close without saving?\n\nYour changes to ${name} will be lost.`,
        "Discard",
      ))
    ) {
      return;
    }
    finish();
  };
  close.addEventListener("click", () => void leave());
  dialog.addEventListener("cancel", (e) => {
    e.preventDefault();
    void leave();
  });
  // Any way out but the button and Escape.
  dialog.addEventListener("close", finish);
  document.body.append(dialog);
  dialog.showModal();
  close.focus();
  sync();
  void load();
}
