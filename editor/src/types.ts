// Mirrors the shapes `editor/src-tauri/src/view.rs` serialises, and the profile
// shapes `dsc-config` serialises. Kept as plain types rather than generated,
// because there are few of them and a generator is another thing to install.

/** `{ "equals": 1 }`, `{ "between": [21000, 25000] }`, and so on. */
export type OnWhen =
  | { equals: number }
  | { not_equals: number }
  | { in: number[] }
  | { gte: number }
  | { lte: number }
  | { between: [number, number] }
  | { scale: [number, number] | NamedScale };

/**
 * A scale `dsc-config` writes by name: one that dims as the knob turns up, or
 * that is dark below a cut-off. Otherwise it is the `[dimmest, full]` pair.
 */
export interface NamedScale {
  dimmest: number;
  full: number;
  dark_below?: number;
}

export interface Condition {
  source: string;
  on_when: OnWhen;
}

/**
 * One lamp and what drives it.
 *
 * `conditions` is a list, and every one of them must hold. A single-condition
 * binding is the common case but not the shape: the A-10C half-flaps lamp needs
 * the lever at MVR *and* the gauge inside the half window, because the flaps
 * pass through that window on the way to DN and would otherwise flash the lamp.
 * An empty list is a placeholder, which is a normal state rather than an error.
 */
/** One alternative within `any_of`: conditions that must all hold together. */
export interface Branch {
  conditions: Condition[];
  /** Flashes while it holds. Absent is steady. */
  blink?: BlinkRate;
  /** RRGGBB while this alternative lights the lamp. Absent, the row's colour. */
  colour?: string;
}

/** How fast a block of conditions flashes: twice or three times a second. */
export type BlinkRate = "slow" | "fast";

export interface Binding {
  device: string;
  led: string;
  conditions: Condition[];
  /**
   * Lit whenever the profile is active, reading nothing.
   *
   * Different from an empty condition list, which means "not decided yet" and
   * drives the lamp off. On a lamp that dims, this is also how a fixed
   * brightness is set. Mutually exclusive with `conditions`.
   */
  always?: boolean;
  /**
   * Alternatives, any one of which lights the lamp. Each branch holds only when
   * all of its own conditions hold, so this is a list of ANDs joined by OR.
   * Mutually exclusive with `conditions` and with `always`.
   */
  any_of?: Branch[];
  /**
   * How the alternatives combine. Absent means the brightest wins; `"latest"`
   * follows the alternative whose signal changed last, which is how a lamp
   * follows one of two seats' knobs with nothing saying which seat is taken.
   */
  pick?: "brightest" | "latest";
  /**
   * Whether `conditions` flash while they hold. Absent is steady. Each
   * alternative in `any_of` carries its own instead.
   */
  blink?: BlinkRate;
  /**
   * RRGGBB, on a lamp that has colour: while its own conditions hold, or
   * always, and for any alternative naming none. On a lamp matching another,
   * its colour whatever the other's. Absent, the lamp's own colour.
   */
  colour?: string;
  /** A stored signal of lamp conditions this lamp lights by, in place of its own. */
  signal?: string;
  /**
   * Mirror another lamp on the same device, by name. A link rather than a copy,
   * so changing what the other lamp reads moves this one with it.
   *
   * Only meaningful between lamps that dim: an indicator takes 0 or 1 and has
   * no level to follow. Mutually exclusive with the other three forms.
   */
  same_as?: string | null;
  /** The device holding the `same_as` lamp, when it is not this one. */
  same_as_device?: string | null;
  on: number | null;
  off: number;
  note?: string;
}

/**
 * What one alias band draws: the characters, and a colour of its own where it
 * wants one, or inverse.
 *
 * Bare characters when there is neither, which is the shape every alias
 * written before colours had. It has to go back that way too: the update merge
 * compares rows as JSON, so an alias that changed shape would read as one the
 * user had edited and stop being brought up to a new release.
 */
export type AliasDraw =
  | string
  | { text?: string; colour?: string; inverse?: boolean; small?: boolean; reading?: boolean };

/**
 * One stretch of a needle's travel and what the dial reads along it, for a
 * dial whose marks are not evenly spaced. `raw` is in the counts DCS-BIOS
 * sends, both ends claimed, so the next stretch starts one count on.
 */
export interface Conversion {
  raw: [number, number];
  reads: [number, number];
  /** The colour a reading in this stretch draws in. Text grids only. */
  colour?: string;
  /** Draw a reading in this stretch small. Text grids only. */
  small?: boolean;
}

/** The characters an alias draws, whichever shape it is written in. */
export function aliasText(drawn: AliasDraw): string {
  return typeof drawn === "string" ? drawn : (drawn.text ?? "");
}

/**
 * Whether a band shows the reading itself, styled, rather than characters in
 * its place. Said outright, because a blank band already means draw nothing.
 */
export function aliasSmall(drawn: AliasDraw): boolean {
  return typeof drawn !== "string" && drawn.small === true;
}

/** Whether a band shows the reading itself rather than characters. */
export function aliasShowsReading(drawn: AliasDraw): boolean {
  return typeof drawn !== "string" && drawn.reading === true;
}

/** The colour an alias asks for, if any. */
export function aliasColour(drawn: AliasDraw): string | undefined {
  return typeof drawn === "string" ? undefined : drawn.colour;
}

/** Whether an alias draws inverse. */
export function aliasInverse(drawn: AliasDraw): boolean {
  return typeof drawn !== "string" && drawn.inverse === true;
}

/**
 * An alias in the shape it is stored in: bare characters unless it has a
 * colour or is inverse, so a plain row is byte for byte what it was.
 */
export function aliasOf(
  text: string,
  colour?: string,
  inverse?: boolean,
  reading?: boolean,
  small?: boolean,
): AliasDraw {
  if (!colour && !inverse && !reading && !small) return text;
  // A band showing the reading has no characters of its own to write.
  const out: {
    text?: string;
    colour?: string;
    inverse?: boolean;
    small?: boolean;
    reading?: boolean;
  } = reading ? {} : { text };
  if (colour) out.colour = colour;
  if (inverse) out.inverse = true;
  if (small) out.small = true;
  if (reading) out.reading = true;
  return out;
}

/**
 * One piece of a field's content: characters the user typed, or a signal.
 *
 * A field is a chain of these drawn end to end, because a reading on its own
 * is rarely a readout. `250` says nothing that `RALT 250M` does not say
 * better, and the label, the number and the unit each want their own colour
 * and size.
 *
 * A piece carries `text` or `source`, never both. Everything else on it shapes
 * the one value it draws, so a chain can hold two signals that need different
 * treatment.
 */
export interface Span {
  /** Characters drawn exactly as given, reading nothing. */
  text?: string;
  /** Catalogue signal id. */
  source?: string;
  /**
   * A stored signal's id, on a piece that draws one. The signal shapes the
   * number; the piece only says how it looks.
   */
  signal?: string;
  /** A stored number deciding a switch's cases, in place of `switch`. */
  switch_signal?: string;
  /**
   * Draw nothing, and take whatever cells the rest of the chain leaves.
   *
   * How content reaches both ends of a line. A label at the left and its value
   * hard against the right is a thing a CDU page does constantly, and counting
   * the blanks by hand only works until the value changes width, which is the
   * moment it matters. Two or more gaps split what is left evenly, which
   * spaces three pieces across a line.
   */
  gap?: boolean;
  /** What the gauge reads at each end of its travel. Numbers only. */
  reads?: [number, number];
  /**
   * What the gauge reads along each stretch of its travel, in place of
   * `reads`, for a dial whose marks are not evenly spaced.
   */
  conversions?: Conversion[];
  decimals?: number;
  /** The fewest digits before the point, made up with leading zeros: 001. */
  digits?: number;
  /**
   * How a number lands on its last decimal place. Absent is to the nearest,
   * which a needle wants; `down` is for a drum or anything else that clicks
   * over, which shows 4 until the 5 has fully arrived; `up` shows the next
   * step as soon as it has started towards it.
   */
  round?: "down" | "up";
  /**
   * Start again from zero every this many, after converting and rounding: a
   * drum digit is 0 to 10 wrapping at 10, a compass 0 to 360 wrapping at 360.
   */
  wrap?: number;
  /**
   * Draw a converted reading without its sign, so a face running each way from
   * zero reads as a magnitude with a band beside it naming the direction.
   */
  abs?: boolean;
  /**
   * What to draw for each reading of a number, in place of the number: `SEMI`
   * for a knob at 3, or `ND` for a trim needle anywhere below centre.
   *
   * The key is one reading (`3`), a list of them (`0,1,2`) or a closed band
   * (`-1.5..-0.1`), matched against what the face reads once `reads`,
   * `decimals` and `wrap` have had their turn. A reading no key claims draws
   * as the number. Numbers only.
   */
  value_aliases?: Record<string, AliasDraw>;
  /** Values this module words differently from the glyph table. */
  aliases?: Record<string, string>;
  /** A second text signal whose `i` marks the characters to draw inverse. */
  format?: string;
  /** What colour a text grid draws this piece in. */
  colour?: string;
  /**
   * Draw in the grid's small font.
   *
   * Every font here draws fewer characters small than large, so marking a
   * piece small can take away a character that was fine at full size.
   */
  small?: boolean;
  /** Draw this whole piece inverse, on glass that draws inverse at all. */
  inverse?: boolean;
  /** A second text signal picking each cell's colour through `codes`. */
  colours?: { source: string; codes: Record<string, string> };
  /** Stand-in characters this module sends, rewritten one for one. */
  replace?: Record<string, string>;
  /**
   * Draw this piece in exactly this many cells, whatever it reads.
   *
   * Without one a chain only holds still at its ends: a reading that goes from
   * four characters to three pulls everything after it one cell left, so a
   * layout built around one width comes apart at another. A box is measured
   * before the gaps are, so what surrounds it never moves.
   *
   * It also bounds a gauge with no range, which nothing else does, and turns
   * "this may run past its cells" into an exact answer.
   */
  width?: number;
  /** Where the value sits inside `width`. Means nothing without one. */
  align?: "left" | "right" | "centre";
  /**
   * Fill this gap with a rule rather than with blanks.
   *
   * A rule between two pieces of a chain, where `divider` is a rule instead of
   * a whole field. Elastic, it takes whatever the two ends leave, which is
   * what the three separate fields it replaces could never do.
   */
  rule?: boolean;
  /** Characters set into the middle of this piece's rule. Needs a `width`. */
  label?: string;
  /** The label's colour, its own rather than the rule's. */
  label_colour?: string;
  /**
   * A selector whose position picks which of `cases` this piece draws.
   *
   * Everything else written on a switch is shared by its cases: a case piece
   * that leaves an option unset takes the switch's, so `source` and
   * `decimals` are written once and each case says only what is its own.
   */
  switch?: string;
  /**
   * What the selector reads at each end of its travel, so cases are written
   * in a gauge's units: `"0..999"` lb of fuel rather than counts. Converted
   * in a straight line and rounded to a whole number. Absent matches the
   * position as sent, which is what a knob wants.
   */
  switch_reads?: [number, number];
  /**
   * What a switch draws at each position of its selector, keyed the way a
   * value alias is (`"0"`, `"0,1"`, `"1..3"`) or `"else"`. A case is one piece
   * or a chain of them, each written as only what differs from the switch.
   */
  cases?: Record<string, SpanPatch | SpanPatch[]>;
}

/**
 * A piece inside a switch case, as written: only what differs from the
 * switch. A key left out takes the switch's value, and `null` takes none,
 * for the case that wants no wrap where every other case wraps.
 */
export type SpanPatch = { [K in keyof Span]?: Span[K] | null };

/**
 * One field of a display, and the content that fills it.
 *
 * A field has exactly one owner: nothing chooses between two sources for the
 * same cells at runtime, because the cockpit has already decided what belongs
 * there, or the user has.
 */
export interface Readout {
  device: string;
  display: string;
  /** `"34"` for one cell, `"2-8"` for a run. */
  cells: string;
  /**
   * The pieces of this field, when it has more than one.
   *
   * A field of one piece is written flat instead, with that piece's `source`
   * and styling beside the cells, which is how every profile written before
   * chains is stored and how they have to stay: an update never rewrites a row
   * the user has changed, so a field that came back as a `content` array where
   * a `source` used to be would freeze every row against every later fix.
   *
   * Use `contentOf` rather than reading this, which gives the pieces whichever
   * way the field happens to be written.
   */
  content?: Span[];
  source: string;
  /** Characters drawn as given, for a field of one literal piece. */
  text?: string;
  /** A field of one gap, which is a blank run and refused as such. */
  gap?: boolean;
  small?: boolean;
  inverse?: boolean;
  replace?: Record<string, string>;
  colours?: { source: string; codes: Record<string, string> };
  /**
   * A whole-field rule, from a file written before a rule was a piece.
   *
   * Never seen past the page API: `ruleFromDivider` turns one into a field
   * of one rule piece as it arrives, which draws the same line. It, `label`
   * and `label_colour` are here only for that.
   */
  divider?: boolean;
  /**
   * What colour a text grid draws this in.
   *
   * Chosen in the window on a divider, and carried through untouched on a
   * field, whose colour follows what the aircraft's own CDU does. A new
   * divider starts on the colour the display's other fields agree on, so the
   * rule matches the page it is ruling rather than arriving white on a green
   * screen.
   */
  colour?: string;
  /**
   * Characters set into the middle of a rule, naming what it divides.
   *
   * A rule ends a page; a labelled rule says what the page was. It reads
   * nothing, like the rest of a divider. Dividers only.
   */
  label?: string;
  /**
   * The label's colour, which is its own rather than the rule's: a label drawn
   * in the line's colour reads as part of the line. Absent means it follows
   * the rule, which is what a label on an already coloured rule should look
   * like until somebody says otherwise.
   */
  label_colour?: string;
  /**
   * What the gauge reads in the cockpit at each end of its travel.
   *
   * For a number, and meaningless for a signal that already reports
   * characters. Absent draws the number as sent. DCS-BIOS gives a needle as a
   * position, not a quantity, and nothing says what the dial face is marked
   * with, so this is the user's to supply. Handles faces that start below
   * zero, and ones that run backwards.
   */
  reads?: [number, number];
  /**
   * What the gauge reads along each stretch of its travel, in place of
   * `reads`, for a dial whose marks are not evenly spaced.
   */
  conversions?: Conversion[];
  decimals?: number;
  /** The fewest digits before the point, made up with leading zeros: 001. */
  digits?: number;
  round?: "down" | "up";
  wrap?: number;
  /** Draw a converted reading without its sign. */
  abs?: boolean;
  /** What to draw for each reading of a number, in place of the number. */
  value_aliases?: Record<string, AliasDraw>;
  align?: "left" | "right" | "centre";
  /** Values this module words differently from the glyph table. */
  aliases?: Record<string, string>;
  /**
   * Only paint this field from one crew station.
   *
   * DCS-BIOS exports the whole cockpit whatever seat you are in, so a multicrew
   * aircraft publishes both stations at once and a field cannot tell which
   * reading is yours. Two fields may share cells when their seats differ.
   *
   * Only offered on a module that publishes `SEAT_POSITION`, which is 5 of the
   * 50 catalogued.
   */
  seat?: number;
  /**
   * A second text signal, laid out across the same cells, whose `i` marks the
   * characters to draw inverse.
   *
   * The F-16 DED is the case DCS-BIOS exports: each line arrives as `DED_Ln`
   * and its highlighting as `DED_Ln_FORMAT`, one character for one.
   */
  format?: string;
  note?: string;
}

/**
 * One condition or display field this DCS-BIOS cannot back, placed by index
 * into the profile that was checked. It loads and stays off.
 */
export type FlagView = { text: string } & (
  | { at: "condition"; binding: number; index: number }
  | { at: "branch"; binding: number; branch: number; index: number }
  /** A field on a page carries the page's id, and its index is into the page's fields. */
  | { at: "field"; readout: number; page?: string }
  /** A lamp, through the stored signal it lights by. */
  | { at: "signal"; binding: number }
);

/**
 * A caution about one display field, by its index in `readouts`, or in a
 * page's `fields` when it names the page.
 */
export interface FieldCaution {
  page?: string;
  readout: number;
  text: string;
}

/**
 * One slot in use: the page it shows, or null for a blank screen. A slot not
 * in use is null in `slots` instead; once pages can be swapped from the panel,
 * its line select key will do nothing, where a blank slot's takes the screen
 * dark.
 */
export interface Slot {
  page: string | null;
  /** Kept for swapping pages from the panel. Always null for now. */
  key: null;
}

/** A text grid's six slots, and the one shown when a mission starts. */
export interface PageSlots {
  /** Counting from 1. Absent when every slot is empty. */
  start?: number;
  slots: (Slot | null)[];
}

/**
 * A named screen's worth of text grid fields, kept in the library for its
 * module rather than in a profile. Every profile on the module can show it.
 */
export interface Page {
  /** Fixed when the page is made. What a slot points at. */
  id: string;
  /** What the window shows. Unique on its module. */
  name: string;
  display: string;
  fields: Readout[];
}

/** One slot showing a page, somewhere in the saved profiles. */
export interface PageUse {
  page: string;
  file: string;
  profile: string;
  device: string;
  slot: number;
}

/**
 * One DCS-BIOS signal in a stored signal, shaped the way a reading is, and
 * the cells it takes, or its number added to what the parts before it make.
 */
export type Term = Pick<
  Span,
  | "text"
  | "source"
  | "reads"
  | "conversions"
  | "decimals"
  | "digits"
  | "round"
  | "wrap"
  | "abs"
  | "width"
  | "align"
> & {
  /** Added to what the parts before it make, rather than laid beside them. */
  add?: boolean;
};

/**
 * How every total in a shared result is drawn, wherever a part adds. Shown to
 * the most places either side shows.
 */
export interface Total {
  /** Start again from 0 every this many: 360 for a course. */
  wrap?: number;
  /** Zeros in front to make this many whole digits. */
  digits?: number;
}

/**
 * A number on one module worked out once and named, for any page there to
 * draw: one DCS-BIOS signal shaped, or several laid side by side or added.
 */
export interface StoredSignal {
  /** Fixed when it is made. What a piece points at. */
  id: string;
  /** What the window shows. Unique on its module. */
  name: string;
  note?: string;
  /** A number's parts. Empty on lamp conditions. */
  terms: Term[];
  /** How a total is drawn, where a part adds to the ones before it. */
  total?: Total;
  /**
   * Lamp conditions, written as a lamp's are, for every lamp that lights by
   * this signal. Empty on a number.
   */
  conditions: Condition[];
  any_of?: Branch[];
  pick?: "brightest" | "latest";
  /**
   * Whether `conditions` flash while they hold, for every lamp lit by this
   * signal. Each alternative carries its own.
   */
  blink?: BlinkRate;
}

/** One module's pages, as the editor opens them with a profile. */
export interface PagesView {
  pages: Page[];
  /** Why the module's page file would not load, if it would not. */
  broken: string | null;
  used: PageUse[];
  /** The module's pages as they shipped. A page the user made is not here. */
  shipped: Page[];
  /** The module's stored signals. */
  signals: StoredSignal[];
  /** The stored signals as they shipped. */
  shipped_signals: StoredSignal[];
}

/**
 * What a check found. Problems stop the profile loading; cautions and flags
 * do not.
 */
export interface Findings {
  problems: string[];
  /** About the profile as a whole, listed at the top of the page. */
  cautions: string[];
  /** About what one display field will draw, shown on that field. */
  field_cautions: FieldCaution[];
  /** Why each page open for editing could not be saved, in the order asked. Never the profile's. */
  page_problems: string[][];
  flags: FlagView[];
  /** One line for the page, only when a flagged row needs the DCS-BIOS nightly. */
  notice: string | null;
}

/** Whether the converter daemon is running, and whether there is one to start. */
/** A keyboard key held with a page key to swap a screen's page. */
export type ModifierKey = "ctrl" | "shift" | "alt";

/** A button on any game controller, numbered as DCS numbers it (JOY_BTN12 is 12). */
export interface ControllerButton {
  /** The controller's instance GUID: this one controller on this PC. */
  device: string;
  /** Its product GUID, to find it again under a new instance. */
  product: string;
  name: string;
  button: number;
}

/** What is held with a page key to swap a screen's page. */
export type PageModifier = ModifierKey | ControllerButton;
export type Theme = "system" | "light" | "dark";

/** The PC's own settings, from settings.json beside the profiles. */
export interface Settings {
  page_modifier: PageModifier;
  theme: Theme;
  /** The converter asks GitHub for a newer release and says so when DCS closes. */
  release_check: boolean;
  /** The release skipped from the converter's notice, passed back untouched. */
  skipped_release?: string | null;
}

export interface SettingsView extends Settings {
  /** Why the file could not be read; the defaults are shown instead. */
  problem: string | null;
  /** The modifier is a controller button and that controller is not connected. */
  modifier_missing: boolean;
  /** A development checkout, where features not yet open to everyone show. */
  dev: boolean;
}

/** A board the user added. */
export interface SavedBoard {
  key: string;
  display_name: string;
  /** Which form edits it. */
  kind: "sketch" | "virpil";
  lamps: number;
  /**
   * A sketch board's serial port, now or when added; a VIRPIL device's USB
   * serial number.
   */
  port: string | null;
  /** It is not plugged in now. */
  missing: boolean;
}

/** A USB serial port a DCS-BIOS sketch board could be on. */
export interface SketchPort {
  /** The port's name, such as COM3. */
  place: string;
  /** What USB says is there, when it says. */
  what: string;
  /** The added board found on this port, by name, if one is. */
  taken_by: string | null;
  /** That board's key. */
  taken_key: string | null;
}

/** Where a DCS-BIOS sketch reads an output: a field of one word of the export stream. */
export interface BiosTarget {
  /** Catalogue module it came from; empty for a raw address. */
  module?: string;
  /** Signal id in that module; empty for a raw address. */
  signal?: string;
  address: number;
  mask: number;
  shift: number;
}

/** One light of a sketch board, as it is declared. */
export interface SketchOutput {
  label: string;
  backlight: boolean;
  target: BiosTarget;
  /** Its lamp name, for a light the board already had; held through a new label. */
  name?: string;
}

/** A VIRPIL device plugged in now. */
export interface VirpilUnit {
  /** Its serial number, or its product id when it reports none. */
  place: string;
  /** What it calls itself, such as L-VPC Rotor TCS PLUS. */
  what: string;
  /** The added device found here, by name, if one is. */
  taken_by: string | null;
  taken_key: string | null;
}

/** Which board of a VIRPIL device an LED is on. */
export type VirpilBoard = "on-board" | "slave" | "extra";

/** One light of a VIRPIL device, as it is declared. */
export interface VirpilLight {
  label: string;
  board: VirpilBoard;
  /** 1 to 20, as VIRPIL's tool numbers them. */
  led: number;
  /** RRGGBB at full brightness. */
  colour: string;
  backlight: boolean;
  /** Its lamp name, for a light the device already had; held through a new label. */
  name?: string;
}

/** A VIRPIL device as it was added, for editing. */
export interface VirpilSetup {
  key: string;
  display_name: string;
  /** What it calls itself, when it is plugged in. */
  what: string | null;
  /** Its serial number; empty when it reports none. */
  serial: string;
  lights: (VirpilLight & { name: string })[];
}

/** A board as it was added, for editing. */
export interface BoardSetup {
  key: string;
  display_name: string;
  /** The port it is on now; null when it is not plugged in. */
  port: string | null;
  /** The port it was last seen on. */
  last_port: string;
  lights: (SketchOutput & { name: string })[];
}

export interface ConverterState {
  running: boolean;
  /** The process holding the panels, when one does. */
  pid: number | null;
  /** False in a checkout with no daemon built beside the editor. */
  can_start: boolean;
}

export interface Profile {
  schema_version: number;
  name: string;
  author: string;
  profile_version: string;
  aircraft: string[];
  module: string;
  /**
   * The text grid font to upload, for an aircraft whose own CDU is not one
   * DCS-BIOS exports.
   *
   * An aircraft with a CDU of its own takes its font from the aircraft and is
   * offered no choice. This is for every other one, where nothing has an
   * opinion about what the screen should look like.
   */
  font?: string;
  /** What the throttle's and the stick's motors play in this aircraft. Absent is fixed wing. */
  haptics?: Haptics;
  bindings: Binding[];
  readouts?: Readout[];
  /**
   * Devices this aircraft should not drive at all.
   *
   * Not the same as binding nothing. An unbound device is still swept, so it
   * goes dark, which is what you want for a panel you can see. A disabled one
   * is never written to, which is what you want for a panel that is physically
   * covered: a WinWing ICP and UFC share a swing arm, and whichever is in use
   * hides the other.
   */
  disabled_devices?: string[];
  /**
   * Devices that take another device's setup, keyed by the one that follows.
   * Only between variants, and one step deep. The follower's own rows are
   * kept and ignored while it follows.
   */
  follows?: Record<string, string>;
  /**
   * Page slots for each device with a screen. Everything on a screen comes
   * from a page, so a device with none here shows nothing on it.
   */
  screens?: Record<string, PageSlots>;
}

export interface Led {
  name: string;
  label: string;
  kind: "dimmer" | "indicator";
  max: number;
  on_value: number;
  dimmable: boolean;
  verified: boolean;
  /** Anything worth knowing that the name does not say. Often empty. */
  note: string;
  /**
   * Lamps this dimmer hides at 0, by name. Non-empty marks a gate, such as the
   * PTO2's SL and FLAG, whose value at zero is its daylight floor.
   */
  governs: string[];
  part_id: number;
  index: number;
  /** The lamp's own colour, RRGGBB, on a lamp that has colour; absent otherwise. */
  colour?: string | null;
}

/** A segment display, as far as the window needs to know about one. */
/** One named area of the glass, offered in place of a raw cell run. */
export interface RegionInfo {
  name: string;
  /** `"34"` or `"30-33"`, the same spelling a readout stores. */
  cells: string;
  /** What the aircraft this panel was built for puts here. May be empty. */
  note: string;
}

export interface DisplayInfo {
  key: string;
  cells: number;
  /** Cell index to shape, so a run that cannot take letters can be flagged. */
  shapes: string[];
  regions: RegionInfo[];
  /** Whether this glass can draw a character inverse, which is what decides
   *  whether a highlighting signal is worth offering. */
  draws_inverse: boolean;
  /** Whether this glass is a text grid, drawing characters from a font rather
   *  than from a fixed glyph table. Only a grid can draw a divider. */
  text_grid: boolean;
  /** The colours this glass draws, in the order the panel indexes them. Empty
   *  on anything but a text grid. Named by the backend so the window cannot
   *  offer one the hardware has no index for. */
  colours: string[];
  /** Every font this glass can be given. Empty on anything but a text grid. */
  fonts: FontChoice[];
  /**
   * Runtime aircraft name to the font its own CDU matches.
   *
   * An aircraft in here takes that font and is offered no choice: the glyphs
   * were drawn to match what its module sends, so picking another would only
   * be a way to draw the wrong symbol.
   */
  native_fonts: Record<string, string>;
  /**
   * Per shape, what a lit slot looks like, so a field can be drawn the way
   * this glass will draw it. Empty on a text grid, which has a font instead.
   */
  art: Record<string, ShapeArt>;
  /** The ground and ink this glass shows, for the preview. Null draws white
   *  on black. */
  glass: { ground: string; ink: string } | null;
  /**
   * Runtime aircraft name to the grid its own CDU is drawn on, where that is
   * another width. Its cells and rows replace the ones above for a profile
   * flying only such aircraft. See `onGrid` in pages.ts.
   */
  grids: Record<string, { cells: number; shapes: string[]; regions: RegionInfo[] }>;
}

/**
 * How one shape's slots are drawn.
 *
 * A pixel screen's slot is a pixel of the cell's box, so it needs only the
 * size of that box. A segment screen's slot is a stroke of the character, and
 * nothing about its shape is anywhere in a map of bit indices, so the display
 * carries the drawing: a slot is a list of strokes, and a stroke is a flat run
 * of x and y, two pairs of which at the same point is a dot.
 */
export type ShapeArt =
  | { kind: "pixels"; width: number; height: number }
  | { kind: "strokes"; width: number; height: number; stroke: number; slots: number[][][] };

/** One cell of a field, as the window laid it out, for the backend to look up. */
export interface CellDraw {
  cell: number;
  value: string;
  inverse?: boolean;
}

/** What one cell lights, as the backend's own glyph lookup answers it. */
export interface CellInk {
  /** The slots lit, with any inverse flip applied. */
  lit: number[];
  /** Which shape's art draws them. */
  shape: string;
  /** False where the glyph table has nothing for the value, which on the
   *  panel is a dark cell. */
  drawn: boolean;
}

/** One cell of a rule, as the backend lays it out. */
export interface RuleCell {
  text: string;
  /** Part of the label rather than the line, so it takes the label's colour. */
  label: boolean;
}

/** One font a text grid can be given. */
export interface FontChoice {
  /** Path relative to the display, which is what a profile stores. */
  file: string;
  /** The font's own name, which is the aircraft it was drawn for. */
  name: string;
  /** Every character it draws at full size. */
  large: string;
  /** Every character it draws small, a subset of `large` in all of them. */
  small: string;
}

/**
 * One font's glyphs, for drawing a line the way the panel will.
 *
 * Checking the typed characters against the alphabet is not enough, because
 * these fonts reuse slots: in the A-10C font `%` draws a question mark. A
 * window that showed the typed string would agree with the user and disagree
 * with the panel.
 */
export interface FontGlyphs {
  width: number;
  height: number;
  /** Character to its rows, `.` dark and `X` lit, at full size. */
  large: Record<string, string[]>;
  small: Record<string, string[]>;
}

/** What a grip with a motor is fitted to, which picks the choice it plays. */
export type GripKind = "throttle" | "stick";

/**
 * The haptic profiles an aircraft plays. The throttle's choice is the object's
 * own fields, and `stick` is there only when the stick's differs.
 */
export interface Haptics extends HapticChoice {
  stick?: HapticChoice;
  /** The gear does not retract, so gear buffet is left out of any profile. */
  fixed_gear?: boolean;
}

/**
 * What one kind of grip plays. There are two of Rotary, alike but for gear
 * buffet, which wheels that are always down would set off all flight.
 */
export interface HapticChoice {
  profile: "fixed-wing" | "rotary" | "rotary-gear-buffet" | "off" | "custom";
  /** The file a custom choice plays. */
  file?: string;
  /** The id of the saved profile a custom choice plays, in place of `file`. */
  user?: string;
}

/** A haptic profile saved here. The id never changes; the name is what is shown. */
export interface HapticSaved {
  id: string;
  name: string;
  /** The shipped profile it was made from, where it says. */
  base?: string;
}

/** A file picked to import as a haptic profile, checked. */
export interface HapticImport {
  path: string;
  /** What to call it, for the user to change. */
  suggested: string;
  /** Why it cannot be called that, where it cannot. */
  taken?: string;
  /** The shipped profile it was made from, for one exported here. */
  base?: HapticChoice["profile"];
  /** Why it cannot be, and whether it is because its format is not known. */
  refused?: { why: string; unknown_format: boolean };
}

/** What an aircraft is, whichever Rotary it plays. */
export type HapticKind = "fixed-wing" | "rotary";

/** The aircraft of the kind a haptic profile is made for, but the one open. */
export interface HapticFamily {
  /** The shipped profile they share, by name. */
  kind: string;
  /** `own` names what one plays now, where it is not a shipped profile. */
  others: HapticUser[];
}

/** An aircraft, by its file and name. */
export interface HapticUser {
  file: string;
  name: string;
  own?: string;
}

/** The speeds an effect works between, in knots. */
export interface HapticSpeeds {
  start: number;
  full: number;
}

/** What of an effect can be adjusted, and where it stands. */
export interface HapticSettings {
  enable: boolean;
  /** The strongest it gets, 0 to 100. Null where there is nothing to scale. */
  strength: number | null;
  /** Null for an effect that does not get stronger with speed. */
  speeds: HapticSpeeds | null;
}

/** What a graph's axis measures. */
export interface HapticAxis {
  label: string;
  unit: string;
}

/** An effect's curves by their points, in the units its axes name. */
export interface HapticDrawn {
  /** Shared by every line, in order. */
  x: number[];
  /** What the input is held to, or how long an effect that fires plays. */
  x_range: [number, number];
  /** One for each condition, `at` on the rows' axis, 0 to 100 at each `x`. */
  lines: { at: number; v: number[] }[];
  at_range: [number, number];
}

/** An effect's curves as they play, for its graph. */
export interface HapticShape extends HapticDrawn {
  x_axis: HapticAxis;
  /** What picks between the lines. Null where there is only one. */
  at_axis: HapticAxis | null;
  /** What a smoothed curve plays between its points. Empty for straight lines. */
  smooth: [number, number][];
}

/** One effect of a haptic profile, as its card shows it. */
export interface HapticEffect {
  key: string;
  /** Why the converter cannot play it, if it cannot. */
  problem?: string;
  now: HapticSettings;
  /** Null for one the converter cannot play. */
  shape: HapticShape | null;
  /** As the shipped profile this was made from has it. */
  shipped?: HapticSettings;
  /** Whether it differs from the shipped one at all, curve included. */
  changed: boolean;
}

/** A haptic profile opened for editing. */
export interface HapticOpened {
  effects: HapticEffect[];
  /** Whether it can be saved over, or only saved as a new one. */
  can_save: boolean;
  /** What a reset goes back to, by name. */
  base?: string;
  /** A free name for a new profile made from it. */
  suggested: string;
}

/** Changes to one effect, those made only. Applied in the order listed. */
export interface HapticEdit {
  reset?: boolean;
  /** Its curves drawn again, at the strength and speeds they show. */
  drawn?: HapticDrawn;
  enable?: boolean;
  strength?: number;
  speeds?: HapticSpeeds;
}

/** The changes made to a profile, by effect. */
export type HapticEdits = Record<string, HapticEdit>;

export interface Device {
  key: string;
  display_name: string;
  product_name: string;
  leds: Led[];
  displays: DisplayInfo[];
  /**
   * Other devices that are this one under another name: the MCDU's three
   * seats, the MFD's three positions. A profile can point this one at any of
   * them rather than setting it up again.
   */
  variants: string[];
  /**
   * What each page key is called, in slot order, from data/devices. A screen
   * has one slot per key, or one that never swaps when there are none.
   */
  page_keys: string[];
  /** A board the user added rather than one this release ships. */
  user?: boolean;
  /** A web device's page, as a file for OpenKneeboard. Absent for a panel. */
  web_file?: string;
  /** Why a web device's page could not be written, when it could not. */
  web_file_problem?: string;
  /** The grips with a vibration motor. Absent for every panel but a throttle or a stick. */
  motors?: { name: string; grip: GripKind }[];
}

/** A profile picked for import, before anything is written. */
export interface ImportPreview {
  /** Where it was picked from, handed back to `importProfile`. */
  path: string;
  name: string;
  author: string;
  module: string;
  aircraft: string[];
  bound: number;
  total: number;
  /** Rows reading something this DCS-BIOS cannot back. They load and stay off. */
  flagged: number;
  cautions: string[];
  /** What it could give a profile already here, for a merge. */
  parts: MergeParts;
  /** The pages it brings, and what becomes of each here. */
  pages: PagePlan[];
  /** The haptic profiles it brings, and the names they cannot have here. */
  haptics: HapticTake[];
  haptic_names: string[];
}

/** A haptic profile an import brings, under the name given it. */
export interface HapticTake {
  id: string;
  name: string;
}

/**
 * A page an import brings. `same` is already here unchanged and adds nothing;
 * `new_id` is a different page from one here with its id, so it comes in
 * under a new one.
 */
export interface PagePlan {
  id: string;
  name: string;
  fields: number;
  /** A slot in the profile shows it. */
  used: boolean;
  fate: "new" | "same" | "new_id";
  /** What it would be called here; the dialog can change it. */
  name_after: string;
}

/** A page ticked for import, under the name given it. */
export interface PageTake {
  id: string;
  name: string;
}

/** A page on the module, as the export dialog offers it. */
export interface ExportPage {
  id: string;
  name: string;
  /** A slot shows it, so it goes whether ticked or not. */
  used: boolean;
}

/** One filled page slot that can be merged into another profile. */
export interface SlotPart {
  device: string;
  screen: string;
  slot: number;
  /** The page's name, or its id where it cannot be found. Empty when blank. */
  page: string;
  /** The page's id as the source has it; null when blank. */
  page_id: string | null;
  /** Shows a blank screen rather than a page. */
  blank: boolean;
  start: boolean;
}

/** A panel whose assigned lamps can be merged into another profile. */
export interface LightPart {
  device: string;
  label: string;
  /** In the panel's order. */
  lamps: { led: string; label: string }[];
}

export interface MergeParts {
  lights: LightPart[];
  slots: SlotPart[];
}

/** What the user ticked to merge: lamps by name, slots by number. */
export interface MergePick {
  lights: { device: string; led: string }[];
  slots: { device: string; slot: number }[];
}

/** Where a merge takes from: the file picked for import, or a profile here. */
export type MergeSource = { kind: "file"; path: string } | { kind: "profile"; file: string };

/** What merging did, or would do, to one panel's lamps or one page slot. */
export interface MergeChange {
  label: string;
  added: number;
  replaced: number;
  removed: number;
  unchanged: number;
  /** A page slot rather than lamps. */
  pages: boolean;
}

export interface MergeReport {
  changes: MergeChange[];
  notes: string[];
}

export interface ProfileSummary {
  file: string;
  name: string;
  module: string;
  aircraft: string[];
  /** Each aircraft's family, in order: which aircraft this profile could take. */
  families: string[];
  bound: number;
  total: number;
  has_default: boolean;
  error: string | null;
}

export interface ValueLabel {
  value: number;
  label: string;
}

/** One bindable signal, as the typeahead and the hint box need it. */
export interface SignalView {
  id: string;
  description: string;
  category: string;
  control_type: string;
  lamp: boolean;
  /** The lowest number it reports: 0 except for a gauge value converted to a range. */
  min_value: number;
  max_value: number;
  /**
   * True when this signal reports characters rather than a number.
   *
   * A lamp binding compares numbers, so the lamp picker hides these. A display
   * field is the opposite case and wants them, and needs no gauge range for one.
   */
  text: boolean;
  /** Characters in the field, for a text signal. Zero otherwise. */
  length: number;
  /** "0 if light is off, 1 if light is on", and the like. */
  reads: string;
  /** Non-empty for signals with few enough values to label individually. */
  values: ValueLabel[];
  /** A lamp's colour as DCS-BIOS gives it, such as "green". Often empty. */
  colour: string;
  /**
   * Set when DCS-BIOS has retired this signal: what it says to read instead,
   * and why. Either may be empty.
   */
  replaced: { use_instead: string; why: string } | null;
}

/** What the editor found when it checked the catalogue against DCS-BIOS. */
export interface CatalogueStatus {
  level: "ok" | "caution" | "error";
  text: string;
}

export interface ModuleChoice {
  key: string;
  aircraft: string[];
  signals: number;
  lamps: number;
}

/** A release other than the one running, from GitHub. */
export interface Update {
  /** VERSION.md as this build carries it. */
  current: string;
  /** The newest release, as its tag has it less the leading v. */
  latest: string;
}

/** One signal that moved in the cockpit, as learn mode reports it. */
export interface LearnChange {
  id: string;
  /** What it read before the first movement. Null if it was still arriving. */
  from: string | null;
  to: string;
  /**
   * How many times it has moved since the panel was opened.
   *
   * One is a switch being thrown. A hundred is a gauge, and the list is ordered
   * by this so the thing you just did comes out on top.
   */
  moves: number;
  /** Characters rather than a number, so the value is shown quoted. */
  text: boolean;
}

/** Everything the learn panel asks for on a poll. */
export interface LearnReport {
  module: string;
  listening: boolean;
  /**
   * Whether every signal has a starting value yet. Before this an empty list
   * means "still reading the cockpit" and after it means "nothing moved".
   */
  ready: boolean;
  datagrams: number;
  /** What DCS says it is flying, once the stream has said. */
  aircraft: string | null;
  error: string | null;
  changes: LearnChange[];
}
