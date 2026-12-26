// Typed wrappers over the Rust commands. One place that knows command names, so
// a rename is a compile error here rather than an empty screen at runtime.

import { invoke } from "@tauri-apps/api/core";

import { ruleFromDivider } from "./content";

import type {
  BiosTarget,
  BoardSetup,
  CatalogueStatus,
  CellDraw,
  CellInk,
  ControllerButton,
  ConverterState,
  Device,
  ExportPage,
  Findings,
  FontGlyphs,
  GripKind,
  HapticChoice,
  HapticEdit,
  HapticEdits,
  HapticEffect,
  HapticFamily,
  HapticImport,
  HapticKind,
  HapticOpened,
  HapticSaved,
  HapticTake,
  HapticUser,
  ImportPreview,
  LearnReport,
  MergeParts,
  MergePick,
  MergeReport,
  MergeSource,
  ModuleChoice,
  Page,
  PagesView,
  PageTake,
  Profile,
  ProfileSummary,
  RuleCell,
  SavedBoard,
  Settings,
  SettingsView,
  SignalView,
  SketchOutput,
  SketchPort,
  StoredSignal,
  Update,
  VirpilLight,
  VirpilSetup,
  VirpilUnit,
} from "./types";

/** Whether the catalogue matched DCS-BIOS at startup, or was rebuilt, or why not. */
export const catalogueStatus = () => invoke<CatalogueStatus>("catalogue_status");
export const listDevices = () => invoke<Device[]>("devices");
export const connectedDevices = () => invoke<string[]>("connected_devices");
export const listModules = () => invoke<ModuleChoice[]>("modules");
export const listProfiles = () => invoke<ProfileSummary[]>("profiles");
export const listSignals = (module: string) => invoke<SignalView[]>("signals", { module });
/**
 * What a divider of this many cells will draw, one cell at a time.
 *
 * Asked of the backend rather than worked out here, so the preview cannot
 * drift from the rule the panel is actually sent. Per cell rather than as one
 * string, because a label is drawn in its own colour and the preview has to
 * know which cells are it.
 */
export const dividerRule = (cells: number, label: string) =>
  invoke<RuleCell[]>("divider_rule", { cells, label });

/**
 * One font's glyphs, for drawing a line the way the panel will draw it.
 *
 * Asked for per font rather than sent with the displays, because four fonts of
 * bitmaps is a great deal of data to hand over for a screen nobody may open.
 * Cached by the caller, since a font never changes while the window is up.
 */
export const fontGlyphs = (display: string, font: string) =>
  invoke<FontGlyphs>("font_glyphs", { display, font });

/**
 * What each of these cells would light, drawing these values.
 *
 * For glass that draws from a glyph table rather than from a font: the UFC's
 * segments and the DED's pixels. Asked of the backend rather than worked out
 * here for the same reason a divider is, and more so: which glyph a value
 * lands on depends on the cell it is drawn in, and no two of those cells agree.
 */
export const cellInk = (display: string, cells: CellDraw[]) =>
  invoke<CellInk[]>("cell_ink", { display, cells });

// The converter daemon. Nothing here is needed to edit a profile: a running
// daemon picks up a saved one on its own. See editor/src/converter.ts.
export const converterState = () => invoke<ConverterState>("converter_state");
/** Stops a running converter, waits for it to clear the panels, starts a fresh one. */
export const converterRestart = () => invoke<string>("converter_restart");
/** Asks it to stop and waits while it clears the panels. Starts nothing. */
export const converterStop = () => invoke<string>("converter_stop");
/** Ends it without asking, for one that will not answer. Clears no panels. */
export const converterKill = () => invoke<string>("converter_kill");

// The PC's own settings. A running converter picks up a saved change itself.
export const settingsRead = () => invoke<SettingsView>("settings_read");
export const settingsSave = (settings: Settings) => invoke<void>("settings_save", { settings });
/** Wait up to 10 s for a button on any controller; null when none was pressed. */
export const controllerCapture = () => invoke<ControllerButton | null>("controller_capture");
export const controllerCaptureCancel = () => invoke<void>("controller_capture_cancel");

// Devices the user adds: DCS-BIOS sketch boards and VIRPIL devices.
/** The boards added. Opens nothing. */
export const boardsList = () => invoke<SavedBoard[]>("boards_list");
/** The profiles removing a board would change, by name. */
export const boardRemovePlan = (key: string) => invoke<string[]>("board_remove_plan", { key });
/** Take a board out of every profile that names it, then out of the list. Returns those changed. */
export const boardRemove = (key: string) => invoke<string[]>("board_remove", { key });
/** Every USB serial port there now, for a DCS-BIOS sketch board. Opens nothing. */
export const sketchPorts = () => invoke<SketchPort[]>("sketch_ports");
/** Where a sketch reads one catalogue signal. */
export const biosTarget = (module: string, signal: string) =>
  invoke<BiosTarget>("bios_target", { module, signal });
/** A board as it was added, for editing. Opens nothing. */
export const boardSetup = (key: string) => invoke<BoardSetup>("board_setup", { key });
/**
 * Check a board as adding it, or editing the one `key` names, checks it,
 * refused the same way. Writes nothing.
 */
export const sketchCheck = (
  key: string | null,
  name: string,
  place: string,
  outputs: SketchOutput[],
) => invoke<void>("sketch_check", { key, name, place, outputs });
/** Keep a DCS-BIOS sketch board on `place` with these lights. Opens nothing. */
export const sketchAdd = (name: string, place: string, outputs: SketchOutput[]) =>
  invoke<SavedBoard>("sketch_add", { name, place, outputs });
/** Keep the board `key` as now declared; `place` empty leaves it where it is. */
export const sketchEdit = (key: string, name: string, place: string, outputs: SketchOutput[]) =>
  invoke<SavedBoard>("sketch_edit", { key, name, place, outputs });
/** Every VIRPIL device plugged in now. Opens nothing. */
export const virpilUnits = () => invoke<VirpilUnit[]>("virpil_units");
/** A VIRPIL device as it was added, for editing. Opens nothing. */
export const virpilSetup = (key: string) => invoke<VirpilSetup>("virpil_setup", { key });
/** Check a VIRPIL device as adding it, or editing the one `key` names, checks it. Writes nothing. */
export const virpilCheck = (
  key: string | null,
  name: string,
  place: string,
  lights: VirpilLight[],
) => invoke<void>("virpil_check", { key, name, place, lights });
/** Keep the VIRPIL device at `place` with these lights. Opens nothing. */
export const virpilAdd = (name: string, place: string, lights: VirpilLight[]) =>
  invoke<SavedBoard>("virpil_add", { name, place, lights });
/** Keep the VIRPIL device `key` as now declared; `place` empty leaves it where it is. */
export const virpilEdit = (key: string, name: string, place: string, lights: VirpilLight[]) =>
  invoke<SavedBoard>("virpil_edit", { key, name, place, lights });

export const openProfile = (file: string) => invoke<Profile>("open_profile", { file });
export const defaultProfile = (file: string) => invoke<Profile | null>("default_profile", { file });
/**
 * A new profile for some of a module's aircraft, blank or copied from `from`.
 * Chosen aircraft another profile claims move to the new one.
 */
export const createProfile = (
  module: string,
  name: string,
  aircraft: string[],
  from: string | null,
) => invoke<string>("create_profile", { module, name, aircraft, from });
/** Write the profile. Its pages are saved on their own, by `savePage`. */
export const saveProfile = (file: string, profile: Profile) =>
  invoke<void>("save_profile", { file, profile });
/**
 * Everything the daemon would refuse this profile for, in its own words, and
 * everything it would caution about. No problems means it will load. Run after
 * each edit, not only on save. `working` is the pages open for editing, each
 * with the screen showing it: their rows are marked, and why each could not
 * be saved is said apart from the profile's own problems.
 */
export const checkProfile = (profile: Profile, working: { page: Page; device: string }[]) =>
  invoke<Findings>("check_profile", { profile, working });
/**
 * Every field of a module's pages as the window works with them: a divider
 * from an older file arrives as the rule piece that draws the same line.
 */
function rulesNotDividers(view: PagesView): PagesView {
  for (const page of [...view.pages, ...view.shipped]) page.fields.forEach(ruleFromDivider);
  return view;
}

/** One module's pages, and where the saved profiles use them. */
export const openPages = (module: string) =>
  invoke<PagesView>("open_pages", { module }).then(rulesNotDividers);
/** An id no page has, nor any of `avoid`, the new pages not saved yet. */
export const newPageId = (avoid: string[]) => invoke<string>("new_page_id", { avoid });
/**
 * Save one page to the library, checked as `device` of `profile` would draw
 * it. Returns the module's pages as they now are.
 */
export const savePage = (profile: Profile, page: Page, device: string) =>
  invoke<PagesView>("save_page", { profile, page, device }).then(rulesNotDividers);
/**
 * Delete a page from the library, emptying its slots in every other saved
 * profile on the module, which it names. The open profile's slots are the
 * window's to empty.
 */
export const deletePage = (module: string, id: string, current: string) =>
  invoke<[PagesView, string[]]>("delete_page", { module, id, current }).then(
    ([view, emptied]): [PagesView, string[]] => [rulesNotDividers(view), emptied],
  );
/**
 * Save one stored signal to the module's page file. Returns the module's
 * pages and signals as they now are.
 */
export const saveSignal = (module: string, signal: StoredSignal) =>
  invoke<PagesView>("save_signal", { module, signal }).then(rulesNotDividers);
/** Delete a stored signal no saved page draws. */
export const deleteSignal = (module: string, id: string) =>
  invoke<PagesView>("delete_signal", { module, id }).then(rulesNotDividers);
export const resetProfile = (file: string) => invoke<void>("reset_profile", { file });
/**
 * Delete a profile, first giving its aircraft to `giveTo` if one is named. It
 * must read the same module. A shipped profile whose aircraft would go nowhere
 * is refused, since it would be seeded straight back.
 */
export const deleteProfile = (file: string, giveTo: string | null) =>
  invoke<void>("delete_profile", { file, giveTo });
export const cloneProfile = (file: string, name: string, aircraft: string[]) =>
  invoke<string>("clone_profile", { file, name, aircraft });

// Sharing. The backend runs the file dialogs; the window is allowed none.
/**
 * Where the profile was saved, with the pages its slots show and those in
 * `also`, or null if the dialog was cancelled.
 */
export const exportProfile = (file: string, also: string[]) =>
  invoke<string | null>("export_profile", { file, also });
/** Every page on a profile's module, for choosing which go with an export. */
export const exportPages = (file: string) => invoke<ExportPage[]>("export_pages", { file });
/**
 * Checks the haptic profile at `path`, or asks for one, and suggests a name.
 * Null if the dialog was cancelled.
 */
export const hapticsImportPick = (path: string | null) =>
  invoke<HapticImport | null>("haptics_import_pick", { path });
/**
 * Copies it in as a saved profile, with the effects SimAppPro does not have
 * taken from the shipped one it is for. Returns its id.
 */
export const hapticsImport = (path: string, name: string, base: HapticChoice["profile"]) =>
  invoke<string>("haptics_import", { path, name, base });
/** Makes the other Rotary the same as this one but for gear buffet. Development only. */
export const hapticsMatch = (choice: HapticChoice) => invoke<void>("haptics_match", { choice });
/** Writes a saved one where the user chooses, and returns where. Null if cancelled. */
export const hapticsExport = (id: string) => invoke<string | null>("haptics_export", { id });
/** Why a custom haptic profile will not play, or null if it will. */
export const hapticsProblem = (choice: HapticChoice) =>
  invoke<string | null>("haptics_problem", { choice });
/** The haptic profiles saved here, by name. */
export const hapticsSaved = () => invoke<HapticSaved[]>("haptics_saved");
/** Open the profile chosen, without gear buffet for an aircraft with fixed gear. */
export const hapticsOpen = (choice: HapticChoice, fixedGear: boolean) =>
  invoke<HapticOpened>("haptics_open", { choice, fixedGear });
/** One effect as `edit` leaves it, not saved, for its card. */
export const hapticsEffect = (choice: HapticChoice, edit: HapticEdit, key: string) =>
  invoke<HapticEffect>("haptics_effect", { choice, edit, key });
/**
 * Write the changes over the profile chosen, and `name` if it has a new one. A
 * running converter plays them at once.
 */
export const hapticsSave = (choice: HapticChoice, edits: HapticEdits, name: string | null) =>
  invoke<void>("haptics_save", { choice, edits, name });
/** Save the profile chosen, with the changes, under a new name. Returns its id. */
export const hapticsSaveAs = (choice: HapticChoice, edits: HapticEdits, name: string) =>
  invoke<string>("haptics_save_as", { choice, edits, name });
/** Whether an aircraft is fixed wing or rotary. Null for one that ships as neither. */
export const hapticsKind = (grip: GripKind, file: string) =>
  invoke<HapticKind | null>("haptics_kind", { grip, file });
/** The other aircraft a profile suits, by the shipped one it was made from. */
export const hapticsFamily = (choice: HapticChoice, grip: GripKind, file: string) =>
  invoke<HapticFamily>("haptics_family", { choice, grip, file });
/** Have those aircraft play it, saved at once. Returns any that could not be, and why. */
export const hapticsGive = (choice: HapticChoice, grip: GripKind, files: string[]) =>
  invoke<string[]>("haptics_give", { choice, grip, files });
/** The aircraft that play a saved profile, on the throttle, the stick or both. */
export const hapticsUsers = (id: string) => invoke<HapticUser[]>("haptics_users", { id });
/** Delete a saved profile, once every aircraft playing it plays `replacement`. */
export const hapticsDelete = (id: string, replacement: HapticChoice) =>
  invoke<void>("haptics_delete", { id, replacement });
/**
 * Play one effect, with changes not saved yet, on the throttle's or the
 * stick's grips. Resolves when it is over or stopped; anything already playing
 * stops first. `line` is which of its curves, or null for its strongest.
 */
export const hapticsTry = (
  choice: HapticChoice,
  edits: HapticEdits,
  key: string,
  line: number | null,
  grip: GripKind,
) => invoke<void>("haptics_try", { choice, edits, key, line, grip });
export const hapticsTryStop = () => invoke<void>("haptics_try_stop");
/** Asks for a file and checks it. Null if the dialog was cancelled; refused if it would not load. */
export const importPick = () => invoke<ImportPreview | null>("import_pick");
/**
 * Write the picked profile under `name` for `aircraft`, which must be some of
 * those it came with. Aircraft other profiles fly move to it. A profile left
 * with none is deleted only if `remove` names it, which the user confirms first.
 */
export const importProfile = (
  path: string,
  name: string,
  aircraft: string[],
  remove: string[],
  pages: PageTake[],
  haptics: HapticTake[],
) => invoke<string>("import_profile", { path, name, aircraft, delete: remove, pages, haptics });

/** What the profile in `file` could give another on its module. */
export const mergeParts = (file: string) => invoke<MergeParts>("merge_parts", { file });
/**
 * Take the picked lamps and slots from `from` into the profile `into`. With
 * `write` false nothing is saved, and the report says what it would do.
 * Refused if the result would not load.
 */
export const mergeProfile = (from: MergeSource, into: string, pick: MergePick, write: boolean) =>
  invoke<MergeReport>("merge_profile", { from, into, pick, write });

// Learn mode. The only commands that touch the DCS-BIOS stream, and the only
// ones that leave anything running in the backend between calls.
export const learnStart = (module: string) => invoke<void>("learn_start", { module });
export const learnPoll = () => invoke<LearnReport>("learn_poll");
export const learnAgain = () => invoke<void>("learn_again");
export const learnStop = () => invoke<void>("learn_stop");

// Whether a different release is out. Null when this is the newest, and also
// when the check could not be made, offline most often: no answer, no banner.
export const updateCheck = () => invoke<Update | null>("update_check");
/** Opens the release the check found; the backend holds its address. */
export const openUpdate = () => invoke<void>("open_update");
/** Opens the profile language guide on the project's site. */
export const openGuide = () => invoke<void>("open_guide");
/** Opens the Discord invite. */
export const openDiscord = () => invoke<void>("open_discord");
/** Opens the project's issue list on GitHub. */
export const openIssues = () => invoke<void>("open_issues");
