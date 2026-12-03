// The signal picker.
//
// A module carries hundreds to 1,440 signals, so this is a search box rather
// than a list. Nothing is shown until three characters are typed, and the match
// runs over description, category and identifier at once.
//
// Rows carry two lines because descriptions repeat: 696 of CH-47F's 1,440
// signals share a description with another signal in the same module, and
// `Call Button Light (Yellow)` occurs six times, separated only by category.

import { canLearn, learnPanel, type LearnContext } from "./learn";
import type { SignalView } from "./types";

const MIN_CHARS = 3;

/** Enough to scroll through, few enough to render without stutter. */
const MAX_ROWS = 50;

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

/** Kept clear of the window edges, which is where a clipped hint comes from. */
const HINT_MARGIN = 10;

/**
 * Put the hint beside its icon, inside the window.
 *
 * Positioned from script rather than from CSS because the correct side depends
 * on where the icon happens to sit: the icon is in a table column that reaches
 * the right edge, so a box that always opened rightwards was cut off there. CSS
 * cannot ask how much room is left.
 *
 * Fixed positioning also takes the hint out of the flow entirely, so no ancestor
 * can clip it.
 */
function placeHint(info: HTMLElement, hint: HTMLElement): void {
  const icon = info.getBoundingClientRect();

  // Measure the natural box before deciding where to put it.
  hint.style.left = "0px";
  hint.style.top = "0px";
  hint.style.maxWidth = `${Math.min(300, window.innerWidth - HINT_MARGIN * 2)}px`;
  const box = hint.getBoundingClientRect();

  // Prefer the right of the icon, flip to the left when it will not fit, and
  // clamp when neither side has room rather than letting it run off.
  let left = icon.right + 8;
  if (left + box.width > window.innerWidth - HINT_MARGIN) {
    left = icon.left - box.width - 8;
  }
  if (left < HINT_MARGIN) {
    left = Math.max(HINT_MARGIN, window.innerWidth - box.width - HINT_MARGIN);
  }

  // Vertically it rides up from the bottom edge rather than being cut off, which
  // matters for a signal with many labelled positions near the foot of a list.
  let top = icon.top - 4;
  if (top + box.height > window.innerHeight - HINT_MARGIN) {
    top = window.innerHeight - box.height - HINT_MARGIN;
  }
  if (top < HINT_MARGIN) top = HINT_MARGIN;

  hint.style.left = `${left}px`;
  hint.style.top = `${top}px`;
}

/**
 * The hint currently showing, if any.
 *
 * One shared reference and one shared listener, rather than a listener per
 * icon. Every re-render of a binding builds fresh icons, so per-icon window
 * listeners would accumulate for the life of the window and keep every detached
 * hint alive with them.
 */
let open: { info: HTMLElement; hint: HTMLElement } | null = null;

// A scroll under an open hint would leave it behind, because fixed positioning
// does not move with the page. Capturing, so it also catches scrolling inside
// the results list rather than only on the window.
window.addEventListener(
  "scroll",
  () => {
    if (open) placeHint(open.info, open.hint);
  },
  { passive: true, capture: true },
);

/**
 * An info icon with a hint box behind it.
 *
 * Opens on hover *and* on focus, because a hover-only hint cannot be reached
 * from the keyboard or on a touch screen. Placement is worked out when it
 * opens, so it never runs off the edge of the window.
 *
 * Generic because two things want one: a signal in the picker, and a lamp in
 * the row beside it. Both are details that would crowd the workspace if they
 * were always on screen.
 */
export function infoIcon(label: string, ...content: (Node | string)[]): HTMLElement {
  const lines = el("span", { class: "hint" }, ...content);
  const info = el(
    "span",
    { class: "info", tabindex: "0", role: "button", "aria-label": label },
    "i",
    lines,
  );

  const place = (): void => {
    open = { info, hint: lines };
    placeHint(info, lines);
  };
  const forget = (): void => {
    if (open?.info === info) open = null;
  };
  info.addEventListener("mouseenter", place);
  info.addEventListener("focus", place);
  info.addEventListener("mouseleave", forget);
  info.addEventListener("blur", forget);
  return info;
}

/**
 * Everything the catalogue knows about one signal.
 *
 * All of it lives here rather than on the row, because a binding being edited
 * already shows the identifier, the test and its values, and a lamp can carry
 * several conditions. Repeating the description and category beside each one
 * turned a cell into a wall. This is read when someone is unsure and ignored
 * the rest of the time, which is exactly what a tooltip is for.
 */
export function hintFor(signal: SignalView): HTMLElement {
  const lines = el(
    "span",
    {},
    el("strong", {}, signal.description || signal.id),
    el("code", { class: "hint-id block" }, signal.id),
    el(
      "span",
      { class: "meta block" },
      [signal.control_type, signal.colour, signal.category].filter(Boolean).join(" · "),
    ),
  );
  if (signal.replaced) lines.append(el("span", { class: "block" }, replacedText(signal)));
  if (signal.text) {
    // Characters have no range, and 0 to 65535 would suggest one to convert.
    lines.append(
      el(
        "span",
        { class: "block" },
        signal.length > 0 ? `text, up to ${signal.length} characters` : "text",
      ),
    );
  } else {
    const range = `${signal.min_value} to ${signal.max_value}`;
    lines.append(
      el("span", { class: "block" }, signal.reads ? `${signal.reads}, ${range}` : range),
    );
  }
  if (signal.values.length > 0) {
    const table = el("span", { class: "values block" });
    for (const v of signal.values) {
      table.append(el("span", {}, `${v.value} = ${v.label}`));
    }
    lines.append(table);
  }

  return infoIcon("Signal details", lines);
}

/** What DCS-BIOS says about a signal it has retired, as one sentence. */
function replacedText(signal: SignalView): string {
  const r = signal.replaced;
  if (!r) return "";
  const why = r.why ? `: ${r.why}` : "";
  return r.use_instead
    ? `DCS-BIOS replaced this with ${r.use_instead}${why}.`
    : `DCS-BIOS has retired this${why}.`;
}

/**
 * A line under a signal DCS-BIOS has retired. It still works today, but a
 * later DCS-BIOS may drop it, and the replacement is often the better signal.
 * Said in words rather than behind the icon, for the same reason as a missing
 * signal: nobody would think to hover to find out.
 */
export function replacedNote(signal: SignalView): HTMLElement | null {
  return signal.replaced ? el("div", { class: "flag" }, replacedText(signal)) : null;
}

/** Score a signal against the query. Lower sorts first; null means no match. */
function score(signal: SignalView, q: string): number | null {
  const description = signal.description.toLowerCase();
  const category = signal.category.toLowerCase();
  const id = signal.id.toLowerCase();

  // A description that starts with the query is almost always what was meant.
  if (description.startsWith(q)) return 0;
  if (id.startsWith(q)) return 1;
  if (description.includes(q)) return 2;
  if (id.includes(q)) return 3;
  if (category.includes(q)) return 4;
  return null;
}

export function search(signals: SignalView[], query: string): SignalView[] {
  const q = query.trim().toLowerCase();
  if (q.length < MIN_CHARS) return [];
  const hits: { signal: SignalView; rank: number }[] = [];
  for (const signal of signals) {
    const rank = score(signal, q);
    if (rank !== null) hits.push({ signal, rank });
  }
  // Stable within a rank, and the incoming list is already lamps-first, so a
  // cockpit lamp outranks a switch that matched equally well. A retired
  // signal goes after every live one, where it is still found but not picked
  // by accident.
  hits.sort((a, b) => Number(!!a.signal.replaced) - Number(!!b.signal.replaced) || a.rank - b.rank);
  return hits.slice(0, MAX_ROWS).map((h) => h.signal);
}

export interface PickerOptions {
  signals: SignalView[];
  /** Currently bound signal id, or the empty string. */
  value: string;
  onPick: (id: string) => void;
  /**
   * Offer Learn beside the box. Off where the signals are not the open
   * profile's module and no `learnFrom` names theirs.
   */
  learn?: boolean;
  /** The module these signals are, for Learn, where it is not the open profile's. */
  learnFrom?: LearnContext;
}

/**
 * A search box bound to one condition's source.
 *
 * The empty state is deliberate. The Learn button beside it watches the cockpit
 * while the user flips a switch, which is how someone finds a signal they
 * cannot name, so there is no browse-everything mode to fall back on here.
 */
export function signalPicker(opts: PickerOptions): HTMLElement {
  const byId = new Map(opts.signals.map((s) => [s.id, s]));

  const input = el("input", {
    type: "text",
    class: "signal",
    placeholder: "search signals",
    spellcheck: "false",
    autocomplete: "off",
  });
  input.value = opts.value;

  // The icon sits on the input row rather than under it, so choosing a signal
  // costs no extra line. A binding can hold several conditions and the cell is
  // already the busiest thing on screen.
  const icon = el("span", { class: "icon-slot" });
  // The box holds the input and its icon; the row holds the box and the Learn
  // button beside it, so having both still costs one line.
  const box = el("div", { class: "signal-box" }, input, icon);
  const row = el("div", { class: "signal-row" }, box);

  const results = el("div", { class: "results" });

  // Learn mode lives under the same box it fills in, because it is the other
  // half of the same question. The button is only offered with a profile open,
  // which is the only time there is a module to read signals against.
  const learn = el("button", { class: "learn-open small", type: "button" }, "Learn");
  learn.title =
    "Find a signal by moving it in the cockpit: press Learn with DCS running, " +
    "flip the switch or turn the knob, then pick it from the list.";
  let panel: { node: HTMLElement; close: () => void } | null = null;

  // Keep the input focused while a row is being clicked.
  //
  // Without this, pressing the mouse on a row blurs the input, the blur handler
  // schedules the list to close, and the click has to win a race against that
  // timer. It usually did, which made the failure look like the hit area was
  // wrong: the row highlighted on hover but only sometimes took the click.
  // Cancelling the mousedown means focus never moves and there is no race.
  results.addEventListener("mousedown", (e) => e.preventDefault());
  // A signal the module does not have, or one DCS-BIOS has retired, is said
  // in words rather than behind the icon, because nobody would think to hover
  // to find that out.
  const problem = el("div", { class: "detail" });
  const wrap = el("div", { class: "picker-field" }, row, results, problem);
  if (opts.learn !== false && (opts.learnFrom || canLearn())) row.append(learn);

  learn.addEventListener("click", () => {
    if (panel) {
      panel.close();
      panel = null;
      return;
    }
    close();
    panel = learnPanel({
      signals: opts.signals,
      from: opts.learnFrom,
      onPick: (id) => {
        input.value = id;
        showDetail(id);
        opts.onPick(id);
        panel = null;
      },
    });
    wrap.insertBefore(panel.node, problem);
  });

  function showDetail(id: string): void {
    icon.replaceChildren();
    problem.replaceChildren();
    const signal = byId.get(id);
    if (!signal) {
      if (id) problem.append(el("span", { class: "bad" }, `${id} is not in this module`));
      return;
    }
    icon.append(hintFor(signal));
    const note = replacedNote(signal);
    if (note) {
      // One click to the replacement, where it is in this module.
      const next = byId.get(signal.replaced?.use_instead ?? "");
      if (next) {
        const use = el("button", { class: "add small", type: "button" }, `Use ${next.id}`);
        use.addEventListener("click", () => pick(next));
        note.append(" ", use);
      }
      problem.append(note);
    }
  }

  function close(): void {
    results.replaceChildren();
    results.classList.remove("open");
  }

  function pick(signal: SignalView): void {
    input.value = signal.id;
    close();
    showDetail(signal.id);
    opts.onPick(signal.id);
  }

  input.addEventListener("input", () => {
    const hits = search(opts.signals, input.value);
    results.replaceChildren();
    if (hits.length === 0) {
      close();
      return;
    }
    for (const signal of hits) {
      const replaced = signal.replaced
        ? ` · replaced${signal.replaced.use_instead ? ` by ${signal.replaced.use_instead}` : ""}`
        : "";
      const row = el(
        "button",
        { class: "result", type: "button" },
        el("span", { class: "desc" }, signal.description),
        el("span", { class: "sub" }, signal.category + replaced),
        el("span", { class: "id" }, signal.id),
      );
      row.addEventListener("click", () => pick(signal));
      results.append(row);
    }
    results.classList.add("open");
  });

  // Enter takes the first hit, which is the common case once the query is
  // specific enough to leave one obvious answer at the top.
  input.addEventListener("keydown", (e) => {
    if (e.key === "Escape") {
      close();
      return;
    }
    if (e.key !== "Enter") return;
    const first = results.querySelector<HTMLButtonElement>("button.result");
    if (first) {
      e.preventDefault();
      first.click();
    }
  });

  // Losing focus commits whatever is typed if it names a real signal, so a
  // pasted identifier works without going through the list.
  input.addEventListener("blur", () => {
    window.setTimeout(() => {
      close();
      const typed = input.value.trim();
      if (typed !== opts.value && byId.has(typed)) {
        opts.onPick(typed);
      }
      showDetail(typed);
    }, 120);
  });

  showDetail(opts.value);
  return wrap;
}
