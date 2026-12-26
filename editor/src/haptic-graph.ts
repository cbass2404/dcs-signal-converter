// An effect's curve, drawn: its points are dragged, added and deleted here. What
// is drawn comes from the converter's own code, at the strength it plays, so
// nothing here works a curve out. See docs/HAPTICS.md, "Editing".

import type { HapticDrawn, HapticShape } from "./types";

const SVG = "http://www.w3.org/2000/svg";
/** The drawing, in its own units, and the plot inside it. */
const [WIDTH, HEIGHT] = [500, 230];
const [LEFT, RIGHT, TOP, BOTTOM] = [40, 488, 22, 186];
/** How far the pointer goes before a point follows it that way. */
const SLACK = 4;
const MOST_POINTS = 64;

export interface HapticGraph {
  node: HTMLElement;
  /** Draw what the effect plays now. */
  set: (shape: HapticShape) => void;
  /** The curve chosen, counted from the slowest, for Try. */
  line: () => number;
  /** Let go of anything held, as the window closes. */
  end: () => void;
}

function draw(tag: string, attrs: Record<string, string | number>, text = ""): SVGElement {
  const node = document.createElementNS(SVG, tag);
  for (const [k, v] of Object.entries(attrs)) node.setAttribute(k, String(v));
  if (text) node.textContent = text;
  return node;
}

const clamp = (v: number, lo: number, hi: number): number => Math.min(Math.max(v, lo), hi);

/** A round number no bigger than `v`: 1, 2 or 5 and noughts. */
function round125(v: number): number {
  const ten = 10 ** Math.floor(Math.log10(v));
  return ten * (v / ten >= 5 ? 5 : v / ten >= 2 ? 2 : 1);
}

/** The strength at `x` along straight lines through `points`, level past the ends. */
function between(points: [number, number][], x: number): number {
  const next = points.findIndex(([px]) => px >= x);
  const b = points[next] ?? points.at(-1);
  const a = points[next - 1] ?? b;
  if (!a || !b) return 0;
  return a === b ? b[1] : a[1] + ((b[1] - a[1]) * (x - a[0])) / (b[0] - a[0]);
}

/** A graph of `shape`. `changed` hears each change once it is finished. */
export function hapticGraph(
  shape: HapticShape,
  title: string,
  changed: (drawn: HapticDrawn) => void,
): HapticGraph {
  let drawn: HapticDrawn = structuredClone(shape);
  let smooth = shape.smooth;
  /** What arrived while a point was held. */
  let waiting: HapticShape | null = null;
  const { unit } = shape.x_axis;
  const time = unit === "s";
  /** Speeds and percent are whole numbers; seconds, G and angles need decimals. */
  const whole = unit === "kt" || unit === "%";

  // The strongest, which is what Try plays while this is closed.
  const peaks = shape.lines.map((l) => Math.max(...l.v));
  let line = peaks.lastIndexOf(Math.max(...peaks));
  let point = 0;

  const lastPoint = (): number => drawn.x.length - 1;
  const xAt = (p: number): number => drawn.x[p] ?? 0;
  /** The strength of point `p` on line `i`. */
  const vAt = (p: number, i = line): number => drawn.lines[i]?.v[p] ?? 0;

  // Room past the end where there is further to go: a longer effect, or a
  // faster aircraft. Settled once per change, so nothing slides under a drag.
  let domain: [number, number] = [0, 1];
  let step = 1;
  const settle = (): void => {
    const lo = Math.min(drawn.x_range[0], xAt(0));
    const hi = Math.max(drawn.x_range[1], xAt(lastPoint()));
    const room = time || unit === "kt" ? 0.25 * (hi - lo) : 0;
    domain = [lo, hi + room || lo + 1];
    step = whole ? 1 : 10 ** Math.floor(Math.log10((domain[1] - domain[0]) / 200));
  };
  const places = (): number => Math.max(0, -Math.round(Math.log10(step)));
  const rounded = (x: number): number => Number(x.toFixed(places()));
  const reading = (x: number): string =>
    `${rounded(x).toLocaleString()}${/^[%\u00b0]/.test(unit) ? "" : " "}${unit}`;
  const px = (x: number): number =>
    LEFT + ((x - domain[0]) / (domain[1] - domain[0])) * (RIGHT - LEFT);
  const py = (v: number): number => BOTTOM - (v / 100) * (BOTTOM - TOP);
  const toX = (at: number): number =>
    domain[0] + ((at - LEFT) / (RIGHT - LEFT)) * (domain[1] - domain[0]);
  const toV = (at: number): number => ((BOTTOM - at) / (BOTTOM - TOP)) * 100;

  /** Where an effect that fires is over. */
  const playedTo = (): number => Math.max(drawn.x_range[1], xAt(lastPoint()));
  /** The points line `i` is drawn through. */
  const through = (i: number): [number, number][] =>
    smooth.length > 0 ? smooth : drawn.x.map((x, p) => [x, vAt(p, i)]);
  /** The same, level out to where the effect ends or the plot does. */
  const path = (i: number): string => {
    const points = through(i);
    const end = time ? playedTo() : domain[1];
    return [
      [domain[0], between(points, domain[0])] as const,
      ...points,
      [end, between(points, end)] as const,
    ]
      .map(([x, v]) => `${px(x).toFixed(1)},${py(v).toFixed(1)}`)
      .join(" ");
  };

  const svg = draw("svg", {
    viewBox: `0 0 ${WIDTH} ${HEIGHT}`,
    role: "group",
    "aria-label": `${title}, strength by ${shape.x_axis.label.toLowerCase()}`,
  }) as SVGSVGElement;

  const picker = document.createElement("select");
  picker.setAttribute("aria-label", `Curve of ${title} to edit`);
  picker.hidden = drawn.lines.length < 2;
  picker.addEventListener("change", () => {
    line = Number(picker.value);
    show();
  });
  const label = (at: number): string =>
    `${shape.at_axis?.label ?? ""} ${Math.round(at)} ${shape.at_axis?.unit ?? ""}`;

  const number = (): HTMLInputElement => {
    const input = document.createElement("input");
    input.type = "number";
    return input;
  };
  const xInput = number();
  const vInput = number();
  vInput.min = "0";
  vInput.max = "100";
  const remove = document.createElement("button");
  remove.type = "button";
  remove.className = "small";
  remove.textContent = "Delete point";
  const addButton = (text: string, where: () => number): HTMLButtonElement => {
    const b = document.createElement("button");
    b.type = "button";
    b.className = "small";
    b.textContent = text;
    b.addEventListener("click", () => {
      if (add(where())) commit();
    });
    return b;
  };
  const addBefore = addButton("Add before", () => before());
  const addAfter = addButton("Add after", () => after());
  const buttons = document.createElement("div");
  buttons.className = "buttons";
  buttons.append(addBefore, addAfter, remove);
  const which = document.createElement("span");
  which.className = "meta";
  const xLabel = document.createElement("label");
  xLabel.append(`${shape.x_axis.label} `, xInput, ` ${unit}`);
  const vLabel = document.createElement("label");
  vLabel.append("Strength ", vInput);
  const fields = document.createElement("div");
  fields.className = "line";
  fields.append(which, xLabel, vLabel, buttons);
  const help = document.createElement("p");
  help.className = "meta";
  help.textContent =
    "Drag a point to move it. Click the line to add one there." +
    (drawn.lines.length > 1
      ? " Every curve has its points in the same places, so moving one sideways, adding or deleting it changes them all. Between two curves the strength is a blend."
      : "");

  /** Nothing about the effect's first moment can move but its strength. */
  const fixed = (p: number): boolean => time && p === 0;
  const canDelete = (p: number): boolean => drawn.x.length > 2 && !fixed(p);

  /** Where point `p` may go sideways, short of the ones beside it. */
  const room = (p: number): [number, number] => {
    const gap = (domain[1] - domain[0]) / 1000;
    const lowest =
      p > 0
        ? xAt(p - 1) + gap
        : unit === "%"
          ? drawn.x_range[0]
          : unit === "kt" || time
            ? 0
            : -Infinity;
    const highest = p < lastPoint() ? xAt(p + 1) - gap : unit === "%" ? drawn.x_range[1] : Infinity;
    return [lowest, highest];
  };

  /** Put point `p` somewhere, and the range with it if it goes past the end. */
  const move = (p: number, x: number, v: number): void => {
    smooth = [];
    const chosen = drawn.lines[line];
    if (chosen) chosen.v[p] = clamp(v, 0, 100);
    const [lo, hi] = room(p);
    if (fixed(p) || x === xAt(p) || lo > hi) return;
    const to = clamp(x, lo, hi);
    drawn.x[p] = to;
    drawn.x_range = [
      Math.min(drawn.x_range[0], to),
      // An effect that fires is over at its last point, sooner or later.
      time && p === lastPoint() ? to : Math.max(drawn.x_range[1], to),
    ];
  };

  const add = (x: number): boolean => {
    const at = drawn.x.findIndex((other) => other > x);
    const p = at < 0 ? drawn.x.length : at;
    if (!fits(x)) return false;
    const strengths = drawn.lines.map((_, i) => between(through(i), x));
    smooth = [];
    drawn.x.splice(p, 0, x);
    drawn.lines.forEach((l, i) => l.v.splice(p, 0, strengths[i] ?? 0));
    drawn.x_range = [Math.min(drawn.x_range[0], x), Math.max(drawn.x_range[1], x)];
    point = p;
    return true;
  };

  const halfway = (a: number, b: number): number => {
    const x = rounded((a + b) / 2);
    return x > a && x < b ? x : (a + b) / 2;
  };
  /** Halfway from the point chosen to the one beside it, or to the graph's edge. */
  const before = (): number => halfway(point > 0 ? xAt(point - 1) : domain[0], xAt(point));
  const after = (): number => halfway(xAt(point), point < lastPoint() ? xAt(point + 1) : domain[1]);
  /** Whether a point fits at `x`: not on top of another, nor one too many. */
  const fits = (x: number): boolean => {
    const gap = (domain[1] - domain[0]) / 1000;
    return drawn.x.length < MOST_POINTS && drawn.x.every((o) => Math.abs(o - x) >= gap);
  };

  const drop = (p: number): void => {
    if (!canDelete(p)) return;
    smooth = [];
    const last = p === lastPoint();
    drawn.x.splice(p, 1);
    for (const l of drawn.lines) l.v.splice(p, 1);
    if (time && last) drawn.x_range[1] = xAt(p - 1);
    point = Math.min(p, lastPoint());
    commit();
  };

  const commit = (): void => {
    settle();
    show();
    changed(structuredClone(drawn));
  };

  /** Where the pointer is, in the drawing's units. */
  const place = (e: PointerEvent): { x: number; y: number } => {
    const m = svg.getScreenCTM();
    return m
      ? new DOMPoint(e.clientX, e.clientY).matrixTransform(m.inverse())
      : { x: LEFT, y: BOTTOM };
  };

  let letGo: (() => void) | null = null;
  /** Follow the pointer with the point chosen until it is let go. */
  const hold = (e: PointerEvent, added: boolean, before: HapticDrawn, wasSmooth: typeof smooth) => {
    const from = place(e);
    const [x0, v0] = [xAt(point), vAt(point)];
    let [sideways, upright, moved] = [false, false, added];
    const follow = (m: PointerEvent): void => {
      if (m.pointerId !== e.pointerId) return;
      const to = place(m);
      sideways ||= Math.abs(to.x - from.x) > SLACK;
      upright ||= Math.abs(to.y - from.y) > SLACK;
      if (!sideways && !upright) return;
      moved = true;
      move(
        point,
        sideways ? rounded(toX(px(x0) + to.x - from.x)) : x0,
        upright ? Math.round(toV(py(v0) + to.y - from.y)) : v0,
      );
      show();
    };
    const stop = (): void => {
      window.removeEventListener("pointermove", follow);
      window.removeEventListener("pointerup", up);
      window.removeEventListener("pointercancel", cancel);
      letGo = null;
    };
    const settled = (): void => {
      const next = waiting;
      waiting = null;
      if (next) set(next);
    };
    const up = (u: PointerEvent): void => {
      if (u.pointerId !== e.pointerId) return;
      stop();
      if (moved) {
        waiting = null;
        commit();
      } else settled();
    };
    const cancel = (c: PointerEvent): void => {
      if (c.pointerId !== e.pointerId) return;
      stop();
      drawn = before;
      smooth = wasSmooth;
      point = Math.min(point, lastPoint());
      settled();
      show();
    };
    letGo = stop;
    window.addEventListener("pointermove", follow);
    window.addEventListener("pointerup", up);
    window.addEventListener("pointercancel", cancel);
  };

  const focusPoint = (): void =>
    svg.querySelector<SVGElement>(".point.on")?.focus({ preventScroll: true });

  svg.addEventListener("pointerdown", (e) => {
    if (e.button !== 0 || letGo) return;
    const target = e.target as Element;
    const at = target.closest<SVGElement>(".point")?.dataset.point;
    const before = structuredClone(drawn);
    const wasSmooth = smooth;
    let added = false;
    if (at !== undefined) point = Number(at);
    else if (target.classList.contains("grab")) added = add(rounded(toX(place(e).x)));
    else return;
    if (at === undefined && !added) return;
    // The points are drawn again, so the one pressed is not there to focus.
    e.preventDefault();
    show();
    focusPoint();
    hold(e, added, before, wasSmooth);
  });

  svg.addEventListener("keydown", (e) => {
    if (letGo || !(e.target as Element).classList.contains("point")) return;
    const big = e.shiftKey ? 10 : 1;
    const [x, v] = [xAt(point), vAt(point)];
    const sideways = unit === "%" ? 1 : step * 5;
    if (e.key === "ArrowUp") move(point, x, Math.round(v) + big);
    else if (e.key === "ArrowDown") move(point, x, Math.round(v) - big);
    else if (e.key === "ArrowRight") move(point, rounded(x + sideways * big), v);
    else if (e.key === "ArrowLeft") move(point, rounded(x - sideways * big), v);
    else if (e.key === "Delete") {
      e.preventDefault();
      drop(point);
      focusPoint();
      return;
    } else return;
    e.preventDefault();
    commit();
  });
  svg.addEventListener("focusin", (e) => {
    const at = (e.target as SVGElement).dataset.point;
    if (at === undefined || Number(at) === point) return;
    point = Number(at);
    show();
  });

  // What the curve plays under the pointer.
  let over: number | null = null;
  const readout = draw("text", { class: "readout", x: RIGHT, y: 13, "text-anchor": "end" });
  const cross = draw("line", { class: "cross", y1: TOP, y2: BOTTOM });
  const read = (): void => {
    const shown = over !== null;
    cross.style.display = shown ? "" : "none";
    readout.textContent = "";
    if (over === null) return;
    cross.setAttribute("x1", String(px(over)));
    cross.setAttribute("x2", String(px(over)));
    const v = Math.round(between(through(line), over));
    readout.textContent = `${reading(over)}, strength ${v}`;
  };
  svg.addEventListener("pointermove", (e) => {
    const { x, y } = place(e);
    const end = time ? px(playedTo()) : RIGHT;
    over = x >= LEFT && x <= end && y >= TOP && y <= BOTTOM ? toX(x) : null;
    read();
  });
  svg.addEventListener("pointerleave", () => {
    over = null;
    read();
  });

  const typed = (): void => {
    const typedX = xInput.valueAsNumber;
    const x = whole ? Math.round(typedX) : typedX;
    const v = Math.round(vInput.valueAsNumber);
    if (Number.isFinite(x) && Number.isFinite(v)) {
      // Shown rounded: a box left alone leaves the point where it was.
      const same = rounded(xAt(point)) === x;
      const level = Math.round(vAt(point)) === v;
      if (!same || !level) {
        move(point, same ? xAt(point) : x, level ? vAt(point) : v);
        commit();
      }
    }
    fill();
  };
  // On leaving the box or Enter: half a number is not a place to go.
  xInput.addEventListener("change", typed);
  vInput.addEventListener("change", typed);
  remove.addEventListener("click", () => drop(point));

  const fill = (): void => {
    which.textContent = `Point ${point + 1} of ${drawn.x.length}`;
    xInput.step = String(step);
    xInput.value = String(rounded(xAt(point)));
    xInput.disabled = fixed(point);
    vInput.value = String(Math.round(vAt(point)));
    addBefore.disabled = !fits(before());
    addAfter.disabled = !fits(after());
    remove.disabled = !canDelete(point);
  };

  const show = (): void => {
    const focused = svg.contains(document.activeElement);
    const parts: SVGElement[] = [];
    for (const v of [0, 25, 50, 75, 100]) {
      parts.push(
        draw("line", { class: "grid", x1: LEFT, x2: RIGHT, y1: py(v), y2: py(v) }),
        draw("text", { x: LEFT - 8, y: py(v) + 4, "text-anchor": "end" }, String(v)),
      );
    }
    const span = domain[1] - domain[0];
    // At most six, and few enough digits to sit side by side.
    let every = round125(span / 3);
    if (span / every < 4) every = round125(span / 5);
    for (let i = Math.ceil(domain[0] / every - 1e-9); i * every <= domain[1] + every * 1e-9; i++) {
      const x = i * every;
      parts.push(
        draw(
          "text",
          { x: px(x), y: BOTTOM + 17, "text-anchor": "middle" },
          Number(x.toPrecision(6)).toLocaleString(),
        ),
      );
    }
    parts.push(
      draw("text", { x: LEFT, y: 13 }, "Strength"),
      draw(
        "text",
        { x: (LEFT + RIGHT) / 2, y: HEIGHT - 6, "text-anchor": "middle" },
        `${shape.x_axis.label} (${unit})`,
      ),
    );
    drawn.lines.forEach((_, i) => {
      if (i !== line) parts.push(draw("polyline", { class: "curve", points: path(i) }));
    });
    parts.push(
      cross,
      draw("polyline", { class: "curve on", points: path(line) }),
      draw("polyline", { class: "grab", points: path(line) }),
    );
    drawn.x.forEach((x, p) => {
      const v = vAt(p);
      const g = draw("g", {
        class: p === point ? "point on" : "point",
        tabindex: 0,
        role: "button",
        "aria-label": `Point ${p + 1}, ${reading(x)}, strength ${Math.round(v)}`,
      });
      g.dataset.point = String(p);
      const [cx, cy] = [px(x), py(v)];
      g.append(draw("circle", { class: "reach", cx, cy, r: 10 }), draw("circle", { cx, cy, r: 5 }));
      parts.push(g);
    });
    parts.push(readout);
    svg.replaceChildren(...parts);
    if (focused) focusPoint();
    if (picker.options.length !== drawn.lines.length) {
      picker.replaceChildren(...drawn.lines.map((_, i) => new Option("", String(i))));
    }
    [...picker.options].forEach((o, i) => (o.textContent = label(drawn.lines[i]?.at ?? 0)));
    picker.value = String(line);
    fill();
    read();
  };

  const set = (next: HapticShape): void => {
    if (letGo) {
      waiting = next;
      return;
    }
    drawn = structuredClone(next);
    smooth = next.smooth;
    line = Math.min(line, drawn.lines.length - 1);
    point = Math.min(point, lastPoint());
    picker.hidden = drawn.lines.length < 2;
    settle();
    show();
  };

  const node = document.createElement("div");
  node.className = "graph";
  node.append(picker, svg, fields, help);
  set(shape);
  return { node, set, line: () => line, end: () => letGo?.() };
}
