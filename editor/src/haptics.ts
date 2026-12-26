// Editing a haptic profile: a card for each effect, with a Try button on the
// card and what can be adjusted inside it. Opened from Grip vibration. See
// docs/HAPTICS.md, "Editing" and "Try".

import { hapticsOpen, hapticsSave, hapticsSaveAs, hapticsTry, hapticsTryStop } from "./api";
import { confirmAction } from "./confirm";
import type {
  GripKind,
  HapticChoice,
  HapticEdits,
  HapticEffect,
  HapticOpened,
  HapticSettings,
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

/** What the window needs to know about where it was opened from. */
export interface HapticEditing {
  choice: HapticChoice;
  /** What the choice is called in the dropdown. */
  name: string;
  grip: GripKind;
  /** The aircraft's gear is fixed, so gear buffet is not offered. */
  fixedGear: boolean;
  /** A new profile was saved: choose it for this grip in this aircraft. */
  chosen: (choice: HapticChoice) => void;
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
  const nameField = el("label", "field", "Name for a new profile", nameInput);
  const close = button("Close");
  const saveAs = button("Save as new");
  const save = button("Save", "primary");
  const bar = el("div", "actions bar", close, saveAs, save);
  dialog.append(h2, lead, list, status, nameField, bar);

  const say = (text: string, bad = false): void => {
    status.textContent = text;
    status.hidden = text === "";
    status.classList.toggle("bad", bad);
  };
  const dirty = (): boolean => Object.keys(edits).length > 0;
  /** Cards whose speeds do not make sense yet, which nothing can save or try. */
  const wrong = new Set<string>();
  const sync = (): void => {
    save.disabled = !dirty() || wrong.size > 0;
    saveAs.disabled = wrong.size > 0;
  };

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
    void hapticsTry(choice, edit ? { [key]: edit } : {}, key, grip)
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
    if (now.strength !== null) {
      body.append(el("label", "line", el("span", "", "Strength"), slider, amount));
    }

    const speedInput = (): HTMLInputElement => {
      const input = el("input", "");
      input.type = "number";
      input.min = "0";
      input.step = "5";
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
      const [a, b] = [start.valueAsNumber, full.valueAsNumber];
      const ok = a >= 0 && b > a;
      speedsMakeSense(ok);
      if (!ok) return;
      now.speeds = { start: a, full: b };
      change({ speeds: now.speeds });
    };
    start.addEventListener("input", speedsChanged);
    full.addEventListener("input", speedsChanged);
    if (now.speeds) {
      body.append(
        el(
          "div",
          "line speeds",
          el("label", "", "Starts at ", start, " kt"),
          el("label", "", "Full strength at ", full, " kt"),
        ),
        speedProblem,
      );
    }

    const reset = button(`Reset to ${base ?? ""}`, "small");
    reset.addEventListener("click", () => {
      if (!shipped) return;
      now = structuredClone(shipped);
      // What it was reset to is all there is to save: earlier changes go.
      edits[key] = { reset: true };
      changed = false;
      speedsMakeSense(true);
      say("");
      sync();
      show();
    });
    if (shipped) body.append(reset);

    /** A box being typed in keeps what is typed. */
    const put = (input: HTMLInputElement, value: number): void => {
      if (document.activeElement !== input) input.value = String(Math.round(value));
    };
    const show = (): void => {
      enable.checked = now.enable;
      details.classList.toggle("off", !now.enable);
      const strength = Math.round(now.strength ?? 0);
      slider.value = String(strength);
      amount.textContent = `${strength} of 100`;
      state.textContent = now.enable
        ? now.strength === null
          ? ""
          : `Strength ${strength}`
        : "Off";
      if (now.speeds) {
        put(start, now.speeds.start);
        put(full, now.speeds.full);
      }
      reset.disabled = !changed;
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
      list.replaceChildren(
        ...inOrder(opened.effects).map((effect) => {
          const node = card(effect, opened.base) as HTMLDetailsElement;
          node.dataset.key = effect.key;
          node.open = open.has(effect.key);
          return node;
        }),
      );
      save.hidden = !opened.can_save;
      saveAs.classList.toggle("primary", !opened.can_save);
      nameInput.value = opened.suggested;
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
        await hapticsSave(choice, edits);
        edits = {};
        await load();
        say("Saved. A converter that is running plays it now.");
      } catch (e) {
        say(String(e), true);
      }
    })();
  });
  saveAs.addEventListener("click", () => {
    void (async () => {
      const called = nameInput.value.trim();
      try {
        const id = await hapticsSaveAs(choice, edits, called);
        edits = {};
        choice = { profile: "custom", user: id };
        name = called;
        from.chosen(choice);
        await load();
        say(
          `Saved as ${called} and chosen for this aircraft's ${grip}. Save the aircraft to fly with it.`,
        );
      } catch (e) {
        say(String(e), true);
      }
    })();
  });

  let done = false;
  const finish = (): void => {
    if (done) return;
    done = true;
    void hapticsTryStop();
    dialog.close();
    dialog.remove();
  };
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
