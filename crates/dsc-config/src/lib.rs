//! Catalogue, device inventory and profile types.
//!
//! The catalogue is generated from DCS-BIOS by [`catalogue_build`]; the
//! device inventory is `data/devices`, one file per maker. Profiles are authored by the user,
//! keyed by LED rather than by signal  see docs/CONFIG.md.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub mod bundle;
pub mod catalogue_build;
pub mod daemon;
pub mod display;
pub mod log;
pub mod mcdu_font;
pub mod merge;
pub mod nightly_only;
pub mod pages;
pub mod paths;
pub mod release;
pub mod settings;
pub mod stored;
pub mod user_devices;
pub mod web;

pub use pages::{Page, PageFile, PageLibrary, PageRun, PageSlots, Pages, Slot, SlotNote, SlotRun};
pub use stored::{Join, StoredCache, StoredSignal, StoredValue, Term, Total};

/// The profile format this version reads and writes. Version 2 is the first
/// with MCDU pages, and version 1 files are refused rather than migrated.
pub const SCHEMA_VERSION: u32 = 2;

/// The release, exactly as `VERSION.md` states it. The manifests hold a semver
/// form of it (see `tools/version.py`); this is the one to show people.
///
/// A preview build adds `-preview.` and its short commit, so a tester's report
/// names the preview and the update check can tell it from the release that
/// follows it. The manifests are not changed: a preview of beta.021 installs
/// as beta.021.
pub fn version() -> &'static str {
    static VERSION: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    VERSION.get_or_init(|| {
        let release = include_str!("../../../VERSION.md").trim();
        match preview() {
            Some(p) => format!("{release}-preview.{}", p.short),
            None => release.to_string(),
        }
    })
}

/// What a preview build knows about itself.
pub struct Preview {
    /// The commit, shortened as in the version.
    pub short: &'static str,
    /// When the commit was made, ISO 8601 in UTC, so it orders as text against
    /// GitHub's release dates.
    pub committed: &'static str,
}

/// Set only by the preview pipeline (`.github/workflows/preview.yml`), which
/// builds main after CI passes. Any other build, a release included, is not a
/// preview.
pub fn preview() -> Option<Preview> {
    if option_env!("DSC_CHANNEL") != Some("preview") {
        return None;
    }
    let commit = commit()?;
    Some(Preview {
        short: commit.get(..7).unwrap_or(commit),
        committed: option_env!("DSC_COMMIT_TIME").filter(|t| !t.is_empty())?,
    })
}

/// What the once-per-version update of profiles and pages records as done.
///
/// The release's own version, plus the commit for a preview. Two previews of
/// one release are different builds that may ship different defaults, so each
/// merges once; the release after them merges again, which changes nothing
/// where its defaults match the last preview's.
pub fn update_key() -> &'static str {
    static KEY: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    KEY.get_or_init(|| match preview() {
        Some(p) => format!("{}+preview.{}", env!("CARGO_PKG_VERSION"), p.short),
        None => env!("CARGO_PKG_VERSION").to_string(),
    })
}

/// The commit this was built from. The release pipeline sets `DSC_COMMIT`, so
/// an installed copy names the exact source it was compiled from; any other
/// build has none.
pub fn commit() -> Option<&'static str> {
    option_env!("DSC_COMMIT").filter(|c| !c.is_empty())
}

/// The version with its commit, for `--version` and the daemon log, so a
/// report from a user leads back to the source that built it.
pub fn build_label() -> &'static str {
    static LABEL: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    LABEL.get_or_init(|| format!("{} ({})", version(), commit().unwrap_or("local build")))
}

pub use display::{
    divider_rule, divider_text, min_divider_cells, text_cells, AliasDraw, Align, Case, CaseKey,
    CaseWritten, Cases, Cell, CellRange, Colour, ColourSource, Conversion, Display,
    DisplayCatalogue, Glass, Glyph, Grid, Reading, Readout, Region, Round, RuleCell, Screen,
    ShapeArt, Span, SpanPatch, StrokeArt, TextCell, TextGrid, Transport, Tri, ValueBand,
    SEAT_SIGNAL,
};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("json in {1}: {0}")]
    Json(serde_json::Error, String),
    #[error("no catalogue entry for aircraft {0:?}")]
    UnknownAircraft(String),
    #[error(
        "LED {0:?} has a condition with no signal chosen yet; pick one or delete the condition"
    )]
    UnfinishedCondition(String),
    #[error("the field on {1} of display {0:?} has a piece with nothing in it; give it characters or a signal, or take the piece out")]
    UnfinishedField(String, String),
    #[error("profile references unknown LED {0:?} on device {1:?}")]
    UnknownLed(String, String),
    #[error("LED {0:?} was given on={1}, above its maximum of {2}")]
    OutOfRange(String, u8, u8),
    #[error("no shipped default named {0:?} to reset from")]
    NoDefault(String),
    #[error("{0:?} is not a profile file name")]
    NotAProfileFile(String),
    #[error(
        "LED {0:?} is set to always on but also carries conditions; it can have one or the other"
    )]
    AlwaysWithConditions(String),
    #[error("LED {0:?} carries both conditions and any_of; put every alternative in any_of")]
    ConditionsWithAnyOf(String),
    #[error("LED {0:?} has an alternative in any_of with no conditions in it")]
    EmptyBranch(String),
    #[error("LED {0:?} picks between alternatives but has none; pick applies only to any_of")]
    PickWithoutAlternatives(String),
    #[error("LED {0:?} mirrors {1:?}, which has no row on device {2:?}")]
    UnknownMirror(String, String, String),
    #[error("LED {0:?} mirrors {1:?}, which mirrors something itself; a mirror must point at a lamp that reads signals")]
    MirrorChain(String, String),
    #[error("LED {0:?} mirrors another lamp and also carries its own conditions; it can have one or the other")]
    MirrorWithConditions(String),
    #[error("LED {0:?} and {1:?} cannot mirror each other; only lamps that dim can, because an on/off lamp has no level to follow")]
    MirrorNotDimmable(String, String),
    #[error("display {0:?} is malformed: {1}")]
    BadDisplay(String, String),
    #[error("MCDU font {0:?} does not fit its upload: {1}")]
    BadFont(String, String),
    #[error("{0:?} has no font for {1}: its screen follows the aircraft's own CDU, and this one has none that DCS-BIOS exports")]
    NoNativeFont(String, String),
    #[error("{0:?} is not a character the font {1} draws, but cells {2} are told to put it there")]
    NotInFont(char, String, String),
    #[error(
        "{0:?} is not something {1:?} can draw on cells {2}, so they would stay dark where it goes"
    )]
    NotInGlyphs(String, String, String),
    #[error("a replacement swaps one character for one character; {0:?} to {1:?} is not that")]
    ReplaceNotOneChar(String, String),
    #[error("a piece of cells {1} on display {0:?} has both characters to draw and the signal {2:?} to read; it can have one")]
    SpanReadsAndWrites(String, String, String),
    #[error("a gap on cells {1} of display {0:?} also has something to draw; a gap is the blank space left over and draws nothing of its own")]
    GapHasContent(String, String),
    #[error("cells {1} of display {0:?} hold nothing but gaps, which would draw an empty run")]
    NothingButGaps(String, String),
    #[error("a colour code is one character; {0:?} is not")]
    ColourCodeNotOneChar(String),
    #[error("cells {1} of display {0:?} are given a colour or size, which only a text grid draws")]
    StyleNotDrawn(String, String),
    #[error("cells {1} of display {0:?} are given a divider, which only a text grid draws")]
    DividerNotDrawn(String, String),
    #[error("the divider on {1} of display {0:?} also names a signal {2:?}; a divider draws a fixed rule and reads nothing")]
    DividerReadsSignal(String, String, String),
    #[error("the label {4:?} on the divider on {1} of display {0:?} does not fit: it has {2} cells and needs {3}, a dash and a blank each side of the label")]
    DividerLabelTooWide(String, String, usize, usize, String),
    #[error("a rule on {1} of display {0:?} is written on a piece that draws its own content; only a gap can be a rule")]
    RuleNotOnGap(String, String),
    #[error("the label {2:?} on a rule on {1} of display {0:?} may come and go: the rule is as wide as the readings beside it leave it, so the label is dropped in any frame where they take the room it needs")]
    RuleLabelMayNotFit(String, String, String),
    #[error("the label {4:?} on a rule on {1} of display {0:?} does not fit: the rule is {2} cells wide and needs {3}, a dash and a blank each side of the label")]
    RuleLabelTooWide(String, String, usize, usize, String),
    #[error("a label {2:?} on {1} of display {0:?} is written on a piece that is not a rule; only a rule sets a label into itself")]
    LabelNotOnRule(String, String, String),
    #[error(
        "a fixed width of {2} on {1} of display {0:?} is wider than the {3} cells the field has"
    )]
    SpanWiderThanField(String, String, usize, usize),

    #[error("display {0:?} has no cell {1}")]
    NoSuchCell(String, usize),
    #[error("{0:?} cannot be drawn on a {1} cell of display {2:?}")]
    NoSuchGlyph(String, String, String),
    #[error("device {0:?} has no display named {1:?}")]
    NoDisplayOnDevice(String, String),
    #[error("no display map named {0:?}; expected one in data/displays")]
    UnknownDisplay(String),
    #[error("display {0:?} has {1} cells, so the run {2} runs off the end of it")]
    CellsOutOfRange(String, usize, String),
    #[error("cell runs {0} and {1} on display {2:?} overlap; a field has one source")]
    CellsOverlap(String, String, String),
    #[error("{0:?} already reports characters, so a range would mean nothing")]
    RangeOnText(String),
    #[error("{0:?} already reports characters, so aliases for its values would mean nothing")]
    AliasesOnText(String),
    #[error("aliases {0} and {1} on {2:?} both claim the same reading; the lower one draws it")]
    AliasBandsOverlap(String, String, String),
    #[error("alias {0} on {1:?} is outside everything the face reads, {2} to {3}, so nothing would ever draw it")]
    AliasBandUnreachable(String, String, String, String),
    #[error("alias {0} on {1:?} shows the reading and also has {2:?} to draw in its place; it can do one")]
    AliasReadingAndText(String, String, String),
    #[error("alias {0} on {1:?} shows the reading with no colour, inverse or small font, which is how the reading draws without it; give it one, or take it out")]
    AliasReadingUnstyled(String, String),
    #[error(
        "{0:?} is converted two ways, by a range and by a list of conversions; it can have one"
    )]
    ReadsAndConversions(String),
    #[error("the conversion of counts {1} to {2} on {0:?} ends before it starts")]
    ConversionBackwards(String, u16, u16),
    #[error("conversions {1} and {2} on {0:?} both claim some of the same counts")]
    ConversionsOverlap(String, String, String),
    #[error("the conversion of counts {1} on {0:?} runs past {2}, the most DCS-BIOS sends, so part of it is never used")]
    ConversionPastMax(String, String, u16),
    #[error("counts {1} on {0:?} have no conversion")]
    Unconverted(String, String),
    #[error("profile disables device {0:?}, which is not a device we know")]
    DisablesUnknownDevice(String),
    #[error("{0:?} is set to follow {1:?}, and {2:?} is not a device we know")]
    FollowsUnknownDevice(String, String, String),
    #[error("{0:?} is set to follow itself")]
    FollowsItself(String),
    #[error(
        "{0:?} follows {1:?}, which follows another device in turn; point it at that one instead"
    )]
    FollowChain(String, String),
    #[error("{0:?} cannot follow {1:?}: they are different hardware, so the lamps and screens would not line up")]
    FollowsDifferentHardware(String, String),
    #[error("a field is set to seat {0}, but module {1:?} does not report {2}, so nothing would ever be painted there")]
    SeatNotReported(u32, String, &'static str),
    #[error("seat {0} is not one this module has; {1} reports 0 to {2}")]
    NoSuchSeat(u32, &'static str, u32),
    #[error("display {0:?} cannot draw inverse characters, so the format signal on {1} would do nothing")]
    FormatNotDrawn(String, String),
    #[error("{0:?} is a number; a format signal has to be characters, one per cell")]
    FormatNotText(String),
    #[error("DCS-BIOS not found at {0}, so there is nothing to build a catalogue from")]
    NoBios(PathBuf),
    #[error("another DCS Signal Converter process is building the catalogue and has not finished; if none is running, delete {0}")]
    CatalogueBusy(PathBuf),
    #[error("this profile was made before MCDU pages (schema version {0}) and this version reads only version 2; reset your app data, or make the profile again")]
    MadeBeforePages(u32),
    #[error(
        "this profile is schema version {0}, made by a newer DCS Signal Converter than this one"
    )]
    NewerSchema(u32),
    #[error("cells {1} of display {0:?} are a field of the profile's own, but a screen takes every field from a page; put it on a page instead")]
    LooseScreenField(String, String),
    #[error("the profile gives page slots to {0:?}, which is not a device we know")]
    SlotsOnUnknownDevice(String),
    #[error("{0:?} has page slots, but no screen to show them on")]
    SlotsWithoutScreen(String),
    #[error("{0:?} has {1} page slots, but {2} page keys; a disabled slot is written as null")]
    SlotCount(String, usize, usize),
    #[error("the device inventory lists {1} twice on {0:?}")]
    ButtonTwice(String, String),
    #[error("the device inventory gives {0:?} the page key {1:?}, which is none of its buttons")]
    UnknownPageKey(String, String),
    #[error("the device {0:?} is in both {1} and {2}; a key can name only one device")]
    DeviceTwice(String, String, String),
    #[error("{0:?} starts on slot {1}, which holds no page")]
    StartNotFilled(String, usize),
    #[error("{0:?} has pages in its slots but does not say which one to start on")]
    NoStartSlot(String),
    #[error(
        "slot {1} of {0:?} sets a key, which is kept for swapping pages and must be null for now"
    )]
    SlotKeySet(String, usize),
    #[error("slot {1} of {0:?} shows the page {2:?}, which is for {3}; a page reads signals by id, so it works only on its own module")]
    PageOnOtherModule(String, usize, String, String),
    #[error("slot {1} of {0:?} shows the page {2:?}, which is drawn on {3:?}, a screen {0:?} does not have")]
    PageOnOtherDisplay(String, usize, String, String),
    #[error("the page {0:?} in slot {1} of {2:?}: {3}")]
    OnPage(String, usize, String, Box<Error>),
    #[error("a page needs a name")]
    PageUnnamed,
    #[error("a page on {1} is already called {0:?}")]
    PageNameTaken(String, String),
    #[error("the page {0:?} is drawn on {1:?}, which is not a display we know")]
    PageOnUnknownDisplay(String, String),
    #[error("the switch on {1} of display {0:?} reads {2:?} but has no cases, so it draws nothing; add a case or take the switch out")]
    SwitchWithoutCases(String, String, String),
    #[error("a piece on {1} of display {0:?} has cases but no switch to choose between them; pick the signal that decides")]
    CasesWithoutSwitch(String, String),
    #[error("the switch on {1} of display {0:?} has {2}, which belongs to a piece in one of its cases; a switch only shares how its cases read")]
    SwitchCarries(String, String, &'static str),
    #[error("a case of the switch on {1} of display {0:?} holds another switch on {2:?}; a switch cannot sit inside another")]
    SwitchInSwitch(String, String, String),
    #[error("{0:?} reports characters, so it has no position for a switch to match; only its else case would ever draw")]
    SwitchOnText(String),
    #[error("cases {0} and {1} of the switch on {2:?} both claim the same position; the lower one draws it")]
    SwitchCasesOverlap(String, String, String),
    #[error("case {0} of the switch on {1:?} is outside what it reads, {2}, so nothing would ever draw it")]
    SwitchCaseUnreachable(String, String, String),
    #[error("a piece on {1} of display {0:?} converts a switch's selector but is not a switch; pick the signal that decides")]
    SwitchReadsWithoutSwitch(String, String),
    #[error("positions {1} of {0:?} have no case and the switch has no else")]
    SwitchUncovered(String, String),
    #[error("a piece on {1} of display {0:?} draws the shared result {2:?}, which is not among this module's shared results; pick another or take the piece out")]
    UnknownStoredSignal(String, String, String),
    #[error("a piece on {1} of display {0:?} draws a shared result and also has characters or a signal of its own; it can have one")]
    StoredAndOther(String, String),
    #[error("the piece drawing {2:?} on {1} of display {0:?} also says how to shape the number; a shared result shapes its own, so change it there")]
    ShapingOnStored(String, String, String),
    #[error("a shared result or shared conditions need a name")]
    StoredUnnamed,
    #[error("a shared result or shared conditions on {1} already go by {0:?}")]
    StoredNameTaken(String, String),
    #[error("the shared result {0:?} reads nothing; give it a signal to read")]
    StoredWithoutTerms(String),
    #[error("the shared result {0:?} has a part with no signal chosen yet; pick one or take the part out")]
    StoredTermUnfinished(String),
    #[error("the shared result {0:?} has a symbol part with {1:?} in it; a symbol part takes only digits, '.', '-' and '+', since words belong to the field drawing it")]
    StoredTermNotNumber(String, String),
    #[error("the shared result {0:?} gives a conversion a colour or size; how it draws belongs to the field drawing it, as a band")]
    StoredTermStyled(String),
    #[error("{0:?} has both parts and lamp conditions; it is a shared result or shared conditions, not both")]
    StoredTwoKinds(String),
    #[error("the shared result {0:?} adds the symbol part {1:?}, which is not a number; type one, such as 180 or -90")]
    StoredSumPartNotNumber(String, String),
    #[error("the shared result {0:?} adds a total that takes in {1}, but {1} sends characters, not a number; move it after the last part added or pick another signal")]
    StoredSumOfText(String, String),
    #[error("the shared conditions {0:?} carry both conditions and any_of; put every alternative in any_of")]
    StoredConditionsWithAnyOf(String),
    #[error("the shared conditions {0:?} have an alternative with no conditions in it")]
    StoredEmptyBranch(String),
    #[error("the shared conditions {0:?} pick between alternatives but have none; pick applies only to any_of")]
    StoredPickWithoutAlternatives(String),
    #[error("the shared conditions {0:?} have a condition with no signal chosen yet; pick one or delete the condition")]
    StoredUnfinishedCondition(String),
    #[error(
        "{0:?} is lamp conditions, so it has no number for a screen to draw or a switch to read"
    )]
    StoredNotANumber(String),
    #[error("LED {0:?} lights by {1:?}, which is a shared result, not shared conditions")]
    LampSignalNotConditions(String, String),
    #[error("LED {0:?} lights by the shared conditions {1:?}, which are not among this module's shared conditions; pick others or take them off")]
    UnknownLampSignal(String, String),
    #[error("LED {0:?} lights by shared conditions and is also always on or matches a lamp; it can have one")]
    LampSignalWithConditions(String),
    #[error("the switch on {1} of display {0:?} is decided by both a signal and a shared result; it can have one")]
    SwitchTwoDeciders(String, String),
}

impl Error {
    /// Whether this is a caution rather than a reason to refuse a profile.
    ///
    /// These hang on DCS-BIOS saying a signal is text or a number. It is right
    /// nearly always and wrong sometimes, and when it is wrong only the user,
    /// looking at the panel, can tell. The worst a wrong one does is a setting
    /// that changes nothing.
    ///
    /// A character the font lacks is not one of these. The font is ours, it is
    /// what the panel is sent, and a character missing from it is a blank cell
    /// for certain.
    /// Both band faults are these. A band nothing can reach is dead
    /// configuration, and the likeliest way to write one is to band a
    /// converted face in the raw counts DCS-BIOS sends.
    ///
    /// A label on a rule whose width the readings beside it decide is one
    /// too. It is not certain, which is the whole of it: the rule may well
    /// have the room in every frame the aircraft actually flies, and only the
    /// user knows how wide their readings get. `divider_rule` drops a label
    /// that will not fit and draws a plain line, so the cost of being wrong
    /// is a line without its name rather than a broken field.
    ///
    /// Two bands claiming one reading is a caution rather than a refusal even
    /// though it is ambiguous, because it is not undefined: bands are held in
    /// order of where they start, so the lower one draws, every time. Unlike
    /// two fields claiming a cell, nothing here is unresolvable, and the cost
    /// of being strict is the wrong way round. A profile is refused whole, so
    /// refusing this one would take every lamp and every screen dark over one
    /// row drawing the first of two words the user wrote. A row the user owns
    /// is never rewritten by an update, so a profile that started loading
    /// could not be repaired for them either.
    pub fn is_advisory(&self) -> bool {
        if let Error::OnPage(.., inner) = self {
            return inner.is_advisory();
        }
        matches!(
            self,
            Error::RangeOnText(_)
                | Error::AliasesOnText(_)
                | Error::FormatNotText(_)
                | Error::AliasBandUnreachable(..)
                | Error::AliasBandsOverlap(..)
                | Error::ConversionsOverlap(..)
                | Error::ConversionPastMax(..)
                | Error::Unconverted(..)
                | Error::RuleLabelMayNotFit(..)
                | Error::NotInGlyphs(..)
                | Error::SwitchOnText(_)
                | Error::SwitchCasesOverlap(..)
                | Error::SwitchCaseUnreachable(..)
                | Error::SwitchUncovered(..)
        )
    }

    /// Why an advisory loads anyway, to follow what it says.
    ///
    /// Two different reasons, so two sentences. Most of these hang on
    /// DCS-BIOS metadata, which may simply be wrong about the signal. A
    /// label that may not fit hangs on nothing outside the profile: the
    /// arithmetic is certain and it is the readings it depends on, which only
    /// the user can say the real width of.
    pub fn advisory_note(&self) -> &'static str {
        match self {
            Error::OnPage(.., inner) => inner.advisory_note(),
            Error::RuleLabelMayNotFit(..) => {
                "It will load anyway: give the rule a fixed width to hold the label for certain."
            }
            // Only the table's own entries are known, and a value can still
            // reach the glass by another spelling, so the user decides.
            Error::NotInGlyphs(..) => "It will load anyway, and may still draw if the glass has it under another spelling.",
            // The arithmetic settles both of these, so the note says how.
            Error::ConversionsOverlap(..) => "It will load anyway: the lower conversion converts the counts both claim.",
            Error::Unconverted(..) => "It will load anyway: those counts read as the end of the nearest conversion.",
            Error::SwitchCasesOverlap(..) => "It will load anyway: the lower case draws the positions both claim.",
            Error::SwitchCaseUnreachable(..) => "It will load anyway: that case simply never draws.",
            Error::SwitchUncovered(..) => "It will load anyway: the switch draws nothing in those positions.",
            _ => "It will load anyway, in case DCS-BIOS is wrong about it.",
        }
    }
}

pub type Result<T> = std::result::Result<T, Error>;

fn read_json<T: for<'de> Deserialize<'de>>(path: &Path) -> Result<T> {
    let text = std::fs::read_to_string(path)?;
    serde_json::from_str(&text).map_err(|e| Error::Json(e, path.display().to_string()))
}

// ---------------------------------------------------------------- catalogue

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Output {
    pub address: u16,
    pub mask: Option<u16>,
    #[serde(default)]
    pub shift: u8,
    /// The lowest value it reports, where that is known and not 0: a gauge
    /// value converted to a range such as 10 to 75.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_value: Option<u32>,
    pub max_value: Option<u32>,
    /// Byte length of a string output. Sized separately from `max_value`
    /// because DCS-BIOS uses `max_length` for strings, and the decoder needs it
    /// to know how many bytes to read.
    pub max_length: Option<u16>,
    #[serde(default = "default_type")]
    pub r#type: String,
    #[serde(default)]
    pub description: String,
    /// True when the signal has few enough values to offer as a dropdown.
    #[serde(default)]
    pub discrete: bool,
    /// Present when `discrete`: the exact values the signal can report.
    #[serde(default)]
    pub values: Vec<ValueLabel>,
}

fn default_type() -> String {
    "integer".to_string()
}

impl Output {
    /// The largest number this output can report, as a display field reads it.
    ///
    /// DCS-BIOS leaves `max_value` off some outputs, and the value is a single
    /// 16 bit word whatever it says, so both fall back to the word's own top.
    pub fn number_max(&self) -> u16 {
        self.max_value
            .unwrap_or(u32::from(u16::MAX))
            .min(u32::from(u16::MAX)) as u16
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ValueLabel {
    pub value: u32,
    pub label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Signal {
    pub id: String,
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub control_type: String,
    /// A lamp's colour, where DCS-BIOS gives one. Empty otherwise.
    #[serde(default)]
    pub color: String,
    /// Present when DCS-BIOS has retired this signal.
    #[serde(default)]
    pub deprecated: Option<Deprecated>,
    pub outputs: Vec<Output>,
}

/// Why DCS-BIOS retired a signal, and what it says to read instead. Either may
/// be empty.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Deprecated {
    #[serde(default)]
    pub use_instead: String,
    #[serde(default)]
    pub why: String,
}

impl Signal {
    /// The output a binding reads. Controls occasionally publish more than one;
    /// the first is the canonical value.
    pub fn primary(&self) -> Option<&Output> {
        self.outputs.first()
    }

    /// Whether this is a cockpit lamp, as opposed to a switch, dial or gauge.
    /// Lamps sort first in the editor, but every signal is bindable.
    pub fn is_lamp(&self) -> bool {
        self.control_type == "led"
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Module {
    pub module: String,
    #[serde(default)]
    pub aircraft: Vec<String>,
    pub signals: Vec<Signal>,
}

impl Module {
    pub fn load(path: &Path) -> Result<Self> {
        read_json(path)
    }

    pub fn signal(&self, id: &str) -> Option<&Signal> {
        self.signals.iter().find(|s| s.id == id)
    }
}

/// Every module in `data/catalogue`, indexed by the aircraft names DCS reports.
#[derive(Debug, Default)]
pub struct Catalogue {
    modules: HashMap<String, Module>,
    by_aircraft: HashMap<String, String>,
    /// The DCS-BIOS release this was built from, from `index.json`.
    bios_version: Option<String>,
    /// Where the running DCS-BIOS reports its release in the stream.
    version_signal: Option<catalogue_build::VersionSignal>,
}

impl Catalogue {
    pub fn load_dir(dir: &Path) -> Result<Self> {
        let mut cat = Catalogue::default();
        for entry in std::fs::read_dir(dir)? {
            let path = entry?.path();
            if path.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            if path.file_name().and_then(|f| f.to_str()) == Some("index.json") {
                continue;
            }
            let module: Module = read_json(&path)?;
            for aircraft in &module.aircraft {
                cat.by_aircraft
                    .insert(aircraft.clone(), module.module.clone());
            }
            cat.modules.insert(module.module.clone(), module);
        }
        if let Some(index) = catalogue_build::read_index(dir) {
            cat.bios_version = index.bios_version;
            cat.version_signal = index.version_signal;
        }
        Ok(cat)
    }

    /// Build a catalogue from modules already in memory.
    ///
    /// The editor holds modules it has parsed or edited without writing them to
    /// disk first, and tests need a fixture that does not depend on the
    /// generated `data/catalogue` (which is machine-local and gitignored).
    pub fn from_modules(modules: Vec<Module>) -> Self {
        let mut cat = Catalogue::default();
        for module in modules {
            for aircraft in &module.aircraft {
                cat.by_aircraft
                    .insert(aircraft.clone(), module.module.clone());
            }
            cat.modules.insert(module.module.clone(), module);
        }
        cat
    }

    /// Resolve the runtime aircraft name (`LoGetSelfData().Name`) to a module.
    pub fn for_aircraft(&self, aircraft: &str) -> Option<&Module> {
        self.by_aircraft
            .get(aircraft)
            .and_then(|key| self.modules.get(key))
    }

    pub fn module(&self, key: &str) -> Option<&Module> {
        self.modules.get(key)
    }

    pub fn modules(&self) -> impl Iterator<Item = &Module> {
        self.modules.values()
    }

    /// The DCS-BIOS release this catalogue was built from. `None` for one
    /// built in memory, or read from a folder with no index.
    pub fn bios_version(&self) -> Option<&str> {
        self.bios_version.as_deref()
    }

    /// Where DCS-BIOS reports its own release in the export stream, as an
    /// address and a length, when the catalogue recorded it.
    pub fn version_signal(&self) -> Option<(u16, u16)> {
        self.version_signal.map(|v| (v.address, v.max_length))
    }
}

// ------------------------------------------------------------------ devices

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LedKind {
    /// Accepts the full 0..=255 range.
    Dimmer,
    /// Accepts 0 or 1 only. Writing 255 is out of range: the device acks it and
    /// nothing lights, which is not the same as "off" and cost us a long
    /// debugging detour. `max` is 1 for these, and `resolve` clamps to it.
    Indicator,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Led {
    pub index: u8,
    pub name: String,
    #[serde(default)]
    pub label: String,
    pub kind: LedKind,
    /// Highest value the lamp accepts. Absent means unmeasured - deliberately
    /// not defaulted to 255, because assuming that produced writes that acked
    /// and did nothing.
    pub max: Option<u8>,
    /// Value meaning "on". Indicators want 1, not 255.
    pub on_value: Option<u8>,
    #[serde(default)]
    pub verified: bool,
    /// Anything worth knowing about this lamp that its name does not say, such
    /// as HOOK being physically dim rather than wrongly driven. Written while
    /// mapping the hardware, and shown in the editor so the next person does
    /// not have to rediscover it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
    /// Lamps this dimmer hides when it is at 0, by name. The PTO2's SL gates
    /// every indicator and FLAG gates the flag lamps, so a profile that drives
    /// either to 0 with the cockpit dark blanks them in daylight. Empty for a
    /// dimmer that governs nothing, such as a backlight.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub governs: Vec<String>,
    /// This lamp lights its part's display. A profile binds it like any other
    /// lamp, but the binding only counts while the profile puts fields on that
    /// display: with nothing drawn the screen is held at 0, so it is black
    /// rather than lit and empty. A bound value not yet known is taken as full.
    ///
    /// The ICP's DED backlight and the MCDU's screen are the cases. Both start
    /// held at full ([`Binding::fresh`]), because at 0 a correctly drawn page
    /// is invisible.
    #[serde(default, skip_serializing_if = "is_false")]
    pub lights_display: bool,
    /// A panel backlight: legends or a lit feature, not an indicator and not a
    /// gate. Every shipped default drives all of these from one source, so the
    /// whole pit dims together.
    #[serde(default, skip_serializing_if = "is_false")]
    pub backlight: bool,
    /// On a DCS-BIOS sketch, the field this output writes. See [`BiosTarget`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bios: Option<BiosTarget>,
    /// On a lamp that shows a colour, the colour it shows at full. The
    /// brightness the engine sends scales it. Absent on a lamp whose colour
    /// is fixed by its hardware, and on a VIRPIL lamp means
    /// [`LampColour::GREEN`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub colour: Option<LampColour>,
}

/// A lamp's colour, written in files as six hex digits, `RRGGBB`, the way
/// VIRPIL's own LED tool takes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct LampColour {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl LampColour {
    /// What a VIRPIL lamp shows when nobody chose: the colour of a panel
    /// that is not RGB-lit.
    pub const GREEN: LampColour = LampColour {
        r: 0,
        g: 0xFF,
        b: 0,
    };
}

impl std::fmt::Display for LampColour {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }
}

impl std::str::FromStr for LampColour {
    type Err = String;

    /// Six hex digits, with or without a leading `#`.
    fn from_str(s: &str) -> std::result::Result<Self, String> {
        let hex = s.trim().trim_start_matches('#');
        let byte = |at: usize| {
            hex.get(at..at + 2)
                .and_then(|h| u8::from_str_radix(h, 16).ok())
        };
        match (hex.len(), byte(0), byte(2), byte(4)) {
            (6, Some(r), Some(g), Some(b)) => Ok(LampColour { r, g, b }),
            _ => Err(format!(
                "{s:?} is not a colour: give six hex digits, RRGGBB"
            )),
        }
    }
}

impl Serialize for LampColour {
    fn serialize<S: serde::Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_string())
    }
}

impl<'de> Deserialize<'de> for LampColour {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        String::deserialize(d)?
            .parse()
            .map_err(serde::de::Error::custom)
    }
}

/// Where a DCS-BIOS sketch reads an output: the word, and the field of it,
/// the sketch was built to listen to.
///
/// The address is the truth, because it is what the sketch was compiled
/// with. The module and signal say where it came from, so the editor can
/// show a name. An address never moves between DCS-BIOS releases (its CI
/// refuses a change that moves one), so a sketch built against any release
/// reads the same address our catalogue gives.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BiosTarget {
    /// Catalogue module, such as `FA-18C_hornet`. Empty for a raw address.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub module: String,
    /// Signal id in that module, such as `INST_PNL_DIMMER`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub signal: String,
    pub address: u16,
    pub mask: u16,
    pub shift: u8,
}

impl BiosTarget {
    /// The highest value the field holds: 65535 for a dimmer word, 1 for a
    /// lamp's bit.
    pub fn field_max(&self) -> u16 {
        self.mask.checked_shr(u32::from(self.shift)).unwrap_or(0)
    }

    /// What goes in the field for a lamp value of `value` out of
    /// [`lamp_max`](Self::lamp_max): itself where the field is no wider than
    /// a lamp, and scaled to fill it where it is, so full is full either way.
    pub fn field_value(&self, value: u8) -> u16 {
        let field = u32::from(self.field_max());
        let lamp = u32::from(self.lamp_max());
        if lamp == 0 {
            return 0;
        }
        let value = u32::from(value).min(lamp);
        ((value * field + lamp / 2) / lamp) as u16
    }

    /// The lamp's own range: the field's, up to the 255 a lamp value holds.
    pub fn lamp_max(&self) -> u8 {
        self.field_max().min(255) as u8
    }
}

/// How to find a HID device again, whichever port it is in: its USB
/// identity. Kept for a device the user added, which a shipped entry cannot
/// describe because two of the same model look the same but for the serial.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HidPlace {
    pub vid: u16,
    /// The product id it had when added. A hint only where the serial
    /// number decides: VIRPIL's tool can change a device's id.
    pub pid: u16,
    /// What USB reports as its serial number. Empty when it reports none:
    /// it is then found only while it is the one device of its id.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub serial_number: String,
}

/// How to find a board on a COM port again, whatever number Windows gives
/// the port this time.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SerialPlace {
    pub vid: u16,
    pub pid: u16,
    /// What USB reports as the board's serial number, which tells two of the
    /// same board apart. Empty when it reports none: the port name is then
    /// all there is.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub serial_number: String,
    /// The port it was on when added, such as `COM3`. Used only when the
    /// board cannot be told apart by the rest.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub port: String,
    #[serde(default = "default_baud")]
    pub baud: u32,
    /// Raise DTR on open. Low by default, as DCSBIOSBridge has it: some
    /// boards reset when it rises.
    #[serde(default, skip_serializing_if = "is_false")]
    pub dtr: bool,
}

/// DCSBIOSBridge's speed, and the DCS-BIOS Arduino library's.
pub const DEFAULT_BAUD: u32 = 250_000;

fn default_baud() -> u32 {
    DEFAULT_BAUD
}

impl Led {
    /// Highest value this lamp accepts, falling back to its kind.
    pub fn max_value(&self) -> u8 {
        self.max.unwrap_or(match self.kind {
            LedKind::Dimmer => 255,
            LedKind::Indicator => 1,
        })
    }

    /// The value to write for "fully on".
    pub fn on_value(&self) -> u8 {
        self.on_value.unwrap_or(self.max_value())
    }

    pub fn is_dimmable(&self) -> bool {
        self.kind == LedKind::Dimmer
    }
}

/// A sub-device addressed by its own part id. One USB interface can host
/// several: the Orion II answers as base plus two handles.
///
/// A part may be written with a list of ids where a newer board answers the
/// same part under another (the CarrierAce UFC 2 is the UFC's `0xbbd0` where
/// the first board's is `0xbed0`, #207). The first is [`Part::part_id`], the
/// part's identity everywhere: profiles, the editor, logs. The rest are
/// [`Part::other_part_ids`], used only by the panel, which writes to whichever
/// id the board answers the heartbeat with.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(try_from = "RawPart", into = "RawPart")]
pub struct Part {
    pub part_id: u32,
    /// Other ids the same part answers under on another board. Empty for
    /// almost every part.
    pub other_part_ids: Vec<u32>,
    pub name: String,
    pub leds: Vec<Led>,
    /// Key of this part's segment display in `data/displays`, if it has one.
    ///
    /// Held on the part rather than the device because a part id is what a
    /// display write is addressed to, and one USB interface can host several
    /// parts of which only some have glass.
    pub display: Option<String>,
    /// The LED index of this part's vibration motor, on a throttle grip that
    /// has one: driven by haptics, never by a profile's lamps. See
    /// docs/HAPTICS.md and docs/PROTOCOL-WINCTRL.md, "Throttle grip motors".
    pub motor: Option<u8>,
    /// Which of a profile's haptics choices the motor plays. Means nothing on
    /// a part without one.
    pub grip: GripKind,
}

/// What a grip with a motor is fitted to, which picks the haptics choice it
/// plays. On the part rather than the device, because the grip is what
/// vibrates.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum GripKind {
    #[default]
    Throttle,
    Stick,
}

impl GripKind {
    pub const ALL: [GripKind; 2] = [GripKind::Throttle, GripKind::Stick];

    /// As a device file and the haptics log write it.
    pub fn name(self) -> &'static str {
        match self {
            GripKind::Throttle => "throttle",
            GripKind::Stick => "stick",
        }
    }
}

impl Part {
    /// Every id this part answers under, [`Part::part_id`] first.
    pub fn part_ids(&self) -> impl Iterator<Item = u32> + '_ {
        std::iter::once(self.part_id).chain(self.other_part_ids.iter().copied())
    }
}

/// A part as a device file writes it: `part_id` one number or a list.
#[derive(Serialize, Deserialize)]
struct RawPart {
    part_id: PartIdField,
    #[serde(default)]
    name: String,
    #[serde(default)]
    leds: Vec<Led>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    display: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    motor: Option<u8>,
    /// Absent is a throttle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    grip: Option<GripKind>,
}

/// One id reads back as a number, so a file that lists none keeps its shape.
#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum PartIdField {
    One(u32),
    Many(Vec<u32>),
}

impl TryFrom<RawPart> for Part {
    type Error = String;

    fn try_from(raw: RawPart) -> std::result::Result<Self, String> {
        let (part_id, other_part_ids) = match raw.part_id {
            PartIdField::One(id) => (id, Vec::new()),
            PartIdField::Many(ids) => match ids.split_first() {
                Some((first, rest)) => (*first, rest.to_vec()),
                None => return Err("part_id lists no part id".to_string()),
            },
        };
        Ok(Part {
            part_id,
            other_part_ids,
            name: raw.name,
            leds: raw.leds,
            display: raw.display,
            motor: raw.motor,
            grip: raw.grip.unwrap_or_default(),
        })
    }
}

impl From<Part> for RawPart {
    fn from(part: Part) -> Self {
        let part_id = if part.other_part_ids.is_empty() {
            PartIdField::One(part.part_id)
        } else {
            PartIdField::Many(part.part_ids().collect())
        };
        RawPart {
            part_id,
            name: part.name,
            leds: part.leds,
            display: part.display,
            motor: part.motor,
            grip: part.motor.map(|_| part.grip),
        }
    }
}

/// The protocol every device spoke before there was more than one, and what a
/// device file that does not name one is taken to mean.
pub const DEFAULT_PROTOCOL: &str = "wctrl";

/// The protocol of a screen drawn in a web page rather than on a panel.
pub const WEB_PROTOCOL: &str = "web";

/// The protocol of the Total Controls panels: a backlight level in a feature
/// report. See crates/dsc-cli/src/panels/tc.rs.
pub const TC_PROTOCOL: &str = "tc";

/// The protocol of a board running a DCS-BIOS Arduino sketch on a COM port,
/// sent the export stream's frames for the outputs the user declared. Only
/// ever a user's board. See crates/dsc-cli/src/panels/sketch.rs.
pub const SKETCH_PROTOCOL: &str = "dcs-bios-sketch";

/// The protocol of a VIRPIL Controls device: lamp colours in a vendor
/// feature report. Only ever a user's device, found by its serial number.
/// See crates/dsc-cli/src/panels/virpil.rs and docs/PROTOCOL-VIRPIL.md.
pub const VIRPIL_PROTOCOL: &str = "virpil";

/// VIRPIL Controls' vendor id.
pub const VIRPIL_VENDOR_ID: u16 = 0x3344;

/// The usage page of the interface a VIRPIL device takes LED commands on.
/// Its joystick interface, on the generic desktop page, takes none.
pub const VIRPIL_USAGE_PAGE: u16 = 0xFF00;

/// Microchip's vendor id, which Total Controls builds on. Other makers use it
/// too, so a device is only theirs if its manufacturer string is also
/// [`TC_MANUFACTURER`].
pub const TC_VENDOR_ID: u16 = 0x04D8;
pub const TC_MANUFACTURER: &str = "Total Controls";

/// Where the converter answers a web device's page with the screen: this
/// machine only.
pub const WEB_ADDRESS: &str = "127.0.0.1:8310";

fn default_protocol() -> String {
    DEFAULT_PROTOCOL.to_string()
}

/// The USB product ids one device can enumerate under, any of which is it.
///
/// Most devices have one. A throttle base takes a different id for every set
/// of grips fitted to it (the Orion II is `0xbe60` alone and `0xbd64` with
/// both F-15EX handles), and swapping a grip re-enumerates it under the new
/// one while DCS runs. Listing them all keeps it one device, so its lamps,
/// which belong to the base's part, follow it through a swap.
///
/// Written in a device file as one number or a list of them. One reads back
/// as a number, so a file nobody lists ids in never changes shape.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsbPids(Vec<u16>);

impl UsbPids {
    pub fn one(pid: u16) -> Self {
        UsbPids(vec![pid])
    }

    pub fn contains(&self, pid: u16) -> bool {
        self.0.contains(&pid)
    }

    pub fn iter(&self) -> impl Iterator<Item = u16> + '_ {
        self.0.iter().copied()
    }
}

impl std::fmt::Display for UsbPids {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for (i, pid) in self.0.iter().enumerate() {
            if i > 0 {
                f.write_str("|")?;
            }
            write!(f, "0x{pid:04x}")?;
        }
        Ok(())
    }
}

impl Serialize for UsbPids {
    fn serialize<S: serde::Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        match self.0.as_slice() {
            [one] => s.serialize_u16(*one),
            many => many.serialize(s),
        }
    }
}

impl<'de> Deserialize<'de> for UsbPids {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Form {
            One(u16),
            Many(Vec<u16>),
        }
        match Form::deserialize(d)? {
            Form::One(pid) => Ok(UsbPids::one(pid)),
            Form::Many(pids) if pids.is_empty() => {
                Err(serde::de::Error::custom("usb_pid lists no product id"))
            }
            Form::Many(pids) => Ok(UsbPids(pids)),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceSpec {
    pub key: String,
    pub display_name: String,
    #[serde(default)]
    pub product_name: String,
    /// Which wire protocol drives this device, naming a backend the converter
    /// knows how to build.
    ///
    /// Declared per device rather than read off the USB vendor id, because a
    /// vendor can ship more than one protocol and a protocol can outlive the
    /// ids it started on. A device naming a protocol this build cannot drive
    /// is skipped with a warning rather than failing the run, so an inventory
    /// from a newer release still drives the panels it can.
    #[serde(default = "default_protocol")]
    pub protocol: String,
    pub usb_pid: UsbPids,
    pub parts: Vec<Part>,
    /// The panel's own keys, by the number Windows gives them. Nothing outside
    /// this entry knows a number: a page key, or anything else that reads a
    /// key, names a button of this device. Only captured keys are listed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub buttons: Vec<Button>,
    /// The buttons that swap pages, by name. Slot n is the nth key listed, so
    /// a device has as many slots as it lists keys.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub page_keys: Vec<String>,
    /// Where a board on a COM port is found, for a protocol that finds
    /// boards by USB identity rather than by asking them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub serial: Option<SerialPlace>,
    /// Where a HID device the user added is found, for a protocol that
    /// finds devices by USB identity, serial number first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hid: Option<HidPlace>,
    /// Loaded from the user's own folder rather than shipped. Set by
    /// [`DeviceInventory::load_with_user`], never read from a file: a board
    /// cannot make itself shipped, or a shipped one the user's, by saying so.
    /// Sent to the editor, which groups the user's boards apart.
    #[serde(default, skip_deserializing, skip_serializing_if = "is_false")]
    pub user: bool,
}

/// One key on a panel.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Button {
    /// The number Windows' HID parser gives it: the one SimAppPro lights and
    /// DCS binds, counting from 1.
    pub number: u16,
    /// What everything else calls it, unique within the device.
    pub name: String,
    /// What people are shown.
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub verified: bool,
}

impl DeviceSpec {
    /// Find an LED by name across every part, returning the part that owns it.
    ///
    /// Names must be unique within a device, because a profile addresses a lamp
    /// by device and name and has no way to say which part it meant. The UFC
    /// found this the hard way: the vendor calls a lamp `INST_PNL_Backlight` on
    /// both the UFC part and the HUD part, and the second was simply
    /// unreachable, with no error anywhere. `every_lamp_name_is_unique_within_its_device`
    /// keeps that from happening again.
    pub fn led(&self, name: &str) -> Option<(&Part, &Led)> {
        self.leds().find(|(_, l)| l.name == name)
    }

    /// Every LED a profile can bind, with its owning part, including the lamps
    /// that light a display.
    pub fn leds(&self) -> impl Iterator<Item = (&Part, &Led)> {
        self.parts
            .iter()
            .flat_map(|p| p.leds.iter().map(move |l| (p, l)))
    }

    /// The lamps that light a display, with their owning part.
    pub fn display_lamps(&self) -> impl Iterator<Item = (&Part, &Led)> {
        self.parts.iter().flat_map(|p| {
            p.leds
                .iter()
                .filter(|l| l.lights_display)
                .map(move |l| (p, l))
        })
    }

    /// A button by name.
    pub fn button(&self, name: &str) -> Option<&Button> {
        self.buttons.iter().find(|b| b.name == name)
    }

    /// How many page slots this device has, when it takes pages: one per
    /// page key, or one for a device with none, which shows its start page
    /// and never swaps.
    pub fn slot_count(&self) -> usize {
        self.page_keys.len().max(1)
    }

    /// The slot a button brings up, counting from 0, if it is a page key.
    pub fn slot_of_button(&self, number: u16) -> Option<usize> {
        let name = &self.buttons.iter().find(|b| b.number == number)?.name;
        self.page_keys.iter().position(|k| k == name)
    }

    /// The part carrying a named display.
    pub fn part_with_display(&self, key: &str) -> Option<&Part> {
        self.parts
            .iter()
            .find(|p| p.display.as_deref() == Some(key))
    }

    /// Every display this device carries, with its owning part.
    pub fn displays(&self) -> impl Iterator<Item = (&Part, &str)> {
        self.parts
            .iter()
            .filter_map(|p| p.display.as_deref().map(|d| (p, d)))
    }

    /// Whether `other` is this device under another name: the same lamps at
    /// the same indices, the same screens and the same keys, whatever its part
    /// ids and USB id say. Keys count because the lamps alone do not tell the
    /// PFPs apart: a PFP-3N and a PFP-7 light the same five, and their page
    /// keys could come to differ.
    ///
    /// WinWing sells one panel as several products, one per seat or position,
    /// each with its own PID so that more than one can sit on a desk. The
    /// MCDU is Captain, Co-Pilot and Observer, and the MFD is L, C and R. A
    /// profile can point one at another rather than setting both up, and this
    /// is what decides it may. Worked out from the hardware rather than listed,
    /// so a variant added to the inventory is one without anything else said.
    ///
    /// Only within one protocol: a board the user added with one backlight
    /// is shaped like a Total Controls MPD frame, and is nothing like it.
    pub fn same_hardware(&self, other: &DeviceSpec) -> bool {
        if self.protocol != other.protocol {
            return false;
        }
        let shape = |d: &DeviceSpec| {
            let parts = d
                .parts
                .iter()
                .map(|p| {
                    let leds: Vec<_> = p
                        .leds
                        .iter()
                        .map(|l| (l.index, l.name.clone(), l.max))
                        .collect();
                    (p.display.clone(), leds)
                })
                .collect::<Vec<_>>();
            let keys: Vec<_> = d
                .buttons
                .iter()
                .map(|b| (b.number, b.name.clone()))
                .collect();
            (parts, keys)
        };
        shape(self) == shape(other)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceInventory {
    pub devices: Vec<DeviceSpec>,
}

impl DeviceInventory {
    /// Read one inventory file, refusing one whose buttons contradict
    /// themselves: two keys under one name or one number, or a page key naming
    /// no button of its own device.
    pub fn load(path: &Path) -> Result<Self> {
        let inv: DeviceInventory = read_json(path)?;
        inv.check_buttons()?;
        Ok(inv)
    }

    /// Read every file in an inventory folder, one per maker, as one
    /// inventory.
    ///
    /// Files are read in name order and each keeps its own order, so the
    /// result never depends on how the folder happens to list. A key in two
    /// files is refused rather than one quietly winning, since bindings name
    /// devices by key and could not say which was meant.
    pub fn load_dir(dir: &Path) -> Result<Self> {
        let mut files = Vec::new();
        for entry in std::fs::read_dir(dir)? {
            let path = entry?.path();
            if path.extension().and_then(|e| e.to_str()) == Some("json") {
                files.push(path);
            }
        }
        files.sort();
        let mut devices: Vec<DeviceSpec> = Vec::new();
        let mut from: HashMap<String, String> = HashMap::new();
        for path in files {
            let file = path
                .file_name()
                .map(|f| f.to_string_lossy().into_owned())
                .unwrap_or_default();
            let part: DeviceInventory = read_json(&path)?;
            for d in part.devices {
                if let Some(first) = from.insert(d.key.clone(), file.clone()) {
                    return Err(Error::DeviceTwice(d.key, first, file));
                }
                devices.push(d);
            }
        }
        let inv = DeviceInventory { devices };
        inv.check_buttons()?;
        Ok(inv)
    }

    /// The shipped folder, then the user's boards from `user` after it.
    ///
    /// The shipped inventory has to load. The user's folder need not exist,
    /// and a problem with it never stops the rest: a board that will not
    /// read, or whose key a shipped device already has, is left out and
    /// named in the notes for the caller to show.
    pub fn load_with_user(shipped: &Path, user: &Path) -> Result<(Self, Vec<String>)> {
        let mut inv = DeviceInventory::load_dir(shipped)?;
        let mut notes = Vec::new();
        if !user.is_dir() {
            return Ok((inv, notes));
        }
        match DeviceInventory::load_dir(user) {
            Ok(theirs) => {
                for mut d in theirs.devices {
                    d.user = true;
                    if inv.device(&d.key).is_some() {
                        notes.push(format!(
                            "{} in {} has the key of a device this release ships, so it is left out",
                            d.display_name,
                            user.display()
                        ));
                    } else {
                        inv.devices.push(d);
                    }
                }
            }
            Err(e) => notes.push(format!(
                "the boards in {} could not be read, so none are used: {e}",
                user.display()
            )),
        }
        Ok((inv, notes))
    }

    fn check_buttons(&self) -> Result<()> {
        for d in &self.devices {
            let mut names = BTreeSet::new();
            let mut numbers = BTreeSet::new();
            for b in &d.buttons {
                if !names.insert(b.name.as_str()) {
                    return Err(Error::ButtonTwice(d.key.clone(), b.name.clone()));
                }
                if !numbers.insert(b.number) {
                    return Err(Error::ButtonTwice(
                        d.key.clone(),
                        format!("number {}", b.number),
                    ));
                }
            }
            let mut keys = BTreeSet::new();
            for k in &d.page_keys {
                if !names.contains(k.as_str()) {
                    return Err(Error::UnknownPageKey(d.key.clone(), k.clone()));
                }
                if !keys.insert(k.as_str()) {
                    return Err(Error::ButtonTwice(d.key.clone(), format!("page key {k}")));
                }
            }
        }
        Ok(())
    }

    pub fn device(&self, key: &str) -> Option<&DeviceSpec> {
        self.devices.iter().find(|d| d.key == key)
    }
}

// ----------------------------------------------------------------- profiles

/// When a binding considers its source "on".
///
/// `Scale` is the odd one out: it has no threshold, and the lamp follows the
/// source continuously. It is what backlights and dimmers use.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OnWhen {
    Equals(u32),
    NotEquals(u32),
    In(Vec<u32>),
    Gte(u32),
    Lte(u32),
    Between([u32; 2]),
    Scale(Scale),
}

/// A dimmer's travel: where on the knob the lamp is dimmest and where it is
/// fully bright, and optionally a stretch at the bottom where it is dark.
///
/// Either end can be the higher one. Most knobs brighten as they turn up, but
/// some warbird rheostats go from off straight to full and dim from there as
/// the knob keeps turning: the Mosquito's flood lights are black until 5237,
/// full there, and barely lit at 65535. That knob is
/// `{ "dimmest": 65535, "full": 5237, "dark_below": 5237 }`.
///
/// Written as the plain `[dimmest, full]` pair whenever that says it all, so
/// every scale from before this existed reads and saves exactly as it was.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Scale {
    pub dimmest: u32,
    pub full: u32,
    /// Below this the lamp is off, wherever the scale would put it.
    pub dark_below: Option<u32>,
}

impl From<[u32; 2]> for Scale {
    fn from([dimmest, full]: [u32; 2]) -> Self {
        Scale {
            dimmest,
            full,
            dark_below: None,
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct NamedScale {
    dimmest: u32,
    full: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    dark_below: Option<u32>,
}

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum ScaleRepr {
    Pair([u32; 2]),
    Named(NamedScale),
}

impl Serialize for Scale {
    fn serialize<S: serde::Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        // Named once the pair would hide something: a cut-off, or a knob that
        // dims as it turns up, which as a bare pair reads like a typo.
        if self.dark_below.is_none() && self.dimmest <= self.full {
            ScaleRepr::Pair([self.dimmest, self.full]).serialize(s)
        } else {
            ScaleRepr::Named(NamedScale {
                dimmest: self.dimmest,
                full: self.full,
                dark_below: self.dark_below,
            })
            .serialize(s)
        }
    }
}

impl<'de> Deserialize<'de> for Scale {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        Ok(match ScaleRepr::deserialize(d)? {
            ScaleRepr::Pair(pair) => pair.into(),
            ScaleRepr::Named(n) => Scale {
                dimmest: n.dimmest,
                full: n.full,
                dark_below: n.dark_below,
            },
        })
    }
}

impl Scale {
    /// The lamp value for a raw source value, in `0..=led_max`.
    fn resolve(&self, value: u32, led_max: u8) -> u8 {
        if self.dark_below.is_some_and(|d| value < d) {
            return 0;
        }
        let (lo, hi) = (self.dimmest.min(self.full), self.dimmest.max(self.full));
        if hi == lo {
            return 0;
        }
        // Distance from the dimmest end, whichever end that is.
        let from_dimmest = value.clamp(lo, hi).abs_diff(self.dimmest);
        // u64 so the multiply cannot overflow on a 0..65535 source.
        ((from_dimmest as u64 * led_max as u64) / (hi - lo) as u64) as u8
    }
}

impl OnWhen {
    /// The highest source value this condition tests or scales against.
    pub fn highest(&self) -> Option<u32> {
        match self {
            OnWhen::Equals(v) | OnWhen::NotEquals(v) | OnWhen::Gte(v) | OnWhen::Lte(v) => Some(*v),
            OnWhen::In(vs) => vs.iter().max().copied(),
            OnWhen::Between([lo, hi]) => Some((*lo).max(*hi)),
            OnWhen::Scale(s) => [s.dimmest, s.full].into_iter().chain(s.dark_below).max(),
        }
    }

    /// Resolve a raw signal value to a lamp value in `0..=led_max`.
    pub fn resolve(&self, value: u32, on: u8, off: u8, led_max: u8) -> u8 {
        let lit = match self {
            OnWhen::Equals(v) => value == *v,
            OnWhen::NotEquals(v) => value != *v,
            OnWhen::In(vs) => vs.contains(&value),
            OnWhen::Gte(v) => value >= *v,
            OnWhen::Lte(v) => value <= *v,
            OnWhen::Between([lo, hi]) => value >= *lo && value <= *hi,
            OnWhen::Scale(s) if s.dimmest == s.full => return off,
            OnWhen::Scale(s) => return s.resolve(value, led_max),
        };
        if lit {
            on.min(led_max)
        } else {
            off
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Binding {
    pub device: String,
    pub led: String,
    /// Every condition must hold for the lamp to light.
    ///
    /// An empty list is a placeholder: the user has not configured this lamp
    /// yet. That is a normal state, not an error. The editor lists every lamp on
    /// the hardware whether or not it is configured, and a half-filled profile
    /// has to load and run so it can be filled in one lamp at a time.
    #[serde(default)]
    pub conditions: Vec<Condition>,
    /// Light this lamp whenever the profile is active, reading nothing.
    ///
    /// Distinct from an empty condition list, which means "not decided yet" and
    /// drives the lamp off. Some lamps have no counterpart in the cockpit and
    /// the honest answer is that the user simply wants them lit, and on a lamp
    /// that dims this is also how a fixed brightness is set: a panel backlight
    /// held at one level rather than following the cockpit dimmer.
    ///
    /// Mutually exclusive with `conditions`. Carrying both is rejected by
    /// `validate` rather than silently resolved, because either reading of it
    /// would be a guess at what the author meant.
    #[serde(default, skip_serializing_if = "is_false")]
    pub always: bool,
    /// Alternatives, any one of which lights the lamp.
    ///
    /// Each branch is its own `conditions` list and holds only when all of them
    /// hold, so this is a list of ANDs joined by OR. Any boolean expression can
    /// be written that way, and it avoids parentheses and precedence, which are
    /// what make a general expression editor hard to use and easy to misread.
    ///
    /// The case this exists for is a multicrew aircraft, where a lamp follows
    /// whichever station is occupied:
    ///
    /// ```jsonc
    /// "any_of": [
    ///   { "conditions": [ { "source": "STATION", "on_when": { "equals": 1 } },
    ///                     { "source": "CPG_BRIGHT", "on_when": { "scale": [0, 65535] } } ] },
    ///   { "conditions": [ { "source": "STATION", "on_when": { "equals": 0 } },
    ///                     { "source": "PLT_BRIGHT", "on_when": { "scale": [0, 65535] } } ] }
    /// ]
    /// ```
    ///
    /// Mutually exclusive with `conditions` and with `always`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub any_of: Vec<Branch>,
    /// How the alternatives in `any_of` combine. See [`Pick`].
    #[serde(default, skip_serializing_if = "Pick::is_brightest")]
    pub pick: Pick,
    /// Whether the lamp's own `conditions` flash while they hold. Each
    /// alternative in `any_of` carries its own instead. See [`Blink`].
    #[serde(default, skip_serializing_if = "Blink::is_steady")]
    pub blink: Blink,
    /// The colour this lamp shows while its own `conditions` hold, or
    /// always, on a lamp that has colour. Also what any alternative in
    /// `any_of` without a colour of its own shows. Absent, the lamp's own
    /// colour from its device ([`Led::colour`]).
    ///
    /// On a lamp that mirrors another with `same_as`, the colour it shows
    /// whatever the other lamp's is: the lamp it follows may have no colour
    /// at all, such as a backlight on a panel that is not RGB-lit.
    ///
    /// Ignored on a lamp without colour.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub colour: Option<LampColour>,
    /// Mirror another lamp, by name, on this device unless
    /// [`same_as_device`](Self::same_as_device) names another.
    ///
    /// A link rather than a copy: change what the other lamp reads and this one
    /// follows. The PTO2 is the case it exists for, because its three
    /// brightness governors are usually meant to sit at one level, and copying
    /// the conditions into all three means every later change has to be made
    /// three times or they drift apart silently.
    ///
    /// This binding's own `off` still applies when the mirrored lamp resolves
    /// to zero, which is what keeps the daylight floor available: `FLAG` can
    /// follow the backlight at night and still go full bright when the console
    /// is off.
    ///
    /// Chains are not allowed, so the target must read signals of its own.
    /// That rules out cycles without any cycle detection to get wrong.
    ///
    /// Mutually exclusive with `conditions`, `any_of` and `always`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub same_as: Option<String>,
    /// The device holding the lamp `same_as` names, when it is not this one.
    ///
    /// So one panel's backlight can follow another's: an MFD bezel set to
    /// match the throttle's is one knob to change instead of two. Left out, the
    /// lamp is on this device, which is every profile written before this
    /// existed. A device that follows another is read through the one it
    /// follows, since its own rows are not in use.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub same_as_device: Option<String>,
    /// A stored signal of lamp conditions this lamp lights by. Its tests are
    /// read exactly as if they were written here, against this lamp's own
    /// `on` and `off`, so one set of conditions can drive every lamp that
    /// repeats a cockpit lamp, each as bright as it should be.
    ///
    /// The lamp can add to them, one way or the other: `conditions` of its
    /// own must also hold (AND), or `any_of` alternatives of its own light it
    /// too (OR). The A/G lamp on a throttle lights by "bomb ready" shared with
    /// the cockpit's other bomb lamps, or by master arm and rockets armed.
    /// An `any_of` of one alternative is the OR form here, not a spelling of
    /// `conditions`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signal: Option<String>,
    /// The stored signal `signal` names, attached when the profile is run
    /// with its pages. Never written.
    #[serde(skip)]
    pub stored: Option<std::sync::Arc<StoredSignal>>,
    /// `stored` with this lamp's own conditions or alternatives joined to
    /// it, worked out once when it is attached rather than on every change.
    /// None where the lamp adds nothing. Never written.
    #[serde(skip)]
    pub joined: Option<std::sync::Arc<Joined>>,
    /// Omitted means "fully on for this lamp", resolved from the LED itself.
    ///
    /// Skipped when absent, and `off` when zero, so a profile the editor saves
    /// stays as readable as one written by hand. These files are shipped and
    /// diffed, and a rewrite that added `"on": null` to every lamp would bury
    /// the one line that actually changed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub on: Option<u8>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub off: u8,
    /// Why this mapping, in the author's words. Profiles are meant to be
    /// shared, and a bare signal id does not say whether a mapping is the
    /// obvious counterpart or someone's deliberate reinterpretation of a spare
    /// lamp. The editor shows it; nothing at runtime reads it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
}

fn is_zero(v: &u8) -> bool {
    *v == 0
}

fn is_false(v: &bool) -> bool {
    !*v
}

/// The dimmest value any of these conditions asks for, or `None` if a signal
/// has not been seen yet.
///
/// `off` is deliberately zero here rather than the binding's: it is the
/// combining identity for "this condition is not met". The binding's own `off`
/// is applied once, at the end.
fn all_of<F>(conditions: &[Condition], on: u8, led_max: u8, read: &mut F) -> Option<u8>
where
    F: FnMut(&str) -> Option<u32>,
{
    // Tests before scales. A test (a seat, a power switch) is often zero and
    // ends the loop, while a scale is only zero with its knob fully off, so a
    // gated branch never reads the source behind the gate. The dimmest-value
    // rule gives the same answer in any order; only the reads change, and with
    // them whether an unseen source behind a closed gate can hold the lamp.
    let is_scale = |c: &&Condition| matches!(c.on_when, OnWhen::Scale(_));
    let tests = conditions.iter().filter(|c| !is_scale(c));
    let mut value = u8::MAX;
    for condition in tests.chain(conditions.iter().filter(is_scale)) {
        let raw = read(condition.source.as_str())?;
        value = value.min(condition.on_when.resolve(raw, on, 0, led_max));
        if value == 0 {
            break;
        }
    }
    Some(value)
}

/// Why a condition or display field cannot be trusted with the installed
/// DCS-BIOS.
///
/// Either way the source is not what the profile was written for, and a lamp
/// reading it could light when nobody meant it to. So the chain it belongs to
/// is turned off rather than run on a guess.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Unsound {
    /// The catalogue has no signal by that name.
    Missing,
    /// The condition tests or scales against `value`, above the signal's
    /// highest, `max`.
    AboveRange { value: u32, max: u32 },
}

/// Where in a profile a flagged source sits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "at", rename_all = "snake_case")]
pub enum Place {
    /// `bindings[binding].conditions[index]`: the whole lamp is off.
    Condition { binding: usize, index: usize },
    /// `bindings[binding].any_of[branch].conditions[index]`: that alternative
    /// is dropped, and the others still work.
    Branch {
        binding: usize,
        branch: usize,
        index: usize,
    },
    /// `readouts[readout]`, through its text, format or colours: the field is
    /// left blank.
    Field { readout: usize },
    /// `bindings[binding]`, through the stored signal it lights by: as for
    /// the lamp's own conditions, the chain holding the source is off.
    Signal { binding: usize },
}

/// One condition or display field that reads something the installed
/// DCS-BIOS does not give it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Flag {
    pub device: String,
    /// The lamp, or for a display field, its display and cells.
    pub target: String,
    pub place: Place,
    pub source: String,
    pub why: Unsound,
}

/// Whether one condition can be trusted. Unfinished conditions, with no
/// signal chosen, are `problems` to finish rather than flags.
fn unsound(module: &Module, c: &Condition) -> Option<Unsound> {
    if c.source.is_empty() {
        return None;
    }
    let Some(signal) = module.signal(&c.source) else {
        return Some(Unsound::Missing);
    };
    let output = signal.primary()?;
    if output.r#type != "integer" {
        return None;
    }
    let max = output.max_value?;
    let value = c.on_when.highest()?;
    (value > max).then_some(Unsound::AboveRange { value, max })
}

/// How much room a field's content needs, against how much it has.
///
/// A run of cells is a fixed width and nothing on the panel says when content
/// ran past it: the write goes out looking healthy and the tail is simply not
/// there, cut from whichever end the alignment anchors away from. So this is
/// worked out ahead of a single frame arriving, and the editor says how many
/// characters will be lost rather than warning that some might be.
///
/// It is a warning and never a refusal. Getting the length right is the user's
/// to judge: they know which readings their aircraft actually shows, and a
/// range wide enough to overflow in theory may never do it in the air.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Width {
    /// The most cells this content can ever need.
    pub widest: usize,
    /// How many cells it has.
    pub cells: usize,
    /// A piece reads a string DCS-BIOS gives no length for, so nothing
    /// bounds how wide it gets and `widest` is a floor rather than a maximum.
    pub unbounded: bool,
}

impl Width {
    /// Whether the content is known to run past its cells.
    pub fn overflows(&self) -> bool {
        self.widest > self.cells
    }

    /// How many characters would be dropped, where that is known.
    pub fn dropped(&self) -> usize {
        self.widest.saturating_sub(self.cells)
    }

    /// Cells the content cannot fill, where every piece is bounded.
    pub fn spare(&self) -> usize {
        self.cells.saturating_sub(self.widest)
    }
}

impl Readout {
    /// What this field needs against what it has.
    ///
    /// A string signal is bounded by the `max_length` DCS-BIOS declares for
    /// it, and a number by the range the user converted it to, or by its own
    /// maximum when it is shown as sent. A string with no declared length is
    /// the one thing nothing bounds, and it is reported rather than guessed at.
    pub fn width(&self, module: &Module) -> Width {
        let cells = self.cells.len();
        if self.divider {
            return Width {
                widest: cells,
                cells,
                unbounded: false,
            };
        }
        // A run of one cell takes its whole value as a single glyph, however
        // many characters that is. That is not a shortcut: a two character
        // field really does occupy one cell on this hardware, the comm windows
        // carry `width: 2` and a Hornet scratchpad mark arrives as `" G"`.
        // `compose` hands the value over whole and `fit` joins rather than
        // crops, so nothing can be cut off the end of one cell and there is
        // nothing here to measure. Counted by character instead, every one of
        // these read as a field about to lose its last character.
        if cells == 1 {
            return Width {
                widest: 1,
                cells,
                unbounded: false,
            };
        }
        // A switch draws one case at a time, so the field is as wide as its
        // widest case, never the cases added up.
        if self.has_switch() {
            return self.variants().iter().map(|v| v.width(module)).fold(
                Width {
                    widest: 0,
                    cells,
                    unbounded: false,
                },
                |a, b| Width {
                    widest: a.widest.max(b.widest),
                    cells,
                    unbounded: a.unbounded || b.unbounded,
                },
            );
        }
        let mut widest = 0;
        let mut unbounded = false;
        for span in &self.content {
            if span.is_stored() {
                // A box is the whole answer, as for any piece. Otherwise the
                // signal's own width, or the longest word that draws in its
                // place, whichever is wider.
                if span.width > 0 {
                    widest += span.width;
                    continue;
                }
                let longest_alias = span
                    .value_aliases
                    .values()
                    .filter(|a| !a.reading)
                    .map(|a| a.text.chars().count())
                    .max()
                    .unwrap_or(0);
                match span.stored.as_ref().map(|s| s.widest(module)) {
                    Some(Some(n)) => widest += n.max(longest_alias),
                    Some(None) => unbounded = true,
                    // A signal the page file lacks draws nothing, and is
                    // refused as its own problem.
                    None => {}
                }
                continue;
            }
            if !span.is_signal() {
                widest += span.text.chars().count();
                continue;
            }
            let Some(output) = module.signal(&span.source).and_then(|s| s.primary()) else {
                // A source this DCS-BIOS does not have draws nothing at all,
                // and is already flagged as its own problem.
                continue;
            };
            let number_max = (output.r#type != "string").then(|| output.number_max());
            let max_length = output.max_length.map(usize::from);
            match span.widest(max_length, number_max) {
                Some(n) => widest += n,
                None => unbounded = true,
            }
        }
        Width {
            widest,
            cells,
            unbounded,
        }
    }
}

/// Every source a display field reads that this module lacks.
fn missing_in_field<'a>(module: &Module, r: &'a Readout) -> Vec<&'a str> {
    r.sources()
        .into_iter()
        .filter(|s| !s.is_empty() && module.signal(s).is_none())
        .collect()
}

/// How a lamp's alternatives combine into one value.
///
/// A general rule, not a per-aircraft one: it says nothing about what the
/// signals are, only how their branches are chosen between.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Pick {
    /// The brightest branch wins. Boolean OR for on/off tests, and for a
    /// branch gated behind a seat test, the live seat supplies the value.
    #[default]
    Brightest,
    /// The branch whose signals last changed value wins, falling back to the
    /// brightest until one has.
    ///
    /// The case it exists for is a two-seat aircraft with a lighting knob per
    /// seat and no signal saying which seat the player is in. Taking the
    /// brightest would mean turning both knobs down to dim, and taking the
    /// dimmest both up to brighten. The knob last turned is the one in the
    /// player's hand; in multiplayer the other crew member can take it back by
    /// turning theirs.
    Latest,
}

impl Pick {
    fn is_brightest(&self) -> bool {
        *self == Pick::Brightest
    }
}

/// How a block of conditions shows while it holds: steady, or flashing at
/// one of two rates.
///
/// For a lamp DCS does not flash itself. Where the module's own argument
/// oscillates, following it already flashes the lamp, and a blink on top
/// beats against it. See docs/CONFIG.md "Blink".
///
/// Set per block, the lamp's own conditions or each alternative, so one lamp
/// can be steady for one reason and flash for another. While a steady
/// alternative and a flashing one both hold, the steady one wins, because
/// the brightest alternative does and a flash is dark half the time.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Blink {
    #[default]
    Steady,
    /// Twice a second.
    Slow,
    /// Three times a second.
    Fast,
}

impl Blink {
    /// Flashes a second at each rate, each lit for exactly half its time and
    /// dark for the other half, so the flash looks even from start to end.
    pub const SLOW_PER_SECOND: u128 = 2;
    pub const FAST_PER_SECOND: u128 = 3;

    pub fn is_steady(&self) -> bool {
        *self == Blink::Steady
    }

    /// Whether a block flashing this way is in its lit half at `beat`.
    pub fn lit(self, beat: Beat) -> bool {
        match self {
            Blink::Steady => true,
            Blink::Slow => beat.slow,
            Blink::Fast => beat.fast,
        }
    }
}

/// Where both flash rates are in their cycle: whether each is in its lit
/// half. One clock for every lamp, so two lamps flashing at one rate flash
/// together, as a cockpit lamp and its repeater on another panel should.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Beat {
    pub slow: bool,
    pub fast: bool,
}

impl Beat {
    /// Both rates lit. How a flashing lamp is read where no clock runs, by a
    /// check asking whether it lights at all.
    pub const LIT: Beat = Beat {
        slow: true,
        fast: true,
    };

    /// The beat `elapsed` after the clock started.
    pub fn at(elapsed: std::time::Duration) -> Beat {
        let ns = elapsed.as_nanos();
        Beat {
            slow: half(ns, Blink::SLOW_PER_SECOND) % 2 == 0,
            fast: half(ns, Blink::FAST_PER_SECOND) % 2 == 0,
        }
    }

    /// How long after `elapsed` either rate next turns lit or dark. Worked
    /// from the clock's start rather than added up turn by turn, so a third
    /// of a second never drifts.
    pub fn next_turn(elapsed: std::time::Duration) -> std::time::Duration {
        let ns = elapsed.as_nanos();
        let turn = |per_second: u128| {
            let next = half(ns, per_second) + 1;
            (next * 1_000_000_000).div_ceil(2 * per_second)
        };
        let at = turn(Blink::SLOW_PER_SECOND).min(turn(Blink::FAST_PER_SECOND));
        std::time::Duration::from_nanos((at - ns) as u64)
    }
}

/// Which half flash, lit or dark, `ns` falls in at `per_second` flashes.
fn half(ns: u128, per_second: u128) -> u128 {
    ns * 2 * per_second / 1_000_000_000
}

/// One alternative within `any_of`: conditions that must all hold together.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Branch {
    #[serde(default)]
    pub conditions: Vec<Condition>,
    /// Whether this alternative flashes while it holds.
    #[serde(default, skip_serializing_if = "Blink::is_steady")]
    pub blink: Blink,
    /// The colour the lamp shows while this alternative is the one lighting
    /// it. Absent, the lamp row's [`colour`](Binding::colour).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub colour: Option<LampColour>,
}

/// One signal and the test applied to it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Condition {
    pub source: String,
    pub on_when: OnWhen,
}

/// A stored signal of lamp conditions with a lamp's own joined to it: what
/// the lamp lights by, in the form a lamp's own logic takes.
#[derive(Debug, Clone)]
pub struct Joined {
    pub conditions: Vec<Condition>,
    pub any_of: Vec<Branch>,
    pub pick: Pick,
    pub blink: Blink,
}

impl Joined {
    /// `signal`'s blocks with `lamp`'s added. Its own alternatives sit beside
    /// the signal's, picked between the lamp's way. Its own conditions go
    /// into every block of the signal's, since a AND (b OR c) is
    /// (a AND b) OR (a AND c), and a flash of its own overrides the signal's
    /// there. A signal left with nothing to test, as `runnable` leaves one
    /// reading what this DCS-BIOS lacks, joins as nothing: added conditions
    /// alone do not light the lamp.
    fn of(signal: &StoredSignal, lamp: &Binding) -> Joined {
        let mut blocks: Vec<Branch> = if !signal.any_of.is_empty() {
            signal.any_of.clone()
        } else if !signal.conditions.is_empty() {
            vec![Branch {
                conditions: signal.conditions.clone(),
                blink: signal.blink,
                colour: None,
            }]
        } else {
            Vec::new()
        };
        if !lamp.any_of.is_empty() {
            blocks.extend(lamp.any_of.iter().cloned());
            return Joined {
                conditions: Vec::new(),
                any_of: blocks,
                pick: lamp.pick,
                blink: Blink::Steady,
            };
        }
        for block in &mut blocks {
            block.conditions.extend(lamp.conditions.iter().cloned());
            if !lamp.blink.is_steady() {
                block.blink = lamp.blink;
            }
        }
        if signal.any_of.is_empty() {
            let block = blocks.pop().unwrap_or_default();
            return Joined {
                conditions: block.conditions,
                any_of: Vec::new(),
                pick: Pick::Brightest,
                blink: block.blink,
            };
        }
        Joined {
            conditions: Vec::new(),
            any_of: blocks,
            pick: signal.pick,
            blink: Blink::Steady,
        }
    }
}

impl Binding {
    /// The row a lamp starts with when a profile first meets it, in a stub or
    /// in the merge that brings an old profile up to the hardware.
    ///
    /// Unassigned, except where unassigned means dark in a way the user cannot
    /// trace. A gate at 0 hides every lamp beneath it, and a screen's lamp at 0
    /// hides a correctly drawn page, so both start held at full. A gate also
    /// carries its daylight floor, so switching it to follow a cockpit dimmer
    /// later does not blank the panel by day.
    pub fn fresh(device: &str, led: &Led) -> Self {
        let gate = !led.governs.is_empty();
        let held = gate || led.lights_display;
        let note = if gate {
            "Held at full, because at 0 it hides the lamps beneath it. To follow a cockpit dimmer instead, keep the value at zero at full, since a dark cockpit means daylight."
        } else if led.lights_display {
            "Held at full, because at 0 the screen shows nothing. It lights only while this profile puts fields on the screen, whatever it is bound to, so a screen with nothing on it stays black."
        } else {
            ""
        };
        Binding {
            device: device.to_string(),
            led: led.name.clone(),
            conditions: Vec::new(),
            always: held,
            any_of: Vec::new(),
            pick: Pick::default(),
            blink: Blink::Steady,
            same_as: None,
            same_as_device: None,
            signal: None,
            stored: None,
            joined: None,
            colour: None,
            on: None,
            off: if held { led.max_value() } else { 0 },
            note: note.to_string(),
        }
    }

    /// A row that names a lamp but drives nothing.
    ///
    /// An always-on lamp is configured, not undecided, so it is not a
    /// placeholder even though it reads no signals.
    pub fn is_placeholder(&self) -> bool {
        self.conditions.is_empty()
            && self.any_of.is_empty()
            && !self.always
            && self.same_as.is_none()
            && self.signal.is_none()
    }

    /// The conditions, alternatives and pick this lamp lights by: a stored
    /// signal's where it names one, joined to the lamp's own where it adds
    /// any, and its own otherwise. Everything that reads or resolves a lamp
    /// asks this, so a signal is followed everywhere a lamp's own conditions
    /// would be.
    ///
    /// Nothing while a signal it names is not attached: its own conditions
    /// alone could light it where the signal's would not.
    pub fn logic(&self) -> (&[Condition], &[Branch], Pick) {
        match (&self.signal, &self.joined, &self.stored) {
            (None, ..) => (&self.conditions, &self.any_of, self.pick),
            (Some(_), Some(j), _) => (&j.conditions, &j.any_of, j.pick),
            (Some(_), None, Some(s)) => (&s.conditions, &s.any_of, s.pick),
            (Some(_), None, None) => (&[], &[], Pick::Brightest),
        }
    }

    /// How the conditions [`logic`](Self::logic) gives flash, where there
    /// are no alternatives: a stored signal's way where it names one.
    fn own_blink(&self) -> Blink {
        match (&self.signal, &self.joined, &self.stored) {
            (Some(_), Some(j), _) => j.blink,
            (Some(_), None, Some(s)) => s.blink,
            _ => self.blink,
        }
    }

    /// Whether this lamp adds conditions or alternatives of its own to the
    /// stored signal it lights by.
    fn adds_to_signal(&self) -> bool {
        self.signal.is_some() && !(self.conditions.is_empty() && self.any_of.is_empty())
    }

    /// Work out [`joined`](Self::joined) from what is attached. Called
    /// wherever `stored` is set.
    pub fn join_signal(&mut self) {
        self.joined = match &self.stored {
            Some(s) if self.adds_to_signal() => Some(std::sync::Arc::new(Joined::of(s, self))),
            _ => None,
        };
    }

    /// Whether any block this lamp lights by flashes, so its value can change
    /// with no signal moving and has to be worked out again on the beat.
    pub fn blinks(&self) -> bool {
        if self.always {
            return false;
        }
        let (conditions, any_of, _) = self.logic();
        if any_of.is_empty() {
            !conditions.is_empty() && !self.own_blink().is_steady()
        } else {
            any_of.iter().any(|b| !b.blink.is_steady())
        }
    }

    /// Every signal this binding reads, across all forms.
    ///
    /// The engine indexes a binding under each address it reads so it can be
    /// re-evaluated when one moves. Having one place that answers "what does
    /// this read" keeps that index correct as new forms are added: when
    /// `any_of` arrived, the index needed no knowledge of it.
    pub fn sources(&self) -> impl Iterator<Item = &str> {
        let (conditions, any_of, _) = self.logic();
        // Until its signal is attached a lamp lights by nothing, but what it
        // adds of its own is still what it reads.
        let (own, own_any): (&[Condition], &[Branch]) =
            if self.adds_to_signal() && self.joined.is_none() {
                (&self.conditions, &self.any_of)
            } else {
                (&[], &[])
            };
        conditions
            .iter()
            .chain(any_of.iter().flat_map(|b| b.conditions.iter()))
            .chain(own)
            .chain(own_any.iter().flat_map(|b| b.conditions.iter()))
            .map(|c| c.source.as_str())
    }

    /// Resolve every condition against current signal values and combine them.
    ///
    /// `read` returns the raw value of a signal, or `None` if it has not been
    /// seen yet. An unseen signal makes the whole binding unresolved rather than
    /// false, so lamps hold their swept value instead of flickering while the
    /// post-load flood arrives.
    ///
    /// Conditions are combined by taking the **dimmest** value any of them asks
    /// for. That single rule gives boolean AND for on/off tests, since each
    /// resolves to either `on` or zero, and it also lets a continuous source be
    /// gated: a scaled backlight behind a power switch yields the scaled value
    /// while the switch is on and zero while it is off.
    pub fn resolve<F>(&self, led: &Led, read: F) -> Option<u8>
    where
        F: FnMut(&str) -> Option<u32>,
    {
        self.resolve_with_moves(led, read, |_| None)
    }

    /// [`Binding::resolve`], told when each signal last changed value.
    ///
    /// `moved` answers with any number that grows with time, or `None` for a
    /// signal that has not changed since it was first seen. Only
    /// [`Pick::Latest`] asks it anything.
    pub fn resolve_with_moves<F, M>(&self, led: &Led, read: F, moved: M) -> Option<u8>
    where
        F: FnMut(&str) -> Option<u32>,
        M: FnMut(&str) -> Option<u64>,
    {
        self.resolve_at(led, read, moved, Beat::LIT)
    }

    /// [`Binding::resolve_with_moves`] at one point in the flash cycle. A
    /// flashing block in its dark half counts as not holding, so the lamp
    /// falls to its `off`, or to another alternative that does hold.
    pub fn resolve_at<F, M>(&self, led: &Led, read: F, moved: M, beat: Beat) -> Option<u8>
    where
        F: FnMut(&str) -> Option<u32>,
        M: FnMut(&str) -> Option<u64>,
    {
        self.resolve_lit_at(led, read, moved, beat).map(|l| l.value)
    }

    /// [`Binding::resolve_at`], with the colour of the block that lights
    /// the lamp. See [`Lit`].
    pub fn resolve_lit_at<F, M>(
        &self,
        led: &Led,
        mut read: F,
        mut moved: M,
        beat: Beat,
    ) -> Option<Lit>
    where
        F: FnMut(&str) -> Option<u32>,
        M: FnMut(&str) -> Option<u64>,
    {
        let on = self.on.unwrap_or_else(|| led.on_value());
        let led_max = led.max_value();
        let (conditions, any_of, pick) = self.logic();
        let lit = |value: u8, colour: Option<LampColour>| Lit::new(value, colour.or(self.colour));

        // Reads nothing, so it resolves the same on the module-load sweep as it
        // would at any other moment, and no later write ever revisits it.
        if self.always {
            return Some(lit(on.min(led_max), None));
        }
        // Alternatives take the **brightest** branch, the exact dual of the
        // dimmest-condition rule within a branch. For on/off tests that is
        // boolean OR, and for a continuous source it means the branch that is
        // actually live supplies the value while the gated ones sit at zero.
        //
        // With `Pick::Latest` the branch whose signals changed most recently
        // supplies the value instead, dark or not: the knob just turned down is
        // the one the player means. A branch's time is the latest of any
        // signal it reads.
        //
        // The colour is the colour of the branch that supplies the value. Only
        // a brighter branch takes over, so between two equally bright the
        // first listed wins, and list order is priority: a fault colour
        // listed first shows over a normal one.
        if !any_of.is_empty() {
            let mut best = (0u8, None);
            let mut latest: Option<(u64, (u8, Option<LampColour>))> = None;
            for branch in any_of {
                if branch.conditions.is_empty() {
                    continue;
                }
                let value = all_of(&branch.conditions, on, led_max, &mut read)?;
                let value = if branch.blink.lit(beat) { value } else { 0 };
                if value > best.0 {
                    best = (value, branch.colour);
                }
                if pick == Pick::Latest {
                    let at = branch
                        .conditions
                        .iter()
                        .filter_map(|c| moved(&c.source))
                        .max();
                    if let Some(at) = at {
                        if latest.is_none_or(|(t, _)| at > t) {
                            latest = Some((at, (value, branch.colour)));
                        }
                    }
                }
            }
            let (value, colour) = latest.map_or(best, |(_, v)| v);
            return Some(if value == 0 {
                lit(self.off, None)
            } else {
                lit(value, colour)
            });
        }

        if conditions.is_empty() {
            return None;
        }
        let value = all_of(conditions, on, led_max, &mut read)?;
        let value = if self.own_blink().lit(beat) { value } else { 0 };
        Some(lit(if value == 0 { self.off } else { value }, None))
    }
}

/// What a lamp resolves to: how bright, and in which colour.
///
/// The colour is the one the lighting block names, else the lamp row's,
/// else `None`, which is the lamp's own colour from its device. Dark has no
/// colour, so a lamp that goes dark in one colour and dark in another is
/// one state, not a change to write.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Lit {
    pub value: u8,
    pub colour: Option<LampColour>,
}

impl Lit {
    pub fn new(value: u8, colour: Option<LampColour>) -> Lit {
        Lit {
            value,
            colour: if value == 0 { None } else { colour },
        }
    }

    pub const DARK: Lit = Lit {
        value: 0,
        colour: None,
    };
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Profile {
    #[serde(default = "default_schema")]
    pub schema_version: u32,
    pub name: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub profile_version: String,
    /// Runtime aircraft names this profile serves.
    pub aircraft: Vec<String>,
    /// Catalogue key the signal ids resolve against.
    pub module: String,
    /// The text grid font to upload, for an aircraft whose own CDU is not one
    /// DCS-BIOS exports.
    ///
    /// An aircraft with a CDU of its own has a font drawn to match what the
    /// module sends for it, named in the display's `native_fonts`, and that
    /// font is the aircraft's rather than the user's: the choice would only be
    /// a way to get it wrong. This is for every other aircraft, where the
    /// screen holds whatever the user decided to put there and nothing has an
    /// opinion about which glyphs it should be drawn with.
    ///
    /// Named by font file, relative to the display, so it means the same thing
    /// as a `native_fonts` value. Ignored for an aircraft that has a native
    /// font, which keeps its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font: Option<String>,
    /// What the throttle's and the stick's grip motors play in this aircraft.
    /// Absent is the fixed-wing default on both. See docs/HAPTICS.md,
    /// "Profiles".
    #[serde(default, skip_serializing_if = "Haptics::is_default")]
    pub haptics: Haptics,
    #[serde(default)]
    pub bindings: Vec<Binding>,
    /// Fields of a segment display, and what feeds each of them.
    ///
    /// Separate from `bindings` because a lamp and a display field have nothing
    /// in common beyond both being output: one resolves to a brightness through
    /// conditions, the other to characters through a glyph table.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub readouts: Vec<Readout>,
    /// Devices this aircraft should not drive at all.
    ///
    /// Not the same as binding nothing. An unbound device is still swept, so
    /// its lamps go dark and its glass goes blank, which is what you want for a
    /// panel you can see. A disabled device is never written to, which is what
    /// you want for one you cannot.
    ///
    /// The case this exists for is physical. A WinWing ICP and UFC share a
    /// swing arm: whichever is in use covers the other. Flying the Hornet with
    /// the ICP swung away, there is nothing to be gained by driving the ICP,
    /// and its panel lighting is better left as the user set it than forced to
    /// zero by a sweep.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub disabled_devices: Vec<String>,
    /// Devices that take another device's setup instead of holding their own,
    /// keyed by the one that follows.
    ///
    /// For variants of one panel, which WinWing sells under a name per seat:
    /// an MCDU set up as Captain can drive the Co-Pilot and Observer units
    /// too, rather than every lamp and field being written three times and
    /// kept in step by hand. Only between the same hardware, see
    /// [`DeviceSpec::same_hardware`], and one step deep: a device that follows
    /// cannot be followed, so there is always exactly one place to edit.
    ///
    /// The follower's own rows are kept and ignored while it follows, the way
    /// a disabled device's are, so stopping gives back what was there.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub follows: BTreeMap<String, String>,
    /// Page slots for each device with a screen, keyed by device.
    ///
    /// Everything on a screen comes from a page in the library, and a device
    /// with no entry here shows nothing on it. Resolved into ordinary fields
    /// by [`with_pages`](Self::with_pages) when the engine takes the profile.
    /// See docs/CONFIG.md "Pages".
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub screens: BTreeMap<String, PageSlots>,
    /// Every device's slots resolved, and which one shows, once the profile
    /// runs. Filled by [`with_pages`](Self::with_pages), never written.
    #[serde(skip)]
    pub page_runs: BTreeMap<String, PageRun>,
}

/// The haptic profiles an aircraft profile plays: one choice for the throttle's
/// grips and one for the stick's.
///
/// The throttle's is written as the object's own fields and the stick's as
/// `stick` beside them, only where it differs. A profile from before there
/// were two choices therefore still plays its one on every grip, and an older
/// converter reading a newer profile plays the throttle's on every grip.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Haptics {
    #[serde(flatten)]
    throttle: HapticChoice,
    /// `None` is the same as the throttle. Private, so nothing outside reads
    /// it without that rule: see [`Haptics::choice`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    stick: Option<HapticChoice>,
    /// The aircraft's gear does not retract, so gear buffet would play all
    /// flight: it is left out of whatever profile is chosen. A fact about the
    /// aircraft that the shipped profile states, not a choice, so an update
    /// brings it whatever the user chose.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub fixed_gear: bool,
}

/// What one kind of grip plays.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HapticChoice {
    #[serde(default)]
    pub profile: HapticProfile,
    /// The file a `custom` choice plays: any path, usually a profile made or
    /// downloaded in SimAppPro.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    /// The profile saved in the editor that a `custom` choice plays, by its
    /// id, in place of `file`. A key rather than another `profile`, so a
    /// converter that does not know it plays fixed wing instead of refusing
    /// the aircraft.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user: Option<String>,
}

impl HapticChoice {
    /// The file this plays, with the shipped profiles in `shipped` and the
    /// user's in `user`. `None` for off, and for a custom choice that names
    /// nothing usable.
    pub fn path(&self, shipped: &Path, user: &Path) -> Option<PathBuf> {
        match (self.profile.shipped_file(), self.profile) {
            (Some(file), _) => Some(shipped.join(file)),
            (None, HapticProfile::Custom) => match (&self.user, &self.file) {
                // An id is a file's name and never a way out of the folder:
                // a shared profile can say anything here.
                (Some(id), _) => {
                    let plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
                    (!id.is_empty() && id.chars().all(plain))
                        .then(|| user.join(format!("{id}.json")))
                }
                (None, file) => file.as_deref().map(PathBuf::from),
            },
            (None, _) => None,
        }
    }
}

impl Haptics {
    pub fn is_default(&self) -> bool {
        !self.fixed_gear
            && GripKind::ALL
                .into_iter()
                .all(|g| *self.choice(g) == HapticChoice::default())
    }

    /// What the grips of this kind play.
    pub fn choice(&self, grip: GripKind) -> &HapticChoice {
        match grip {
            GripKind::Throttle => &self.throttle,
            GripKind::Stick => self.stick.as_ref().unwrap_or(&self.throttle),
        }
    }

    /// Change what one kind of grip plays, leaving the other as it is.
    pub fn set(&mut self, grip: GripKind, choice: HapticChoice) {
        let (throttle, stick) = match grip {
            GripKind::Throttle => (choice, self.choice(GripKind::Stick).clone()),
            GripKind::Stick => (self.throttle.clone(), choice),
        };
        self.stick = (stick != throttle).then_some(stick);
        self.throttle = throttle;
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum HapticProfile {
    /// The shipped default for aircraft with wings.
    #[default]
    FixedWing,
    /// The shipped default for helicopters: fixed wing without gear buffet,
    /// which fixed wheels would set off all flight.
    Rotary,
    /// Rotary with gear buffet, the shipped default for helicopters whose gear
    /// retracts.
    RotaryGearBuffet,
    /// The motors are sent nothing.
    Off,
    /// The file in [`HapticChoice::file`].
    Custom,
}

impl HapticProfile {
    /// The shipped file for a default, in `data/haptics`. `None` for off and
    /// custom, which name none.
    pub fn shipped_file(self) -> Option<&'static str> {
        match self {
            HapticProfile::FixedWing => Some("fixed-wing.json"),
            HapticProfile::Rotary => Some("rotary.json"),
            HapticProfile::RotaryGearBuffet => Some("rotary-gear-buffet.json"),
            HapticProfile::Off | HapticProfile::Custom => None,
        }
    }
}

/// A file that does not say is from before the version was written down,
/// which is older than pages.
fn default_schema() -> u32 {
    1
}

impl Profile {
    pub fn load(path: &Path) -> Result<Self> {
        read_json(path)
    }

    /// Whether this profile drives a device at all.
    ///
    /// A disabled device keeps whatever someone else last wrote to it, because
    /// panel state latches on this hardware. That is the point: it is hidden,
    /// and leaving its backlight where the user set it beats zeroing it. What
    /// the engine itself lit there for an earlier aircraft is taken back.
    pub fn drives(&self, device: &str) -> bool {
        !self.disabled_devices.iter().any(|d| d == device)
    }

    /// This profile with nothing left that names any of `devices`: their
    /// lamps and fields, their screens, their place in `follows` and in the
    /// disabled list. A lamp elsewhere that mirrors one of theirs is left
    /// unconfigured, a placeholder, rather than pointing at nothing.
    ///
    /// For sharing: boards a user added are theirs alone, so a profile goes
    /// to someone else without them.
    pub fn without_devices(&self, devices: &BTreeSet<String>) -> Profile {
        let gone = |d: &str| devices.contains(d);
        let mut p = self.clone();
        p.bindings.retain(|b| !gone(&b.device));
        for b in &mut p.bindings {
            if b.same_as.is_some() && b.same_as_device.as_deref().is_some_and(gone) {
                b.same_as = None;
                b.same_as_device = None;
            }
        }
        p.readouts.retain(|r| !gone(&r.device));
        p.disabled_devices.retain(|d| !gone(d));
        p.follows
            .retain(|follower, source| !gone(follower) && !gone(source));
        p.screens.retain(|d, _| !gone(d));
        p
    }

    /// Whether anything in this profile names one of `devices`: exactly what
    /// [`without_devices`](Self::without_devices) would take out or change.
    pub fn names_any(&self, devices: &BTreeSet<String>) -> bool {
        let gone = |d: &str| devices.contains(d);
        self.bindings.iter().any(|b| {
            gone(&b.device)
                || (b.same_as.is_some() && b.same_as_device.as_deref().is_some_and(gone))
        }) || self.readouts.iter().any(|r| gone(&r.device))
            || self.disabled_devices.iter().any(|d| gone(d))
            || self.follows.iter().any(|(f, s)| gone(f) || gone(s))
            || self.screens.keys().any(|d| gone(d))
    }

    /// Whether a device's page keys are worth reading as this profile runs:
    /// it is driven and has a page to swap to. A panel whose lamps are in use
    /// but whose screen has one slot or none is left unread.
    pub fn reads_page_keys(&self, device: &str) -> bool {
        self.drives(device) && self.page_runs.get(device).is_some_and(PageRun::swaps)
    }

    /// This profile as it runs: every device that follows another given a
    /// copy of that device's lamps and fields in place of its own.
    ///
    /// Done once, when the engine takes the profile, so nothing downstream has
    /// a second kind of device to know about. Each follower is still driven,
    /// disabled or not, under its own name, so disabling the one it follows
    /// leaves it running.
    pub fn with_followers(&self) -> Profile {
        let mut p = self.clone();
        if self.follows.is_empty() {
            return p;
        }
        p.bindings.retain(|b| !self.follows.contains_key(&b.device));
        p.readouts.retain(|r| !self.follows.contains_key(&r.device));
        p.page_runs.retain(|d, _| !self.follows.contains_key(d));
        for (follower, source) in &self.follows {
            // A chain is refused by `problems`. Should one be loaded anyway,
            // copying from a follower would copy the rows just set aside.
            if self.follows.contains_key(source) {
                continue;
            }
            p.bindings.extend(
                self.bindings
                    .iter()
                    .filter(|b| &b.device == source)
                    .map(|b| {
                        let mut b = b.clone();
                        b.device = follower.clone();
                        b
                    }),
            );
            p.readouts.extend(
                self.readouts
                    .iter()
                    .filter(|r| &r.device == source)
                    .map(|r| {
                        let mut r = r.clone();
                        r.device = follower.clone();
                        r
                    }),
            );
            // The leader's slots, under the follower's name. Which one shows
            // is the follower's own from here: its keys swap only its screen.
            if let Some(run) = self.page_runs.get(source) {
                let mut run = run.clone();
                for slot in &mut run.slots {
                    if let SlotRun::Page { fields, .. } = slot {
                        for f in fields {
                            f.device = follower.clone();
                        }
                    }
                }
                p.page_runs.insert(follower.clone(), run);
            }
        }
        p
    }

    /// A profile with one unassigned row per LED on every device given.
    ///
    /// This is what gets written when the user flies an aircraft nothing is
    /// configured for. Every lamp appears, none of them drive anything, and the
    /// user fills them in over time. Starting from a complete list of their
    /// hardware beats starting from an empty file, because the question the
    /// editor asks is "what should this lamp do", not "which lamps exist".
    ///
    /// The exceptions are the lamps that are dark in a way the user cannot
    /// trace when left unassigned: gates and screens, see [`Binding::fresh`].
    /// The user's own boards get no rows: theirs live in their own folder.
    pub fn stub(name: &str, aircraft: &str, module: &str, devices: &DeviceInventory) -> Self {
        let bindings = devices
            .devices
            .iter()
            .filter(|d| !d.user)
            .flat_map(|d| d.leds().map(|(_, led)| Binding::fresh(&d.key, led)))
            .collect();

        Profile {
            schema_version: SCHEMA_VERSION,
            name: name.to_string(),
            author: String::new(),
            profile_version: "0.1.0".to_string(),
            aircraft: vec![aircraft.to_string()],
            module: module.to_string(),
            font: None,
            // Fixed wing, which a stub cannot know is wrong; the user picks.
            haptics: Haptics::default(),
            bindings,
            // A stub lists hardware, and a display field is not hardware: it is
            // a decision about what to show. The editor shows a row for every
            // region of every screen regardless, the way it shows every lamp,
            // so an empty field needs no record here to be offered.
            readouts: Vec::new(),
            disabled_devices: Vec::new(),
            follows: BTreeMap::new(),
            // Every slot empty, which needs no entry: the editor offers every
            // slot on every text grid regardless.
            screens: BTreeMap::new(),
            page_runs: BTreeMap::new(),
        }
    }

    /// Write the profile, replacing any existing file in one step.
    ///
    /// Written to a temporary file and renamed rather than written in place,
    /// because the running daemon watches this directory and a plain write is
    /// visible while it is still half finished. A reader would see truncated
    /// JSON, and the profile would appear to vanish for as long as it took to
    /// finish writing.
    ///
    /// CRLF, because these are Windows files that people open and read. A
    /// profile is meant to be looked at and hand edited, and `to_string_pretty`
    /// writes LF, which leaves the file as one long line in anything that still
    /// wants the pair. The shipped defaults are CRLF and end without a trailing
    /// newline, so a save gives back the same bytes the profile arrived as
    /// rather than a whole file of changed endings around one edited row.
    pub fn save(&self, path: &Path) -> Result<()> {
        let text = serde_json::to_string_pretty(self)
            .map_err(|e| Error::Json(e, path.display().to_string()))?
            .replace('\n', "\r\n");
        let temp = path.with_extension("json.saving");
        // Rename replaces an existing file on Windows as well as on Unix.
        let written = std::fs::write(&temp, text).and_then(|()| std::fs::rename(&temp, path));
        if written.is_err() {
            // A half-written temporary is no use to anyone and the daemon
            // would list it on every poll.
            let _ = std::fs::remove_file(&temp);
        }
        written?;
        Ok(())
    }

    /// The device and lamp a mirroring lamp points at, if it mirrors one.
    ///
    /// A device that follows another is read as the one it follows, whose rows
    /// are the ones in use; after [`with_followers`](Self::with_followers) the
    /// two hold the same rows, so either reading gives the same value.
    fn mirror_target<'a>(&'a self, b: &'a Binding) -> Option<(&'a str, &'a str)> {
        let led = b.same_as.as_deref()?;
        let device = b.same_as_device.as_deref().unwrap_or(&b.device);
        let device = self.follows.get(device).map_or(device, String::as_str);
        Some((device, led))
    }

    /// The lamp most of this profile's backlights follow, so a board added
    /// later can follow it too.
    ///
    /// Each backlight row is traced through `same_as` to the row that reads
    /// something, and the one most of them end at wins; the first in the
    /// profile on a tie. Rows of a device this profile leaves alone or points
    /// at another, and of the user's own boards, are not counted. None when
    /// no backlight here is set up.
    pub fn backlight_source(&self, devices: &DeviceInventory) -> Option<(String, String)> {
        let mut ends: Vec<((String, String), usize)> = Vec::new();
        for b in &self.bindings {
            if self.disabled_devices.contains(&b.device) || self.follows.contains_key(&b.device) {
                continue;
            }
            let Some(spec) = devices.device(&b.device) else {
                continue;
            };
            if spec.user || !spec.led(&b.led).is_some_and(|(_, l)| l.backlight) {
                continue;
            }
            let mut end = b;
            // A loop of mirrors is refused on load; the bound only keeps a
            // hand-edited one from spinning here.
            for _ in 0..=self.bindings.len() {
                match self.mirrored(end) {
                    Some(next) => end = next,
                    None => break,
                }
            }
            if end.same_as.is_some() || end.is_placeholder() {
                continue;
            }
            let key = (end.device.clone(), end.led.clone());
            match ends.iter_mut().find(|(k, _)| *k == key) {
                Some((_, n)) => *n += 1,
                None => ends.push((key, 1)),
            }
        }
        let mut best: Option<&((String, String), usize)> = None;
        for e in &ends {
            if !matches!(best, Some(b) if b.1 >= e.1) {
                best = Some(e);
            }
        }
        best.map(|(k, _)| k.clone())
    }

    /// The binding a mirroring lamp points at, if any.
    fn mirrored<'a>(&'a self, b: &'a Binding) -> Option<&'a Binding> {
        let (device, led) = self.mirror_target(b)?;
        self.bindings
            .iter()
            .find(|o| o.device == device && o.led == led)
    }

    /// Every signal a binding depends on, following a mirror to its target.
    ///
    /// The engine indexes a binding under each address it reads so it can be
    /// re-evaluated when one moves. A mirroring lamp reads nothing itself, so
    /// without this it would be written once by the sweep and then never
    /// follow the lamp it is supposed to be mirroring.
    pub fn sources_of<'a>(&'a self, b: &'a Binding) -> Vec<&'a str> {
        match self.mirrored(b) {
            Some(target) => target.sources().collect(),
            None => b.sources().collect(),
        }
    }

    /// Whether a lamp flashes, through the lamp it mirrors where it mirrors
    /// one. See [`Binding::blinks`].
    pub fn blinks(&self, b: &Binding) -> bool {
        self.mirrored(b).unwrap_or(b).blinks()
    }

    /// Every signal this profile names, once each: in lamp conditions, and in
    /// display fields as the text, its format and its colours. Unfinished
    /// conditions and fields, which name nothing yet, are left out.
    pub fn signals_read(&self) -> Vec<&str> {
        let lamps = self.bindings.iter().flat_map(|b| b.sources());
        let fields = self.readouts.iter().flat_map(Readout::sources);
        let mut out: Vec<&str> = lamps.chain(fields).filter(|s| !s.is_empty()).collect();
        out.sort_unstable();
        out.dedup();
        out
    }

    /// Resolve one binding, following a mirror to the lamp it copies.
    ///
    /// The mirrored value is taken as-is and then clamped to what *this* lamp
    /// accepts, and this lamp's own `off` applies when that value is zero. So a
    /// lamp can follow another one and still carry its own daylight floor.
    pub fn resolve_binding<F>(&self, b: &Binding, led: &Led, read: F) -> Option<u8>
    where
        F: FnMut(&str) -> Option<u32>,
    {
        self.resolve_binding_with_moves(b, led, read, |_| None)
    }

    /// [`Profile::resolve_binding`], told when each signal last changed value.
    /// See [`Binding::resolve_with_moves`].
    pub fn resolve_binding_with_moves<F, M>(
        &self,
        b: &Binding,
        led: &Led,
        read: F,
        moved: M,
    ) -> Option<u8>
    where
        F: FnMut(&str) -> Option<u32>,
        M: FnMut(&str) -> Option<u64>,
    {
        self.resolve_binding_at(b, led, read, moved, Beat::LIT)
    }

    /// [`Profile::resolve_binding_with_moves`] at one point in the flash
    /// cycle. See [`Binding::resolve_at`].
    pub fn resolve_binding_at<F, M>(
        &self,
        b: &Binding,
        led: &Led,
        read: F,
        moved: M,
        beat: Beat,
    ) -> Option<u8>
    where
        F: FnMut(&str) -> Option<u32>,
        M: FnMut(&str) -> Option<u64>,
    {
        self.resolve_binding_lit_at(b, led, read, moved, beat)
            .map(|l| l.value)
    }

    /// [`Profile::resolve_binding_at`], with the colour. A lamp that
    /// mirrors another takes its brightness and keeps its own colour, since
    /// the lamp it follows may have none.
    pub fn resolve_binding_lit_at<F, M>(
        &self,
        b: &Binding,
        led: &Led,
        read: F,
        moved: M,
        beat: Beat,
    ) -> Option<Lit>
    where
        F: FnMut(&str) -> Option<u32>,
        M: FnMut(&str) -> Option<u64>,
    {
        let Some(target) = self.mirrored(b) else {
            return b.resolve_lit_at(led, read, moved, beat);
        };
        // Resolved against the target's own lamp range, then brought into this
        // one. `validate` rejects chains, so this never recurses further.
        let value = target.resolve_at(led, read, moved, beat)?;
        let value = if value == 0 {
            b.off
        } else {
            value.min(led.max_value())
        };
        Some(Lit::new(value, b.colour))
    }

    /// Check every binding resolves against the catalogue and the hardware.
    ///
    /// Worth doing on load rather than at evaluation time: a profile shared by
    /// someone with different hardware, or built against a newer DCS-BIOS,
    /// should fail loudly once instead of silently never lighting a lamp.
    ///
    /// Stops at the first fault, because the daemon's answer to any of them is
    /// the same: skip the profile. The editor wants the whole list instead, so
    /// the work lives in [`problems`](Self::problems) and this picks the first.
    pub fn validate(
        &self,
        module: &Module,
        devices: &DeviceInventory,
        displays: &DisplayCatalogue,
        pages: &PageLibrary,
    ) -> Result<()> {
        match self
            .problems(module, devices, displays, pages)
            .into_iter()
            .next()
        {
            Some(e) => Err(e),
            None => Ok(()),
        }
    }

    /// Every reason this profile would be rejected, rather than just the first.
    ///
    /// The editor checks after each edit and shows the list, so a fault is
    /// found where it was made rather than on the ramp with the panels dark.
    /// One fault must not hide another: a user who fixes the only problem shown
    /// and gets a second one has been told the same bad news twice.
    ///
    /// Each binding and each field is checked independently and a fault in one
    /// does not stop the rest, so the count reported is the real count.
    ///
    /// The page library is what the slots point into. Each page in a slot is
    /// checked as it will draw here, since the font it is drawn in is this
    /// profile's. A page missing from the library is not a problem, only a
    /// slot that loads empty; see [`slot_notes`](Self::slot_notes).
    pub fn problems(
        &self,
        module: &Module,
        devices: &DeviceInventory,
        displays: &DisplayCatalogue,
        pages: &PageLibrary,
    ) -> Vec<Error> {
        // Nothing else in a file of another version means what it says here.
        if self.schema_version < SCHEMA_VERSION {
            return vec![Error::MadeBeforePages(self.schema_version)];
        }
        if self.schema_version > SCHEMA_VERSION {
            return vec![Error::NewerSchema(self.schema_version)];
        }
        let mut out = Vec::new();
        // Each stored signal a lamp lights by, checked once however many do.
        let mut checked_signals: BTreeSet<&str> = BTreeSet::new();
        // One owner for a screen, and it is the pages. A field resolved
        // from a page carries its id, so a profile checked after
        // `with_pages` is not refused for its own start page.
        for r in &self.readouts {
            if r.page.is_none() && Profile::takes_pages(displays, &r.display) {
                out.push(Error::LooseScreenField(
                    r.display.clone(),
                    r.cells.to_string(),
                ));
            }
        }
        for b in &self.bindings {
            if b.same_as.is_some() && !(b.conditions.is_empty() && b.any_of.is_empty() && !b.always)
            {
                out.push(Error::MirrorWithConditions(b.led.clone()));
            }
            if let Some((target_device, target)) = self.mirror_target(b) {
                match self.mirrored(b) {
                    None => out.push(Error::UnknownMirror(
                        b.led.clone(),
                        target.to_string(),
                        target_device.to_string(),
                    )),
                    Some(other) => {
                        if other.same_as.is_some() {
                            out.push(Error::MirrorChain(b.led.clone(), target.to_string()));
                        }
                        // Only lamps that dim, on both ends. An indicator takes
                        // 0 or 1, so it has no level to follow and none to
                        // offer: mirroring one either way would be a setting
                        // that cannot mean what it says.
                        let dims = |device: &str, name: &str| {
                            devices
                                .device(device)
                                .and_then(|d| d.led(name))
                                .is_some_and(|(_, led)| led.is_dimmable())
                        };
                        if devices.device(&b.device).is_some()
                            && (!dims(&b.device, &b.led) || !dims(target_device, target))
                        {
                            out.push(Error::MirrorNotDimmable(b.led.clone(), target.to_string()));
                        }
                    }
                }
            }
            if b.always && !(b.conditions.is_empty() && b.any_of.is_empty()) {
                out.push(Error::AlwaysWithConditions(b.led.clone()));
            }
            // A lamp lit by a stored signal takes its logic from there, with
            // only conditions or alternatives of its own added. Looked up in
            // the library rather than read off the binding, since the daemon
            // checks a profile before it attaches its pages.
            if let Some(id) = &b.signal {
                if b.always || b.same_as.is_some() {
                    out.push(Error::LampSignalWithConditions(b.led.clone()));
                }
                match pages.signals_on(&self.module).iter().find(|s| &s.id == id) {
                    None => out.push(Error::UnknownLampSignal(b.led.clone(), id.clone())),
                    Some(s) if !s.is_lamp() => out.push(Error::LampSignalNotConditions(
                        b.led.clone(),
                        s.name.clone(),
                    )),
                    Some(s) => {
                        if checked_signals.insert(s.id.as_str()) {
                            out.extend(s.problems(module));
                        }
                    }
                }
            }
            if !b.conditions.is_empty() && !b.any_of.is_empty() {
                out.push(Error::ConditionsWithAnyOf(b.led.clone()));
            }
            if b.any_of.iter().any(|branch| branch.conditions.is_empty()) {
                out.push(Error::EmptyBranch(b.led.clone()));
            }
            if b.pick != Pick::Brightest && b.any_of.is_empty() {
                out.push(Error::PickWithoutAlternatives(b.led.clone()));
            }
            // The lamp must exist even on a placeholder row: it names real
            // hardware. Only the conditions are allowed to be undecided.
            //
            // A condition with no signal chosen is reported once however many
            // there are, because it is one thing to go and finish.
            let mut unfinished = false;
            for source in b.sources() {
                if source.is_empty() {
                    if !unfinished {
                        unfinished = true;
                        out.push(Error::UnfinishedCondition(b.led.clone()));
                    }
                }
                // A signal this DCS-BIOS lacks is not a fault in the profile,
                // which may be written for another release: `flags` reports it
                // and `runnable` turns off what depends on it.
            }
            let Some(device) = devices.device(&b.device) else {
                out.push(Error::UnknownLed(b.led.clone(), b.device.clone()));
                continue;
            };
            let Some((_, led)) = device.led(&b.led) else {
                out.push(Error::UnknownLed(b.led.clone(), b.device.clone()));
                continue;
            };
            // A profile asking for a brightness an indicator cannot produce is
            // a real authoring error, not something to silently clamp away.
            if let Some(on) = b.on {
                if on > led.max_value() {
                    out.push(Error::OutOfRange(b.led.clone(), on, led.max_value()));
                }
            }
        }
        self.readout_problems(module, devices, displays, &mut out, &mut Vec::new());
        // Each stored signal a field draws, once however many draw it. One
        // nothing draws cannot stop this profile, so it is left to the editor
        // to say about where it is made.
        let mut checked = BTreeSet::new();
        for r in &self.readouts {
            for stored in r.pieces().filter_map(|s| s.stored.as_ref()) {
                if checked.insert(stored.id.as_str()) {
                    out.extend(stored.problems(module));
                }
            }
        }
        self.slot_problems(module, devices, displays, pages, &mut out);
        out.retain(|e| !e.is_advisory());
        out
    }

    /// Display fields that lean on what DCS-BIOS says a signal is, which only
    /// the user can check.
    ///
    /// Never a refusal. DCS-BIOS metadata is not right for every module, so it
    /// can be wrong about a field that works. The profile loads and draws what
    /// it can, and the user is told rather than stopped from trying.
    ///
    /// Each comes with the index of the field it is about. Every field records
    /// where its findings start in the list, which places them without the
    /// checks themselves having to say.
    pub fn text_cautions(
        &self,
        module: &Module,
        devices: &DeviceInventory,
        displays: &DisplayCatalogue,
    ) -> Vec<(usize, String)> {
        let mut all = Vec::new();
        let mut starts = Vec::new();
        self.readout_problems(module, devices, displays, &mut all, &mut starts);
        let owner = |at: usize| -> Option<usize> {
            starts
                .iter()
                .rev()
                .find(|(_, from)| *from <= at)
                .map(|(i, _)| *i)
        };
        all.into_iter()
            .enumerate()
            .filter(|(_, e)| e.is_advisory())
            .filter_map(|(at, e)| owner(at).map(|i| (i, format!("{e}. {}", e.advisory_note()))))
            .collect()
    }

    /// Every condition and display field that reads what this DCS-BIOS does
    /// not give it: a signal it lacks, or a value above the signal's range.
    ///
    /// Not a reason to refuse the profile. It may be written for another
    /// release, and everything else in it still works. [`runnable`] is what
    /// runs instead, and this is what to tell the user about it.
    ///
    /// [`runnable`]: Self::runnable
    pub fn flags(&self, module: &Module) -> Vec<Flag> {
        let mut out = Vec::new();
        for (bi, b) in self.bindings.iter().enumerate() {
            let flag = |place, c: &Condition, why| Flag {
                device: b.device.clone(),
                target: b.led.clone(),
                place,
                source: c.source.clone(),
                why,
            };
            for (ci, c) in b.conditions.iter().enumerate() {
                if let Some(why) = unsound(module, c) {
                    out.push(flag(
                        Place::Condition {
                            binding: bi,
                            index: ci,
                        },
                        c,
                        why,
                    ));
                }
            }
            for (ri, branch) in b.any_of.iter().enumerate() {
                for (ci, c) in branch.conditions.iter().enumerate() {
                    if let Some(why) = unsound(module, c) {
                        let place = Place::Branch {
                            binding: bi,
                            branch: ri,
                            index: ci,
                        };
                        out.push(flag(place, c, why));
                    }
                }
            }
            if let (Some(_), Some(s)) = (&b.signal, &b.stored) {
                let all = s
                    .conditions
                    .iter()
                    .chain(s.any_of.iter().flat_map(|br| br.conditions.iter()));
                for c in all {
                    if let Some(why) = unsound(module, c) {
                        out.push(flag(Place::Signal { binding: bi }, c, why));
                    }
                }
            }
        }
        for (ri, r) in self.readouts.iter().enumerate() {
            for source in missing_in_field(module, r) {
                out.push(Flag {
                    device: r.device.clone(),
                    target: format!("{} cells {}", r.display, r.cells),
                    place: Place::Field { readout: ri },
                    source: source.to_string(),
                    why: Unsound::Missing,
                });
            }
        }
        out
    }

    /// The profile as it can safely run on this DCS-BIOS.
    ///
    /// A flagged condition takes its whole AND chain with it: running the rest
    /// of the chain without it could light the lamp under circumstances the
    /// chain was written to exclude. So a lamp's own conditions are cleared,
    /// leaving it unset and swept dark, and in an `any_of` only the branch
    /// holding the flag goes, since the other alternatives stand on their own.
    /// A display field reading a missing signal is left out, so its cells
    /// stay blank.
    ///
    /// Only this copy changes. The file keeps every row, so they work again
    /// once the source is fixed, the same rule the merge follows.
    pub fn runnable(&self, module: &Module) -> Profile {
        let bad =
            |conditions: &[Condition]| conditions.iter().any(|c| unsound(module, c).is_some());
        let mut p = self.clone();
        for b in &mut p.bindings {
            if bad(&b.conditions) {
                b.conditions.clear();
                // Conditions added to a stored signal are part of its chain,
                // which goes dark with them rather than lighting by the
                // signal alone.
                if b.signal.is_some() {
                    b.stored = None;
                }
            }
            if !b.any_of.is_empty() {
                b.any_of.retain(|branch| !bad(&branch.conditions));
                if b.any_of.is_empty() {
                    // Nothing left to pick between.
                    b.pick = Pick::Brightest;
                }
            }
            // The same rule for a stored signal, on this lamp's copy of it,
            // since another lamp may share the original.
            if let Some(s) = &b.stored {
                if bad(&s.conditions) || s.any_of.iter().any(|br| bad(&br.conditions)) {
                    let mut own = (**s).clone();
                    if bad(&own.conditions) {
                        own.conditions.clear();
                    }
                    if !own.any_of.is_empty() {
                        own.any_of.retain(|branch| !bad(&branch.conditions));
                        if own.any_of.is_empty() {
                            own.pick = Pick::Brightest;
                        }
                    }
                    b.stored = Some(std::sync::Arc::new(own));
                }
            }
            b.join_signal();
        }
        p.readouts
            .retain(|r| missing_in_field(module, r).is_empty());
        for run in p.page_runs.values_mut() {
            for slot in &mut run.slots {
                if let SlotRun::Page { fields, .. } = slot {
                    fields.retain(|r| missing_in_field(module, r).is_empty());
                }
            }
        }
        p
    }

    /// Bindings and readouts that will never run, because their device is
    /// disabled. Not an error: turning a panel off should not mean deleting
    /// the work of configuring it. But silence would be a trap, so the caller
    /// is given something to say.
    pub fn inert(&self) -> Vec<String> {
        let mut out = Vec::new();
        for device in &self.disabled_devices {
            let lamps = self.bindings.iter().filter(|b| &b.device == device).count();
            let fields = self.readouts.iter().filter(|r| &r.device == device).count();
            if lamps + fields > 0 {
                out.push(format!(
                    "{device} is disabled in this profile, so {lamps} lamp binding(s) and {fields} display field(s) on it do nothing"
                ));
            }
        }
        for (device, source) in &self.follows {
            let lamps = self
                .bindings
                .iter()
                .filter(|b| &b.device == device && !b.is_placeholder())
                .count();
            let fields = self.readouts.iter().filter(|r| &r.device == device).count();
            if lamps + fields > 0 {
                out.push(format!(
                    "{device} follows {source} in this profile, so {lamps} lamp binding(s) and {fields} display field(s) of its own are kept but not used"
                ));
            }
        }
        out
    }

    /// Gates that go to 0 with the cockpit dark, and so hide the lamps beneath
    /// them in daylight. Not an error: the profile loads and does what it says.
    /// But it is the fault that left the flap lamps invisible once and blanked
    /// every indicator on the A-10C later, and nothing on the panel says why.
    ///
    /// "Dark" is every signal reading 0, which is every lighting knob down.
    /// The fix is the binding's `off`, which applies whenever it resolves to 0.
    pub fn cautions(&self, devices: &DeviceInventory) -> Vec<String> {
        let mut out = Vec::new();
        for b in &self.bindings {
            if b.is_placeholder() || self.disabled_devices.contains(&b.device) {
                continue;
            }
            let Some((_, led)) = devices.device(&b.device).and_then(|d| d.led(&b.led)) else {
                continue;
            };
            if led.governs.is_empty() {
                continue;
            }
            if self.resolve_binding(b, led, |_| Some(0)) == Some(0) {
                let name = if led.label.is_empty() {
                    &led.name
                } else {
                    &led.label
                };
                out.push(format!(
                    "{name} goes to 0 with the cockpit lighting off, which in daylight hides the {} lamps it governs. Set its value at zero, usually {}, to keep them readable.",
                    led.governs.len(),
                    led.max_value()
                ));
            }
        }
        out
    }

    /// Fields whose content will not fit the cells they were given.
    ///
    /// Never a refusal. A run is a fixed width and the tail is simply cut,
    /// from whichever end the alignment anchors away from, with nothing on the
    /// panel to say it happened. So it is said here instead, with the count,
    /// because a field that silently loses its last two digits reads as a
    /// working field showing the wrong number.
    ///
    /// Only what is known. A string with no declared length is unbounded and
    /// gets the shorter warning, since the widest it can draw depends on what
    /// the module sends rather than on anything written down.
    pub fn width_cautions(&self, module: &Module) -> Vec<String> {
        self.width_findings(module)
            .into_iter()
            .map(|(i, text)| {
                let r = &self.readouts[i];
                format!("{} cells {} {text}", r.display, r.cells)
            })
            .collect()
    }

    /// Every caution about what a display field will draw, each with the index
    /// of the field it is about, worded to sit beside that field.
    ///
    /// Two kinds, both about text output and neither a refusal: content that
    /// may not fit its cells, and settings that lean on what DCS-BIOS says a
    /// signal is. Kept apart from the profile's own cautions because a line
    /// naming cells in a list at the top of the page makes the user go and
    /// find the field, where one on the field is already there.
    pub fn field_cautions(
        &self,
        module: &Module,
        devices: &DeviceInventory,
        displays: &DisplayCatalogue,
    ) -> Vec<(usize, String)> {
        let mut out: Vec<(usize, String)> = self
            .width_findings(module)
            .into_iter()
            .map(|(i, text)| (i, format!("This field {text}")))
            .collect();
        out.extend(self.text_cautions(module, devices, displays));
        out.sort_by_key(|(i, _)| *i);
        out
    }

    /// What `width_cautions` says, without saying where.
    fn width_findings(&self, module: &Module) -> Vec<(usize, String)> {
        let mut out = Vec::new();
        for (i, r) in self.readouts.iter().enumerate() {
            if r.divider {
                continue;
            }
            let width = r.width(module);
            if width.overflows() {
                let n = width.dropped();
                let end = match r.align {
                    Align::Right => "first",
                    Align::Left => "last",
                    // Centred content is cropped at both ends, the odd one
                    // coming off the front, the way its padding is added.
                    Align::Centre => "outermost",
                };
                out.push((i, format!(
                    "needs up to {} cells and has {}, so the {end} {n} character{} would be dropped with nothing shown on the panel to say so.",
                    width.widest,
                    width.cells,
                    if n == 1 { "" } else { "s" }
                )));
            } else if width.unbounded {
                out.push((i, format!(
                    "reads text DCS-BIOS gives no length for, so how wide it draws is not known ahead of time and it may run past its {} cells.",
                    width.cells
                )));
            }
        }
        out
    }

    /// Check the display fields: that they name real glass, sit inside it, do
    /// not fight over cells, and read a source that can actually fill them.
    ///
    /// Appends rather than returning, for the reason given on
    /// [`problems`](Self::problems): one fault must not hide another.
    ///
    /// `starts` gets each field's index and where its findings begin in `out`,
    /// for a caller that shows them on the field rather than in a list.
    fn readout_problems(
        &self,
        module: &Module,
        devices: &DeviceInventory,
        displays: &DisplayCatalogue,
        out: &mut Vec<Error>,
        starts: &mut Vec<(usize, usize)>,
    ) {
        for name in &self.disabled_devices {
            if devices.device(name).is_none() {
                out.push(Error::DisablesUnknownDevice(name.clone()));
            }
        }
        for (follower, source) in &self.follows {
            if follower == source {
                out.push(Error::FollowsItself(follower.clone()));
                continue;
            }
            let (Some(a), Some(b)) = (devices.device(follower), devices.device(source)) else {
                let unknown = if devices.device(follower).is_none() {
                    follower
                } else {
                    source
                };
                out.push(Error::FollowsUnknownDevice(
                    follower.clone(),
                    source.clone(),
                    unknown.clone(),
                ));
                continue;
            };
            if self.follows.contains_key(source) {
                out.push(Error::FollowChain(follower.clone(), source.clone()));
            }
            if !a.same_hardware(b) {
                out.push(Error::FollowsDifferentHardware(
                    follower.clone(),
                    source.clone(),
                ));
            }
        }
        for (i, r) in self.readouts.iter().enumerate() {
            starts.push((i, out.len()));
            let Some(device) = devices.device(&r.device) else {
                out.push(Error::NoDisplayOnDevice(
                    r.device.clone(),
                    r.display.clone(),
                ));
                continue;
            };
            if device.part_with_display(&r.display).is_none() {
                out.push(Error::NoDisplayOnDevice(
                    r.device.clone(),
                    r.display.clone(),
                ));
                continue;
            }
            let Some(display) = displays.get(&r.display) else {
                out.push(Error::UnknownDisplay(r.display.clone()));
                continue;
            };
            // Against the grid each aircraft draws it on, since an aircraft
            // whose CDU is wider numbers its cells further. The narrowest is
            // the one that can run out. A view with no aircraft, as a library
            // page is checked, takes the module's: a page only ever shows on
            // them, and the C-130J's 25 columns would otherwise be measured
            // against 24.
            let aircraft = if self.aircraft.is_empty() {
                &module.aircraft
            } else {
                &self.aircraft
            };
            let cells = std::iter::once(None)
                .filter(|_| aircraft.is_empty())
                .chain(aircraft.iter().map(|a| Some(a.as_str())))
                .map(|a| display.for_aircraft(a).cells.len())
                .min()
                .unwrap_or(display.cells.len());
            if r.cells.last >= cells {
                out.push(Error::CellsOutOfRange(
                    r.display.clone(),
                    cells,
                    r.cells.to_string(),
                ));
            }

            // A seat is only meaningful where DCS-BIOS reports one, which is 5
            // of the 50 catalogued modules. Saying so beats accepting the field
            // and never painting it.
            if let Some(seat) = r.seat {
                match module.signal(SEAT_SIGNAL).and_then(|s| s.primary()) {
                    None => out.push(Error::SeatNotReported(
                        seat,
                        module.module.clone(),
                        SEAT_SIGNAL,
                    )),
                    Some(reported) => {
                        let highest = reported.max_value.unwrap_or(0);
                        if seat > highest {
                            out.push(Error::NoSuchSeat(seat, SEAT_SIGNAL, highest));
                        }
                    }
                }
            }

            // One field, one source. Nothing arbitrates between two readouts
            // claiming a cell, because nothing needs to: the cockpit has
            // already decided what belongs there, or the user has.
            //
            // Two seats are the exception, and the only one. They cannot both
            // be occupied, so they cannot both be painting, and sharing a
            // window between them is the whole reason the field exists.
            //
            // Each pair is looked at once, from the earlier field, so an
            // overlap is one problem rather than the same one said twice.
            for other in self.readouts.iter().skip(i + 1) {
                let both_live = match (r.seat, other.seat) {
                    (Some(a), Some(b)) => a == b,
                    _ => true,
                };
                if both_live
                    && other.device == r.device
                    && other.display == r.display
                    && other.cells.overlaps(&r.cells)
                {
                    out.push(Error::CellsOverlap(
                        r.cells.to_string(),
                        other.cells.to_string(),
                        r.display.clone(),
                    ));
                }
            }

            // A field without a switch is checked as it is. One with a switch
            // is checked as each of its cases would draw it, after the
            // switch's own faults, and a fault several cases share is said
            // once: a unit missing from every case is one thing to fix.
            if !r.has_switch() {
                self.content_problems(r, display, module, out);
                continue;
            }
            if self.switch_problems(r, module, out) {
                continue;
            }
            let mut found: Vec<Error> = Vec::new();
            for variant in r.variants() {
                let mut each = Vec::new();
                self.content_problems(&variant, display, module, &mut each);
                for e in each {
                    if !found.iter().any(|f| f.to_string() == e.to_string()) {
                        found.push(e);
                    }
                }
            }
            out.extend(found);
        }
    }

    /// The checks on what one field draws: its pieces, how they read and
    /// whether the glass can show them.
    ///
    /// Asked of a field with a switch once per case, through
    /// [`Readout::variants`], so nothing here needs to know switches exist.
    fn content_problems(
        &self,
        r: &Readout,
        display: &Display,
        module: &Module,
        out: &mut Vec<Error>,
    ) {
        // A divider reads nothing, so every check below it is about a
        // source it does not have. What it can get wrong is its own: glass
        // that cannot draw it, a signal named anyway, or a run with no room
        // for a dash between two margins.
        if r.divider {
            if !display.is_text_grid() {
                out.push(Error::DividerNotDrawn(
                    r.display.clone(),
                    r.cells.to_string(),
                ));
            }
            if let Some(source) = r.sources().first() {
                out.push(Error::DividerReadsSignal(
                    r.display.clone(),
                    r.cells.to_string(),
                    (*source).to_string(),
                ));
            }
            // There is no minimum for the rule itself: it runs corner
            // to corner of its cells, and one cell is one dash. A label is
            // the only thing here that needs room.
            if !r.label.is_empty() && r.cells.len() < min_divider_cells(&r.label) {
                // A label with no room is left off the rule rather than
                // crowding it, so without this the rule would quietly draw
                // plain and nothing would say where the label went.
                out.push(Error::DividerLabelTooWide(
                    r.display.clone(),
                    r.cells.to_string(),
                    r.cells.len(),
                    min_divider_cells(&r.label),
                    r.label.clone(),
                ));
            }
            self.text_problems(r, display, out);
            return;
        }

        // A field with nothing in it is unfinished work rather than a
        // mistake, but it still stops the profile loading, so it is said
        // plainly and in those terms. A chain with an empty span in the
        // middle is the same thing: a piece somebody started and left.
        if r.content.is_empty() || r.content.iter().any(Span::is_empty) {
            out.push(Error::UnfinishedField(
                r.display.clone(),
                r.cells.to_string(),
            ));
            return;
        }

        for (at, span) in r.content.iter().enumerate() {
            // Cases with nothing choosing between them would quietly never
            // draw, and the piece would draw as a plain reading instead.
            if !span.cases.is_empty() && !span.is_switch() {
                out.push(Error::CasesWithoutSwitch(
                    r.display.clone(),
                    r.cells.to_string(),
                ));
            }
            if span.switch_reads.is_some() && !span.is_switch() {
                out.push(Error::SwitchReadsWithoutSwitch(
                    r.display.clone(),
                    r.cells.to_string(),
                ));
            }
            // A box wider than the run it sits in cannot be drawn: the
            // field crops what will not fit, so the piece would take the
            // whole run and whatever shares it would be the part that
            // goes. Refused rather than cautioned, unlike an overflow,
            // because this one is certain before a single frame arrives.
            if span.width > r.cells.len() {
                out.push(Error::SpanWiderThanField(
                    r.display.clone(),
                    r.cells.to_string(),
                    span.width,
                    r.cells.len(),
                ));
            }
            // A rule fills room it was given rather than drawing anything
            // of its own, which is what a gap is. On a piece that has its
            // own content there is nowhere to put it.
            if span.rule {
                if !span.gap {
                    out.push(Error::RuleNotOnGap(r.display.clone(), r.cells.to_string()));
                }
                if !display.is_text_grid() {
                    out.push(Error::DividerNotDrawn(
                        r.display.clone(),
                        r.cells.to_string(),
                    ));
                }
            }
            if !span.label.is_empty() {
                if !span.rule {
                    out.push(Error::LabelNotOnRule(
                        r.display.clone(),
                        r.cells.to_string(),
                        span.label.clone(),
                    ));
                } else {
                    // A box is not what a label needs; a width that holds
                    // still is, and a rule sharing its line with nothing
                    // that changes width has one without being boxed. A
                    // rule with the line to itself is the plain case:
                    // nothing else is taking room off it, so it is the
                    // whole run in every frame.
                    match r.settled_cells(at) {
                        Some(cells) if cells < min_divider_cells(&span.label) => {
                            out.push(Error::RuleLabelTooWide(
                                r.display.clone(),
                                r.cells.to_string(),
                                cells,
                                min_divider_cells(&span.label),
                                span.label.clone(),
                            ));
                        }
                        Some(_) => {}
                        // As wide as the readings beside it leave it, so
                        // the room for the label is whatever they are not
                        // using. `divider_rule` drops a label it cannot
                        // fit and draws a plain line, so the label comes
                        // and goes. Cautioned rather than refused: only
                        // the user knows how wide their readings really
                        // get, and a fixed width is the fix when it bites.
                        None => out.push(Error::RuleLabelMayNotFit(
                            r.display.clone(),
                            r.cells.to_string(),
                            span.label.clone(),
                        )),
                    }
                }
            }
            // A gap draws nothing and measures itself from what is left,
            // so anything written on one is something that will never be
            // seen. Refused rather than ignored, for the same reason a
            // signal on a divider is.
            if span.gap {
                if !span.text.is_empty() || span.reads() {
                    out.push(Error::GapHasContent(r.display.clone(), r.cells.to_string()));
                }
                continue;
            }
            // A stored signal shapes its own number, so the piece drawing
            // it says only how it looks. Anything that shapes a number here
            // would be a second answer the frame never uses.
            if span.is_stored() {
                if !span.text.is_empty() || span.is_signal() {
                    out.push(Error::StoredAndOther(
                        r.display.clone(),
                        r.cells.to_string(),
                    ));
                    continue;
                }
                let Some(stored) = &span.stored else {
                    out.push(Error::UnknownStoredSignal(
                        r.display.clone(),
                        r.cells.to_string(),
                        span.signal.clone(),
                    ));
                    continue;
                };
                if stored.is_lamp() {
                    out.push(Error::StoredNotANumber(stored.name.clone()));
                    continue;
                }
                if span.works_out_a_number() {
                    out.push(Error::ShapingOnStored(
                        r.display.clone(),
                        r.cells.to_string(),
                        stored.name.clone(),
                    ));
                }
                band_problems(span, &stored.name, None, stored.tolerance(), out);
                continue;
            }
            // Characters and a signal are two different answers to what
            // this span draws, so a span holding both is one somebody
            // half changed rather than one that means anything.
            if !span.text.is_empty() && span.is_signal() {
                out.push(Error::SpanReadsAndWrites(
                    r.display.clone(),
                    r.cells.to_string(),
                    span.source.clone(),
                ));
                continue;
            }
            // What a span writes is only shaped by what it reads, so
            // nothing below applies to characters the user typed. Their
            // one rule, that the font can draw them, is in text_problems
            // where the font is known.
            if !span.is_signal() {
                if span.shapes_a_number() {
                    out.push(Error::RangeOnText(span.text.clone()));
                }
                if !span.value_aliases.is_empty() {
                    out.push(Error::AliasesOnText(span.text.clone()));
                }
                continue;
            }
            // Flagged rather than refused, as for a lamp condition.
            let Some(output) = module.signal(&span.source).and_then(|s| s.primary()) else {
                continue;
            };
            // A number shown as sent, converted or as words is the user's
            // choice. Raw 0 to 65535 is a strange thing to put on a
            // screen, but the editor says so where the choice is made,
            // and it draws exactly what it says it will.
            if output.r#type == "string" {
                if span.reads.is_some()
                    || !span.conversions.is_empty()
                    || span.digits != 0
                    || span.wrap.is_some()
                    || span.round != Round::Nearest
                    || span.abs
                {
                    out.push(Error::RangeOnText(span.source.clone()));
                }
                if !span.value_aliases.is_empty() {
                    out.push(Error::AliasesOnText(span.source.clone()));
                }
            } else {
                conversion_problems(span, output.number_max(), out);
                let face = span.face(output.number_max());
                band_problems(span, &span.source, Some(face), span.tolerance(), out);
            }

            if let Some(format) = &span.format {
                if !display.draws_inverse() {
                    out.push(Error::FormatNotDrawn(
                        r.display.clone(),
                        r.cells.to_string(),
                    ));
                }
                if let Some(o) = module.signal(format).and_then(|s| s.primary()) {
                    if o.r#type != "string" {
                        out.push(Error::FormatNotText(format.clone()));
                    }
                }
            }

            if let Some(colours) = &span.colours {
                if let Some(o) = module.signal(&colours.source).and_then(|s| s.primary()) {
                    if o.r#type != "string" {
                        out.push(Error::FormatNotText(colours.source.clone()));
                    }
                }
                for code in colours.codes.keys() {
                    if code.chars().count() != 1 {
                        out.push(Error::ColourCodeNotOneChar(code.clone()));
                    }
                }
            }

            for (from, to) in &span.replace {
                if from.chars().count() != 1 || to.chars().count() != 1 {
                    out.push(Error::ReplaceNotOneChar(from.clone(), to.clone()));
                }
            }
        }

        // Gaps space out what is around them. With nothing around them
        // they are an elaborate way of writing blanks, which is what an
        // empty run already does. A rule is not blanks: a field that is
        // nothing but one is a divider written the long way, and drawing
        // it is the right answer rather than a fault.
        if !r.content.is_empty() && r.content.iter().all(|s| s.gap && !s.rule) {
            out.push(Error::NothingButGaps(
                r.display.clone(),
                r.cells.to_string(),
            ));
        }

        // Inverse is the one piece of styling a span can ask for on glass
        // that is not a text grid, so it is checked against what the
        // display can actually do rather than lumped in with colour. A
        // band can ask for it too.
        let asks_inverse = r
            .content
            .iter()
            .any(|s| s.inverse || s.value_aliases.values().any(|a| a.inverse));
        if !display.draws_inverse() && asks_inverse {
            out.push(Error::FormatNotDrawn(
                r.display.clone(),
                r.cells.to_string(),
            ));
        }

        self.text_problems(r, display, out);
    }

    /// What a field's switches can be wrong about in themselves, before their
    /// cases are checked as plain fields.
    ///
    /// True where a switch is too broken for its cases to mean anything, so
    /// the caller does not go on to report every case of a switch with no
    /// cases, or of one sitting inside another.
    ///
    /// Positions are cautions, like alias bands. Two cases claiming one
    /// position settle on the lower, a case past the selector's travel never
    /// draws, and positions with no case and no `else` draw nothing. None of
    /// them is undefined, and a profile refused whole over one of them would
    /// take every screen dark.
    fn switch_problems(&self, r: &Readout, module: &Module, out: &mut Vec<Error>) -> bool {
        let mut broken = false;
        for span in r.content.iter().filter(|s| s.is_switch()) {
            let carried = [
                (!span.text.is_empty(), "characters to draw"),
                (span.gap, "a gap"),
                (span.rule, "a rule"),
                (
                    !span.label.is_empty() || span.label_colour.is_some(),
                    "a label",
                ),
                (span.width > 0 || span.align != Align::Left, "a fixed width"),
            ];
            for (has, what) in carried {
                if has {
                    out.push(Error::SwitchCarries(
                        r.display.clone(),
                        r.cells.to_string(),
                        what,
                    ));
                    broken = true;
                }
            }
            if span.cases.is_empty() {
                out.push(Error::SwitchWithoutCases(
                    r.display.clone(),
                    r.cells.to_string(),
                    span.switch_name(),
                ));
                broken = true;
                continue;
            }
            for case in &span.cases.0 {
                if let Some(inner) = case.pieces.iter().find(|p| p.is_switch()) {
                    out.push(Error::SwitchInSwitch(
                        r.display.clone(),
                        r.cells.to_string(),
                        inner.switch.clone(),
                    ));
                    broken = true;
                }
            }
            // A stored signal deciding it has its own number, already
            // shaped, and no positions to walk: only overlapping cases can be
            // said about it.
            if !span.switch_signal.is_empty() {
                if !span.switch.is_empty() {
                    out.push(Error::SwitchTwoDeciders(
                        r.display.clone(),
                        r.cells.to_string(),
                    ));
                    broken = true;
                    continue;
                }
                match &span.switch_stored {
                    None => {
                        out.push(Error::UnknownStoredSignal(
                            r.display.clone(),
                            r.cells.to_string(),
                            span.switch_signal.clone(),
                        ));
                        broken = true;
                        continue;
                    }
                    Some(s) if s.is_lamp() => {
                        out.push(Error::StoredNotANumber(s.name.clone()));
                        broken = true;
                        continue;
                    }
                    Some(_) => {}
                }
                if span.switch_reads.is_some() {
                    out.push(Error::ShapingOnStored(
                        r.display.clone(),
                        r.cells.to_string(),
                        span.switch_name(),
                    ));
                }
                case_overlaps(span, out);
                continue;
            }
            // A selector this DCS-BIOS lacks is flagged as a missing signal,
            // like any other source, and has no positions to check against.
            let Some(output) = module.signal(&span.switch).and_then(|s| s.primary()) else {
                continue;
            };
            if output.r#type == "string" {
                out.push(Error::SwitchOnText(span.switch.clone()));
                continue;
            }
            let (lo, hi) = span.switch_span(output.number_max());
            let bands = case_overlaps(span, out);
            for band in &bands {
                if band.highest() < lo || band.lowest() > hi {
                    out.push(Error::SwitchCaseUnreachable(
                        band.to_string(),
                        span.switch.clone(),
                        format!("{lo} to {hi}"),
                    ));
                }
            }
            if span.cases.0.iter().any(|c| c.when == CaseKey::Else) {
                continue;
            }
            // Walked position by position, which a selector's handful makes
            // cheap and a continuous signal's 65536 still does not make slow.
            // A converted face is walked in whole units, the steps it is
            // rounded to. One converted to millions of units is past what is
            // worth walking, and goes unchecked rather than stalling the
            // editor.
            if hi - lo > 1_000_000.0 {
                continue;
            }
            let mut runs: Vec<(i64, i64)> = Vec::new();
            for position in (lo as i64)..=(hi as i64) {
                if span.case_for(position as f64).is_some() {
                    continue;
                }
                match runs.last_mut() {
                    Some((_, end)) if *end + 1 == position => *end = position,
                    _ => runs.push((position, position)),
                }
            }
            if !runs.is_empty() {
                let named: Vec<String> = runs
                    .iter()
                    .map(|&(a, b)| {
                        if a == b {
                            a.to_string()
                        } else {
                            format!("{a} to {b}")
                        }
                    })
                    .collect();
                out.push(Error::SwitchUncovered(
                    span.switch.clone(),
                    named.join(", "),
                ));
            }
        }
        broken
    }

    /// What only a text grid can take, and what a text grid needs.
    ///
    /// An aircraft with a CDU of its own takes its font from the aircraft:
    /// the glyphs are drawn to match what DCS-BIOS sends for that module, so
    /// the choice would only be a way to get it wrong. An aircraft without one
    /// takes the profile's `font`, because nothing else has an opinion about
    /// what its screen should look like, and until one is picked there is no
    /// alphabet to check anything against.
    ///
    /// Every character the field puts on the glass has to be one that font
    /// draws, whether the user typed it or a `replace` rewrote a signal into
    /// it. A character the font lacks is a blank cell on the panel with
    /// nothing to say why.
    fn text_problems(&self, r: &Readout, display: &Display, out: &mut Vec<Error>) {
        let Some(text) = &display.text else {
            let styled = r.content.iter().any(|s| {
                s.colour.is_some()
                    || s.colours.is_some()
                    || s.small
                    || s.label_colour.is_some()
                    // A band's colour is styling like any other, and a band
                    // that asks for one on glass with no colours is a setting
                    // nothing draws.
                    || s.value_aliases.values().any(|a| a.colour.is_some() || a.small)
                    || s.conversions.iter().any(|c| c.colour.is_some() || c.small)
            });
            let ruled = r.divider && (r.colour.is_some() || r.label_colour.is_some());
            if styled || ruled {
                out.push(Error::StyleNotDrawn(r.display.clone(), r.cells.to_string()));
            }
            glyph_problems(r, display, out);
            return;
        };
        let mut fonts = Vec::new();
        for aircraft in &self.aircraft {
            match text.font_with(aircraft, self.font.as_deref()) {
                Some(file) => fonts.push(file),
                None => out.push(Error::NoNativeFont(r.display.clone(), aircraft.clone())),
            }
        }
        fonts.sort_unstable();
        fonts.dedup();
        for file in fonts {
            let Some(chars) = text.charsets.get(file) else {
                continue;
            };
            // A rule is drawn from the font like any other character, so a font
            // without a dash would rule the line in blanks and look broken.
            if r.divider {
                // The label is drawn from the same font as the rule, at full
                // size, so a character it lacks is a blank cell in the middle
                // of the line with nothing to say why. The blank is only drawn
                // where there is a label to set apart from the line.
                let spaced = if r.label.is_empty() { None } else { Some(' ') };
                for c in std::iter::once('-').chain(spaced).chain(r.label.chars()) {
                    if !chars.large.contains(&c) {
                        out.push(Error::NotInFont(c, file.to_string(), r.cells.to_string()));
                    }
                }
                continue;
            }
            for span in &r.content {
                // Each size has its own alphabet, and small is the smaller one
                // in every font here, so a span marked small can lose a
                // character that was fine at full size.
                let set = if span.small {
                    &chars.small
                } else {
                    &chars.large
                };
                // A gap is drawn as blank cells like any other character, so a
                // font without a space would leave a hole rather than a gap. A
                // rule draws dashes instead, and its label is drawn from the
                // same alphabet as the rule, with a blank each side of it.
                if span.gap {
                    let (fill, spaced) = if span.rule {
                        (
                            '-',
                            if span.label.is_empty() {
                                None
                            } else {
                                Some(' ')
                            },
                        )
                    } else {
                        (' ', None)
                    };
                    let written = std::iter::once(fill)
                        .chain(spaced)
                        .chain(span.label.chars());
                    for c in written {
                        if !set.contains(&c) {
                            out.push(Error::NotInFont(c, file.to_string(), r.cells.to_string()));
                        }
                    }
                    continue;
                }
                let written = span
                    .text
                    .chars()
                    .chain(
                        span.value_aliases
                            .values()
                            .filter(|a| !a.small)
                            .flat_map(|a| a.text.chars()),
                    )
                    .chain(span.replace.values().filter_map(|to| to.chars().next()));
                for c in written {
                    if !set.contains(&c) {
                        out.push(Error::NotInFont(c, file.to_string(), r.cells.to_string()));
                    }
                }
                // A band drawn small is drawn from the small alphabet whatever
                // the piece asks for, and that is the smaller one.
                let banded_small = span
                    .value_aliases
                    .values()
                    .filter(|a| a.small)
                    .flat_map(|a| a.text.chars());
                for c in banded_small {
                    if !chars.small.contains(&c) {
                        out.push(Error::NotInFont(c, file.to_string(), r.cells.to_string()));
                    }
                }
            }
        }
    }
}

/// What typed characters glass with a glyph table cannot draw.
///
/// The same check a text grid has, for the UFC and the DED, but a caution
/// rather than a refusal: the profile loads and the field is flagged, because
/// it may still draw and that is the user's call. A character the table lacks
/// is a dark cell on the panel with nothing to say why. What is
/// checked is what the user wrote, the characters typed into a piece, an
/// alias band's text and what a `replace` turns a character into, since what
/// a signal sends is not known until it sends it.
///
/// A character only has to be drawable on one of the field's cells. Where it
/// lands depends on what the readings beside it send, and the UFC mixes cell
/// shapes within one field, so anything stricter would refuse a field that
/// works. On the DED every cell is the same shape, so it is exact there.
///
/// A field of one cell draws its whole value as one glyph, the way a comm
/// channel is `" 2"` rather than a blank and a 2, so there a piece's text is
/// checked whole. A `replace` there rewrites part of a value only the module
/// knows, and is left alone.
fn glyph_problems(r: &Readout, display: &Display, out: &mut Vec<Error>) {
    if r.divider || display.glyphs.is_empty() {
        return;
    }
    let cells: Vec<&Cell> = r.cells.cells().filter_map(|i| display.cell(i)).collect();
    if cells.is_empty() {
        return;
    }
    let drawn = |value: &str| cells.iter().any(|c| display.glyph(c, value).is_some());
    let mut refuse = |value: String| {
        let e = Error::NotInGlyphs(value, r.display.clone(), r.cells.to_string());
        if !out.iter().any(|o| o.to_string() == e.to_string()) {
            out.push(e);
        }
    };
    for span in r.content.iter().filter(|s| !s.gap) {
        let typed = std::iter::once(span.text.as_str())
            .chain(span.value_aliases.values().map(|a| a.text.as_str()));
        if cells.len() == 1 {
            for value in typed.filter(|v| !v.trim().is_empty()) {
                if !drawn(value) {
                    refuse(value.to_string());
                }
            }
            continue;
        }
        let replaced = span.replace.values().filter_map(|to| to.chars().next());
        for c in typed.flat_map(str::chars).chain(replaced) {
            if !c.is_whitespace() && !drawn(&c.to_string()) {
                refuse(c.to_string());
            }
        }
    }
}

/// What a dial's conversions can be wrong about.
///
/// Two ways of converting one piece is refused, because neither can be said to
/// win without a rule nobody would guess. So is a stretch that ends before it
/// starts: the editor never writes one, so it is a typing slip in a file.
///
/// The rest are cautions, for the same reason two bands are: the arithmetic
/// settles each of them the same way every time, and refusing would take the
/// whole profile dark over one dial. Counts no stretch claims are the one worth
/// saying most, because they are how a half finished table looks, and the
/// editor offers a stretch for them.
impl StoredSignal {
    /// What this signal can be wrong about in itself, wherever it is drawn.
    ///
    /// A term is held to what a reading is: a range on characters is a
    /// caution, a conversion that ends before it starts is refused. A colour
    /// on a conversion is refused outright, because how the signal draws is
    /// the field's and the frame would never use it.
    pub fn problems(&self, module: &Module) -> Vec<Error> {
        let mut out = Vec::new();
        let name = self.name.trim().to_string();
        if name.is_empty() {
            out.push(Error::StoredUnnamed);
        }
        if self.is_lamp() {
            if !self.terms.is_empty() || self.total != Total::default() {
                out.push(Error::StoredTwoKinds(name.clone()));
            }
            self.condition_problems(&name, &mut out);
            return out;
        }
        if self.terms.is_empty() {
            out.push(Error::StoredWithoutTerms(name.clone()));
        }
        let mut unfinished = false;
        // A term up to the last that adds goes into a total, so it has to be
        // a number; one after it is only laid beside.
        let last_add = self.terms.iter().rposition(Term::adds);
        for (i, term) in self.terms.iter().enumerate() {
            let span = &term.0;
            let totalled = last_add.is_some_and(|last| i <= last);
            if span
                .conversions
                .iter()
                .any(|c| c.colour.is_some() || c.small)
            {
                out.push(Error::StoredTermStyled(name.clone()));
            }
            if term.is_text() {
                let odd: String = span
                    .text
                    .chars()
                    .filter(|c| !stored::is_number_symbol(*c))
                    .collect();
                if !odd.is_empty() {
                    out.push(Error::StoredTermNotNumber(name.clone(), odd));
                } else if term.adds() && span.text.trim().parse::<f64>().is_err() {
                    out.push(Error::StoredSumPartNotNumber(
                        name.clone(),
                        span.text.clone(),
                    ));
                }
                continue;
            }
            if span.source.is_empty() {
                if !unfinished {
                    unfinished = true;
                    out.push(Error::StoredTermUnfinished(name.clone()));
                }
                continue;
            }
            // A signal this DCS-BIOS lacks is flagged where it is drawn, as
            // any missing signal is.
            let Some(output) = module.signal(&span.source).and_then(|s| s.primary()) else {
                continue;
            };
            if output.r#type == "string" {
                if totalled {
                    out.push(Error::StoredSumOfText(name.clone(), span.source.clone()));
                } else if span.shapes_a_number() {
                    out.push(Error::RangeOnText(span.source.clone()));
                }
            } else {
                conversion_problems(span, output.number_max(), &mut out);
            }
        }
        out
    }

    /// What lamp conditions can be wrong about, the checks a lamp's own get.
    /// A signal this DCS-BIOS lacks is flagged on each lamp it drives.
    fn condition_problems(&self, name: &str, out: &mut Vec<Error>) {
        if !self.conditions.is_empty() && !self.any_of.is_empty() {
            out.push(Error::StoredConditionsWithAnyOf(name.to_string()));
        }
        if self.any_of.iter().any(|b| b.conditions.is_empty()) {
            out.push(Error::StoredEmptyBranch(name.to_string()));
        }
        if self.pick != Pick::Brightest && self.any_of.is_empty() {
            out.push(Error::StoredPickWithoutAlternatives(name.to_string()));
        }
        if self.sources().any(str::is_empty) {
            out.push(Error::StoredUnfinishedCondition(name.to_string()));
        }
    }

    /// The widest this can ever read, in characters, or None where a term
    /// reads characters with no length DCS-BIOS declares.
    ///
    /// A term that adds replaces everything before it with one total, so the
    /// width starts again there: the lowest and highest the terms so far draw
    /// are added to this term's, and the total measured as a reading running
    /// between them is, wrap and all.
    pub fn widest(&self, module: &Module) -> Option<usize> {
        let mut width = 0;
        // The terms so far drawn at their lowest and at their highest, for a
        // total that takes them in. Characters with no number add nothing.
        let (mut low, mut high) = (String::new(), String::new());
        for term in &self.terms {
            let span = &term.0;
            let output = module.signal(&span.source).and_then(|s| s.primary());
            let number_max = output
                .filter(|o| o.r#type != "string")
                .map(|o| o.number_max());
            if term.adds() {
                // Typed numbers and every DCS-BIOS number have known ends, so
                // a total's width is always known.
                let [a, b] = if term.is_text() {
                    let n = span.text.trim().parse::<f64>().unwrap_or(0.0);
                    [n, n]
                } else {
                    span.settled_range(number_max.unwrap_or(0))
                };
                let so_far = |t: &str| stored::number_in(t).unwrap_or(0.0);
                let (x, y) = (so_far(&low), so_far(&high));
                let places = stored::places_in(&low)
                    .max(stored::places_in(&high))
                    .max(term.places());
                let total = Span {
                    reads: Some([x.min(y) + a, x.max(y) + b]),
                    ..self.total.shape(places)
                };
                width = total.number_width(u16::MAX);
                let [lo, hi] = total.settled_range(u16::MAX);
                low = total.settled_text(lo);
                high = total.settled_text(hi);
                continue;
            }
            if term.is_text() {
                low.push_str(&span.fit_text(&span.text));
                high.push_str(&span.fit_text(&span.text));
            } else if let Some(max) = number_max {
                let [lo, hi] = span.settled_range(max);
                low.push_str(&span.fit_text(&span.settled_text(lo)));
                high.push_str(&span.fit_text(&span.settled_text(hi)));
            }
            if span.width > 0 {
                width += span.width;
                continue;
            }
            if term.is_text() {
                width += span.text.chars().count();
                continue;
            }
            let Some(output) = output else {
                continue;
            };
            width += span.widest(output.max_length.map(usize::from), number_max)?;
        }
        Some(width)
    }

    /// How close a reading has to be to a band's edge to count as inside it:
    /// half the last place it shows, which is where the characters end.
    ///
    /// The places are counted from the last decimal point: a term's own, or
    /// one typed as a part between two drums, after which every digit a later
    /// term shows is one more place. A term that may grow is counted at the
    /// fewest it shows, so a band is never held to finer than it can be. A
    /// total is drawn to the most places either side of it shows.
    pub fn tolerance(&self) -> f64 {
        let mut places: Option<usize> = None;
        for term in &self.terms {
            let span = &term.0;
            if term.adds() {
                let shown = places.unwrap_or(0).max(usize::from(term.places()));
                places = (shown > 0).then_some(shown);
            } else if term.is_text() {
                places = match span.text.rsplit_once('.') {
                    Some((_, after)) => Some(after.chars().count()),
                    None => places.map(|p| p + span.text.chars().count()),
                };
            } else if span.decimals > 0 {
                places = Some(usize::from(span.decimals));
            } else if let Some(p) = places {
                let shown = if span.width > 0 {
                    span.width
                } else {
                    usize::from(span.digits).max(1)
                };
                places = Some(p + shown);
            }
        }
        let places = i32::try_from(places.unwrap_or(0)).unwrap_or(i32::MAX);
        10f64.powi(-places) / 2.0
    }
}

/// Two cases of a switch claiming one reading, which settles on the lower.
/// Returns the cases' bands, `else` left out, for the checks that follow.
fn case_overlaps<'a>(span: &'a Span, out: &mut Vec<Error>) -> Vec<&'a ValueBand> {
    let bands: Vec<&ValueBand> = span
        .cases
        .0
        .iter()
        .filter_map(|c| match &c.when {
            CaseKey::Band(b) => Some(b),
            CaseKey::Else => None,
        })
        .collect();
    for (i, a) in bands.iter().enumerate() {
        for b in &bands[i + 1..] {
            if a.overlaps(b, 0.0) {
                out.push(Error::SwitchCasesOverlap(
                    a.to_string(),
                    b.to_string(),
                    span.switch_name(),
                ));
            }
        }
    }
    bands
}

fn conversion_problems(span: &Span, max: u16, out: &mut Vec<Error>) {
    if span.conversions.is_empty() {
        return;
    }
    let source = &span.source;
    if span.reads.is_some() {
        out.push(Error::ReadsAndConversions(source.clone()));
    }
    let named = |c: &Conversion| format!("{} to {}", c.raw[0], c.raw[1]);
    let mut backwards = false;
    for c in &span.conversions {
        if c.raw[1] < c.raw[0] {
            out.push(Error::ConversionBackwards(
                source.clone(),
                c.raw[0],
                c.raw[1],
            ));
            backwards = true;
        } else if c.raw[1] > max {
            out.push(Error::ConversionPastMax(source.clone(), named(c), max));
        }
    }
    // Overlaps and gaps are measured between stretches that make sense.
    if backwards {
        return;
    }
    for (i, a) in span.conversions.iter().enumerate() {
        for b in &span.conversions[i + 1..] {
            if a.raw[0] <= b.raw[1] && b.raw[0] <= a.raw[1] {
                out.push(Error::ConversionsOverlap(
                    source.clone(),
                    named(a),
                    named(b),
                ));
            }
        }
    }
    let gaps = span.unconverted(max);
    if !gaps.is_empty() {
        let runs: Vec<String> = gaps.iter().map(|[a, b]| format!("{a} to {b}")).collect();
        out.push(Error::Unconverted(source.clone(), runs.join(", ")));
    }
}

/// What a reading's alias bands can be wrong about.
///
/// Overlaps are refused. Two bands claiming one reading would make what gets
/// drawn depend on the order they happen to be held in, and a reading draws
/// one thing, the way a cell has one field.
///
/// A band outside everything the face reads is only a caution: it draws
/// nothing rather than drawing something wrong. It is worth saying because the
/// likeliest way to write one is to band a converted face in the raw counts
/// DCS-BIOS sends, and that mistake is otherwise silent.
///
/// `name` is what the messages call the reading: its signal, or the stored
/// signal it draws. `face` is what the face reads end to end, where that is
/// known; a stored signal's characters can be anything, so its bands are not
/// held to one.
fn band_problems(span: &Span, name: &str, face: Option<[f64; 2]>, tol: f64, out: &mut Vec<Error>) {
    if span.value_aliases.is_empty() {
        return;
    }
    // A band showing the reading is there for its style, so one with
    // characters as well is two answers, and one with no style does nothing.
    // Refused like any piece of unfinished work, rather than drawn one way.
    for (band, drawn) in &span.value_aliases {
        if !drawn.reading {
            continue;
        }
        if !drawn.text.is_empty() {
            out.push(Error::AliasReadingAndText(
                band.to_string(),
                name.to_string(),
                drawn.text.clone(),
            ));
        } else if drawn.colour.is_none() && !drawn.inverse && !drawn.small {
            out.push(Error::AliasReadingUnstyled(
                band.to_string(),
                name.to_string(),
            ));
        }
    }
    let bands: Vec<&ValueBand> = span.value_aliases.keys().collect();
    for (i, a) in bands.iter().enumerate() {
        for b in &bands[i + 1..] {
            if a.overlaps(b, tol) {
                out.push(Error::AliasBandsOverlap(
                    a.to_string(),
                    b.to_string(),
                    name.to_string(),
                ));
            }
        }
    }
    let Some([low, high]) = face else {
        return;
    };
    let (lo, hi) = (low.min(high), low.max(high));
    for band in bands {
        if band.highest() < lo - tol || band.lowest() > hi + tol {
            out.push(Error::AliasBandUnreachable(
                band.to_string(),
                name.to_string(),
                low.to_string(),
                high.to_string(),
            ));
        }
    }
}

/// Order bindings by device, then part, then hardware index, and say whether
/// that changed anything.
///
/// Devices sort by the name the editor shows, so the file reads in the same
/// order as the window. Within a device, parts keep the order the inventory
/// declares them in, which groups a physical panel together: the UFC and the
/// HUD beneath it are one device with two parts, and interleaving their lamps
/// by index alone would split each panel in half. Within a part, lamps keep
/// index order, because that is how they sit on the panel; sorting those by
/// name would scatter a gear indicator away from the rest of the gear.
///
/// A device the inventory does not know sorts last rather than being dropped.
/// That is a panel the user has unplugged, not a mistake to tidy away.
fn sort_bindings(bindings: &mut [Binding], devices: &DeviceInventory) -> bool {
    let key = |b: &Binding| {
        let device = devices.device(&b.device);
        let label = device
            .map(|d| d.display_name.to_lowercase())
            .unwrap_or_else(|| format!("~{}", b.device.to_lowercase()));
        let (part, index) = device
            .and_then(|d| {
                d.parts.iter().enumerate().find_map(|(n, p)| {
                    p.leds
                        .iter()
                        .find(|l| l.name == b.led)
                        .map(|l| (n, l.index))
                })
            })
            .unwrap_or((usize::MAX, u8::MAX));
        (label, part, index, b.led.to_lowercase())
    };
    let was: Vec<(String, String)> = bindings
        .iter()
        .map(|b| (b.device.clone(), b.led.clone()))
        .collect();
    bindings.sort_by_key(key);
    was != bindings
        .iter()
        .map(|b| (b.device.clone(), b.led.clone()))
        .collect::<Vec<_>>()
}

// ------------------------------------------------------------- shipped copies

/// Shipped profiles, and the folder the user actually edits.
///
/// Profiles ship as a product rather than a sample, so they are copied into the
/// active folder rather than consulted as a second layer at load time. One
/// folder is in use, which means what a user sees in it is what runs: nothing is
/// shadowed and no lookup order has to be explained.
///
/// Seeding only ever adds, and a profile the user has is theirs. An update may
/// still correct a field they never touched, which is what the [`BASE`] copy is
/// for: the shipped default as it was last merged into that file, so a field
/// can be told apart from one somebody edited. Everything else is left alone,
/// and [`reset_to_default`] remains the only path that overwrites wholesale.
pub struct Profiles {
    pub defaults: PathBuf,
    pub active: PathBuf,
}

/// The file in the active folder naming the version that last reconciled it.
///
/// Not `.json`, so every path that walks the folder for profiles skips it.
const UPDATED: &str = ".updated";

/// The folder in an active folder holding, for each shipped file, the shipped
/// default as it was last seeded or merged in there.
///
/// One per user file rather than one per release, so a user who skipped
/// releases is compared against what they were actually given, not against
/// the release before this one. A row still matching it is ours to move on;
/// anything else is theirs. It holds the shipped file, never the merged
/// result, so a row the user kept still differs from it next time.
///
/// A folder, not `.json`, so every path that walks the active folder skips it.
pub(crate) const BASE: &str = ".base";

/// Record the shipped file `from` as the base of `name` in `active`.
pub(crate) fn keep_base(active: &Path, from: &Path, name: &str) -> Result<()> {
    let dir = active.join(BASE);
    std::fs::create_dir_all(&dir)?;
    std::fs::copy(from, dir.join(name))?;
    Ok(())
}

/// What reconciling one profile against a new release came to.
#[derive(Default)]
pub(crate) struct FieldWork {
    pub(crate) added: usize,
    pub(crate) updated: usize,
    pub(crate) removed: usize,
    lamps: usize,
    settings: usize,
    slots: usize,
}

impl FieldWork {
    fn nothing(&self) -> bool {
        self.added == 0
            && self.updated == 0
            && self.removed == 0
            && self.lamps == 0
            && self.settings == 0
            && self.slots == 0
    }
}

/// What identifies a field across two versions of a default.
///
/// The cells are part of it, so a field that moved reads as the old one gone
/// and a new one arriving. That is what stops a moved field being drawn twice.
fn field_key(r: &Readout) -> (String, String, String) {
    (r.device.clone(), r.display.clone(), r.cells.to_string())
}

fn at<'a>(list: &'a [Readout], key: &(String, String, String)) -> Option<&'a Readout> {
    list.iter().find(|r| &field_key(r) == key)
}

/// Whether two fields say the same thing.
///
/// Compared as values rather than text: `replace` and `aliases` are hash maps
/// and their key order on disk is arbitrary, and a field of one piece is
/// written flat while a chain is written as an array. Both sides go through
/// the same types first, so neither difference is mistaken for an edit.
fn same_field(a: &Readout, b: &Readout) -> bool {
    match (serde_json::to_value(a), serde_json::to_value(b)) {
        (Ok(x), Ok(y)) => x == y,
        _ => false,
    }
}

/// Bring one profile's fields up to what the default now ships, keeping
/// anything the user has made their own.
///
/// `was` is the file's base, the default last merged into it, and is the
/// whole basis for telling those apart. Five cases, and the last one is the
/// reason this needs a base at all:
///
/// * still what we shipped, and still shipped: take the new one
/// * still what we shipped, no longer shipped: take it out
/// * changed from what we shipped: leave it, it is theirs
/// * missing, and we never shipped it: add it
/// * missing, and we did ship it: leave it missing, they deleted it
///
/// With no snapshot the first, second and last collapse into "add what does
/// not clash", which is where this started and is still the safe answer.
fn reconcile_fields(profile: &mut Profile, shipped: &[Readout], was: &[Readout]) -> FieldWork {
    reconcile_field_list(&mut profile.readouts, shipped, was)
}

/// [`reconcile_fields`] on any list of fields: a profile's own, or a page's.
pub(crate) fn reconcile_field_list(
    fields: &mut Vec<Readout>,
    shipped: &[Readout],
    was: &[Readout],
) -> FieldWork {
    let mut work = FieldWork::default();

    let mut kept: Vec<Readout> = Vec::with_capacity(fields.len());
    for r in std::mem::take(fields) {
        let key = field_key(&r);
        let Some(before) = at(was, &key) else {
            kept.push(r);
            continue;
        };
        if !same_field(&r, before) {
            // Theirs, and it stays theirs, whole. A setting introduced after
            // they edited it needs nothing written here: every key on a field
            // is optional and absent means its default, so a row from before
            // a setting existed already reads as that setting turned off.
            // That is the only sensible value for it, because the row was
            // built without it and looked right.
            //
            // Filling the key in instead would mean deciding, from the JSON
            // alone, which keys are new to a field and which ones the default
            // has merely started setting. Those look identical, so a colour or
            // a rounding the new default chose would land on a row the user
            // owns, which is the one thing this promises not to do.
            kept.push(r);
            continue;
        }
        match at(shipped, &key) {
            Some(now) => {
                if !same_field(now, before) {
                    work.updated += 1;
                }
                kept.push(now.clone());
            }
            None => work.removed += 1,
        }
    }
    *fields = kept;

    for r in shipped {
        // Shipped before and not here now is a field the user took out, and
        // taking one out is as much a decision as editing one.
        if at(was, &field_key(r)).is_some() {
            continue;
        }
        // Otherwise it is new, and lands only where it cannot collide: the
        // user may have claimed those cells, and a suggestion does not
        // outrank that.
        let clash = fields
            .iter()
            .any(|o| o.device == r.device && o.display == r.display && o.cells.overlaps(&r.cells));
        if clash {
            continue;
        }
        fields.push(r.clone());
        work.added += 1;
    }

    work
}

/// Whether two values say the same thing, compared as JSON for the same
/// reason [`same_field`] is.
fn same_value<T: Serialize>(a: &T, b: &T) -> bool {
    match (serde_json::to_value(a), serde_json::to_value(b)) {
        (Ok(x), Ok(y)) => x == y,
        _ => false,
    }
}

/// Bring lamp rows still as the base has them up to the new default.
///
/// The field rule, narrowed to what lamps can do: a lamp is hardware, so its
/// row is never added or removed here (new hardware is added on every start
/// regardless). A row identical to what `was` held is ours to replace; one
/// that differs, or one `was` never had, is the user's and stays.
fn reconcile_lamps(profile: &mut Profile, shipped: &[Binding], was: &[Binding]) -> usize {
    let key = |b: &Binding| (b.device.clone(), b.led.clone());
    let was: HashMap<_, _> = was.iter().map(|b| (key(b), b)).collect();
    let now: HashMap<_, _> = shipped.iter().map(|b| (key(b), b)).collect();
    let mut changed = 0;
    for b in &mut profile.bindings {
        let k = key(b);
        let (Some(before), Some(after)) = (was.get(&k), now.get(&k)) else {
            continue;
        };
        if same_value(&*b, *before) && !same_value(*after, *before) {
            *b = (*after).clone();
            changed += 1;
        }
    }
    changed
}

/// Bring the profile's own settings up to the new release, one entry at a
/// time: the font, the throttle's and the stick's haptics, each device's
/// `follows`, and whether each device is disabled.
///
/// Each is the user's once it differs from what `was` said, and ours while it
/// does not. Taken entry by entry rather than as a whole map, so pointing one
/// MFD at another does not freeze the MCDU's entry the release changed.
///
/// These travel with the rows and fields reconciled beside them: a release
/// that adds MCDU fields to an aircraft with no CDU of its own also names the
/// font they are drawn in, and fields merged without it leave a profile the
/// daemon refuses to load at all.
fn reconcile_settings(profile: &mut Profile, shipped: &Profile, was: &Profile) -> usize {
    let mut changed = 0;

    if profile.font == was.font && shipped.font != was.font {
        profile.font = shipped.font.clone();
        changed += 1;
    }

    // Read before either is set: a stick that plays what the throttle does is
    // written as nothing, so both are compared by what they play.
    for grip in GripKind::ALL {
        let (before, after) = (was.haptics.choice(grip), shipped.haptics.choice(grip));
        if profile.haptics.choice(grip) == before && after != before {
            profile.haptics.set(grip, after.clone());
            changed += 1;
        }
    }
    if profile.haptics.fixed_gear != shipped.haptics.fixed_gear {
        profile.haptics.fixed_gear = shipped.haptics.fixed_gear;
        changed += 1;
    }

    let followers: BTreeSet<&String> = was.follows.keys().chain(shipped.follows.keys()).collect();
    for device in followers {
        let (before, after) = (was.follows.get(device), shipped.follows.get(device));
        if profile.follows.get(device) != before || after == before {
            continue;
        }
        match after {
            Some(source) => profile.follows.insert(device.clone(), source.clone()),
            None => profile.follows.remove(device),
        };
        changed += 1;
    }

    let has = |list: &[String], d: &String| list.contains(d);
    let mut devices: Vec<&String> = Vec::new();
    for d in was.disabled_devices.iter().chain(&shipped.disabled_devices) {
        if !devices.contains(&d) {
            devices.push(d);
        }
    }
    for device in devices {
        let (before, after) = (
            has(&was.disabled_devices, device),
            has(&shipped.disabled_devices, device),
        );
        if has(&profile.disabled_devices, device) != before || after == before {
            continue;
        }
        if after {
            profile.disabled_devices.push(device.clone());
        } else {
            profile.disabled_devices.retain(|d| d != device);
        }
        changed += 1;
    }

    changed
}

/// Bring each device's page slots still as the base has them up to the new
/// default, a slot at a time, keyed on device and slot number, with
/// `start` as one more.
///
/// The field rule again: a slot as `was` had it is ours to replace, and one
/// that differs is the user's. Deleting a page empties its slots, which is a
/// change, so a slot the user emptied that way is never put back. A device the
/// profile has no entry for reads as empty slots, which is what it shows.
///
/// The count is whatever the shipped profile has, which `validate` holds to
/// the device's page keys, so the device map is not needed here.
fn reconcile_slots(profile: &mut Profile, shipped: &Profile, was: &Profile) -> usize {
    let mut changed = 0;
    let devices: BTreeSet<String> = was
        .screens
        .keys()
        .chain(shipped.screens.keys())
        .cloned()
        .collect();
    for device in devices {
        let empty = PageSlots::default();
        let before = was.screens.get(&device).unwrap_or(&empty);
        let after = shipped.screens.get(&device).unwrap_or(&empty);
        let mut mine = profile.screens.get(&device).cloned().unwrap_or_default();
        // The shipped count wins; a device the release dropped keeps the
        // user's, then the base's.
        let len = [after.slots.len(), mine.slots.len(), before.slots.len()]
            .into_iter()
            .find(|&l| l > 0)
            .unwrap_or(0);
        let mut touched = false;
        let n = before.slots.len().max(after.slots.len());
        mine.slots.resize(n.max(mine.slots.len()), None);
        for i in 0..n {
            let (b, a) = (
                before.slots.get(i).cloned().flatten(),
                after.slots.get(i).cloned().flatten(),
            );
            if mine.slots[i] == b && a != b {
                mine.slots[i] = a;
                changed += 1;
                touched = true;
            }
        }
        if mine.start == before.start && after.start != before.start {
            mine.start = after.start;
            changed += 1;
            touched = true;
        }
        if !touched {
            continue;
        }
        mine.slots.resize(len, None);
        mine.settle_start();
        if mine.filled().next().is_none() {
            profile.screens.remove(&device);
        } else {
            profile.screens.insert(device, mine);
        }
    }
    changed
}

/// The file name, without `.json`, for a profile named after `name`.
///
/// Lowercase, with each run of anything else collapsed to one dash and none at
/// either end: `A-10C_2` becomes `a-10c-2`, `F/A-18C Hornet` `f-a-18c-hornet`.
/// The one rule for every generated profile, whether the daemon names it after
/// the aircraft it saw, the editor after the module, or a copy after its name.
/// Two rules had drifted apart once, so there is one.
///
/// Empty for a name with nothing alphanumeric in it, which callers must refuse
/// rather than write `.json`.
pub fn file_stem(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_matches('-').to_string()
}

/// What DCS-BIOS reports as the aircraft when the player has none of their
/// own: it takes the name from `LoGetSelfData()` and falls back to this when
/// that returns nothing, logging "unloaded aircraft". Not an unsupported
/// module, which is reported under its real name, and not the main menu,
/// where nothing is exported at all. DCS-BIOS files it under its FC3 module
/// only because that is where its extras go.
pub const NO_AIRCRAFT: &str = "NONE";

/// The name to give a profile made for `aircraft`, for a person to read.
///
/// The aircraft name itself, except [`NO_AIRCRAFT`], which reads as a mistake
/// in a profile list. File names follow from this through [`file_stem`].
pub fn profile_name_for(aircraft: &str) -> &str {
    if aircraft == NO_AIRCRAFT {
        "No aircraft"
    } else {
        aircraft
    }
}

/// Aircraft grouped by the shipped default that lists them.
///
/// Two aircraft in one family can share a profile: one of them can be handed
/// to a profile flying the other. An aircraft no default lists is grouped by
/// its module, since nothing has said its module's aircraft differ.
pub struct Families(HashMap<String, String>);

impl Families {
    /// The family `aircraft` belongs to, on a profile reading `module`.
    pub fn of(&self, aircraft: &str, module: &str) -> String {
        match self.0.get(aircraft) {
            Some(file) => file.clone(),
            None => format!("module {module}"),
        }
    }

    /// Whether `aircraft` could join `target`: it reads the same module and
    /// already flies an aircraft of the same family.
    pub fn fits(&self, aircraft: &str, module: &str, target: &Profile) -> bool {
        let family = self.of(aircraft, module);
        target.module == module
            && target
                .aircraft
                .iter()
                .any(|a| self.of(a, &target.module) == family)
    }
}

impl Profiles {
    pub fn new(defaults: impl Into<PathBuf>, active: impl Into<PathBuf>) -> Self {
        Profiles {
            defaults: defaults.into(),
            active: active.into(),
        }
    }

    /// The version that last reconciled the active folder, if it says.
    fn last_update(&self) -> Option<String> {
        std::fs::read_to_string(self.active.join(UPDATED))
            .ok()
            .map(|s| s.trim().to_string())
    }

    /// The shipped default last merged into this profile: its [`BASE`] copy,
    /// or nothing for a file last merged by beta.012 or earlier, before base
    /// copies, which then only gains what is new.
    fn merged_from(&self, name: &str) -> Option<Profile> {
        Profile::load(&self.active.join(BASE).join(name)).ok()
    }

    /// Bring the aircraft a profile flies up to the new release, the way
    /// [`reconcile_settings`] does its settings: ours while the list is still
    /// the one `was` shipped, and the user's once it differs. Returns what it
    /// did, as phrases for the update notes, and whether it gave any aircraft
    /// up, which is what [`merge_new`](Self::merge_new) seeds again for.
    ///
    /// This is how a profile is split. DCS-BIOS can report two variants under
    /// one module that want different signals for the same lamp, and the
    /// answer is a shipped profile each. An aircraft the release moves to
    /// another shipped profile is dropped here, and [`seed`](Self::seed) then
    /// brings that profile in, since nothing claims the aircraft any more.
    /// The new profile comes as shipped: edits the user made while the
    /// variants shared a profile stay with this one.
    ///
    /// An aircraft the release adds is taken on only where no other profile
    /// flies it, so a merge never leaves one aircraft claimed twice. One
    /// dropped without going anywhere is kept, since dropping it would leave
    /// it with no profile at all.
    ///
    /// A list the user changed is left as it is, and the notes say what the
    /// release would have moved, so they know a reset would bring the split.
    fn reconcile_aircraft(
        &self,
        name: &str,
        profile: &mut Profile,
        shipped: &Profile,
        was: &Profile,
    ) -> (Vec<String>, bool) {
        let set = |a: &[String]| a.iter().cloned().collect::<BTreeSet<String>>();
        let (mine, before, after) = (
            set(&profile.aircraft),
            set(&was.aircraft),
            set(&shipped.aircraft),
        );
        if before == after {
            return (Vec::new(), false);
        }
        let families = self.families();
        let moved: Vec<(String, String)> = before
            .difference(&after)
            .filter_map(|a| {
                families
                    .0
                    .get(a)
                    .filter(|f| f.as_str() != name)
                    .map(|f| (a.clone(), f.clone()))
            })
            .collect();
        let listed = |pairs: &[(String, String)]| {
            pairs
                .iter()
                .map(|(a, f)| format!("{a} to {f}"))
                .collect::<Vec<_>>()
                .join(", ")
        };
        if mine != before {
            if moved.is_empty() {
                return (Vec::new(), false);
            }
            return (
                vec![format!(
                    "kept your own aircraft list, where this release moves {}; reset the profile to take the split",
                    listed(&moved)
                )],
                false,
            );
        }
        let claimed = self.claimed_except(Some(name));
        let joined: Vec<String> = after
            .difference(&before)
            .filter(|a| !claimed.contains_key(*a))
            .cloned()
            .collect();
        let mut kept = profile.aircraft.clone();
        kept.retain(|a| !moved.iter().any(|(m, _)| m == a));
        kept.extend(joined.iter().cloned());
        if kept.is_empty() || (moved.is_empty() && joined.is_empty()) {
            return (Vec::new(), false);
        }
        profile.aircraft = kept;
        let mut what = Vec::new();
        if !moved.is_empty() {
            what.push(format!("moved {}", listed(&moved)));
        }
        if !joined.is_empty() {
            what.push(format!("now also flies {}", joined.join(", ")));
        }
        (what, !moved.is_empty())
    }

    /// Every aircraft an active profile already claims, with the name of the
    /// profile that claims it.
    ///
    /// Two profiles for one aircraft is the conflict worth preventing, not two
    /// on one module: the F/A-18C and F/A-18E profiles share a module and
    /// claim different aircraft, which is fine. A profile that will not parse
    /// claims nothing, since it cannot be loaded to fly either.
    pub fn claimed_aircraft(&self) -> HashMap<String, String> {
        self.claimed_except(None)
    }

    /// Whether an active profile other than `file` is already called `name`.
    ///
    /// The name is the only thing that identifies a profile to the user: the
    /// file name is never shown, and never changes once written. Two profiles
    /// reading the same in the list cannot be told apart, and the one wanted
    /// is a guess. Compared without case or surrounding space, because that is
    /// how a user reads two names as the same.
    pub fn name_taken(&self, file: &str, name: &str) -> Option<String> {
        self.name_taken_except(&[file], name)
    }

    /// [`name_taken`](Self::name_taken), leaving out every file in `skip`: the
    /// ones about to be deleted, whose names are free to reuse.
    pub fn name_taken_except(&self, skip: &[&str], name: &str) -> Option<String> {
        let wanted = name.trim().to_lowercase();
        let entries = std::fs::read_dir(&self.active).ok()?;
        let mut paths: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("json"))
            .filter(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .is_none_or(|n| !skip.contains(&n))
            })
            .collect();
        paths.sort();
        paths.into_iter().find_map(|path| {
            let p = Profile::load(&path).ok()?;
            (p.name.trim().to_lowercase() == wanted).then_some(p.name)
        })
    }

    /// [`claimed_aircraft`](Self::claimed_aircraft), leaving out the claims of
    /// one file, for asking what a profile could take back without counting
    /// its own.
    pub fn claimed_except(&self, file: Option<&str>) -> HashMap<String, String> {
        let mut out = HashMap::new();
        let Ok(entries) = std::fs::read_dir(&self.active) else {
            return out;
        };
        let mut paths: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("json"))
            .filter(|p| file.is_none() || p.file_name().and_then(|n| n.to_str()) != file)
            .collect();
        // In file name order, which is the order the daemon loads them in, so
        // an aircraft claimed twice is named after the profile that wins.
        paths.sort();
        for path in paths {
            if let Ok(p) = Profile::load(&path) {
                for a in &p.aircraft {
                    out.entry(a.clone()).or_insert_with(|| p.name.clone());
                }
            }
        }
        out
    }

    /// Copy in every default the active folder does not already have, returning
    /// a line for each one copied. Creates the active folder if it is missing.
    ///
    /// Safe to run on every start, which is the point: install, update and a
    /// user who deleted the folder all take the same path.
    ///
    /// A default comes in only for the aircraft no profile already claims. The
    /// file name is not the claim, the aircraft is: a user who deleted a
    /// shipped profile after moving its aircraft elsewhere, or an update that
    /// ships a default for an aircraft the user already set up themselves,
    /// would otherwise end with two profiles for one aircraft and the daemon
    /// flying whichever sorts first. One with nothing left to claim is skipped.
    pub fn seed(&self) -> Result<Vec<String>> {
        if !self.defaults.is_dir() {
            return Ok(Vec::new());
        }
        std::fs::create_dir_all(&self.active)?;
        let mut claimed = self.claimed_aircraft();
        let mut defaults: Vec<PathBuf> = std::fs::read_dir(&self.defaults)?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("json"))
            .collect();
        defaults.sort();
        let mut copied = Vec::new();
        for from in defaults {
            let Some(name) = from.file_name().map(|n| n.to_string_lossy().into_owned()) else {
                continue;
            };
            let to = self.active.join(&name);
            if to.exists() {
                continue;
            }
            // A default that will not parse is our fault, not the user's, and
            // copying it is how the daemon gets to say what is wrong with it.
            let Ok(mut profile) = Profile::load(&from) else {
                std::fs::copy(&from, &to)?;
                keep_base(&self.active, &from, &name)?;
                copied.push(name);
                continue;
            };
            let (free, taken): (Vec<String>, Vec<String>) = profile
                .aircraft
                .iter()
                .cloned()
                .partition(|a| !claimed.contains_key(a));
            if free.is_empty() {
                continue;
            }
            // The shipped file is the base even when some of its aircraft
            // stayed behind: a list short of what shipped is a decision made
            // here, so it reads as the user's and is not refilled.
            if taken.is_empty() {
                std::fs::copy(&from, &to)?;
                keep_base(&self.active, &from, &name)?;
                copied.push(name);
            } else {
                profile.aircraft = free;
                profile.save(&to)?;
                keep_base(&self.active, &from, &name)?;
                copied.push(format!(
                    "{name} without {}, which another profile has",
                    taken.join(", ")
                ));
            }
            for a in &profile.aircraft {
                claimed.insert(a.clone(), profile.name.clone());
            }
        }
        Ok(copied)
    }

    /// Which aircraft belong together, as the shipped defaults group them.
    ///
    /// Sharing a module is not enough to share a profile. The F-14 and F-14BU
    /// read one module and ship apart because their screens differ, and "No
    /// aircraft" rides on FC3 without being an FC3 aircraft. Each shipped file
    /// is that decision already made, so it is the grouping; see [`Families`].
    pub fn families(&self) -> Families {
        let mut out = HashMap::new();
        if let Ok(entries) = std::fs::read_dir(&self.defaults) {
            let mut paths: Vec<PathBuf> = entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("json"))
                .collect();
            paths.sort();
            for path in paths {
                let Ok(p) = Profile::load(&path) else {
                    continue;
                };
                let file = path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                for a in p.aircraft {
                    out.entry(a).or_insert_with(|| file.clone());
                }
            }
        }
        Families(out)
    }

    /// True when a shipped default exists for this file name, which is what
    /// decides whether the editor offers a reset button on the row.
    pub fn has_default(&self, file: &str) -> bool {
        self.defaults.join(file).is_file()
    }

    /// Add rows for anything new to every active profile, changing nothing the
    /// user has already decided. Returns a line per profile it touched.
    ///
    /// [`seed`] only helps a profile the user does not have yet. This is the
    /// other half: a user who has flown the Hornet since before we supported
    /// the UFC has a Hornet profile with no UFC in it, and nothing would ever
    /// put one there. Their own file is the one that runs, so a row missing
    /// from it is a lamp they cannot configure at all.
    ///
    /// Two sources, in order. A shipped default may have gained bindings for
    /// hardware it did not cover before, and those are worth having. Anything
    /// still unaccounted for becomes a blank row, because the question the
    /// editor asks is "what should this lamp do", and it cannot ask about a
    /// lamp that is not listed.
    ///
    /// Lamp rows are never touched, in either direction: not rewritten, not
    /// removed, not reordered relative to what they say. A profile whose device
    /// has been unplugged keeps its rows, because unplugging a panel for an
    /// evening is not a decision to discard its configuration.
    ///
    /// Display fields, lamp rows, settings, slots and the aircraft list are the
    /// exception, and only against the file's [`BASE`] copy: a row still
    /// identical to the shipped default last merged in is ours to correct or
    /// retire, and anything else is the user's. See [`reconcile_fields`] for
    /// the five cases. Afterwards the base becomes the default just merged, so
    /// a row the user kept still differs from it at the next release. A file
    /// with no base, one last merged by beta.012 or earlier, has nothing to
    /// judge by: it only gains what is new, and has a base from then on.
    ///
    /// That runs once per `version`, recorded in the active folder, rather than
    /// every start. Otherwise a user who puts a field back the way they liked
    /// it would have it taken away again at the next launch, and every launch
    /// after that. It is skipped entirely where the defaults and the active
    /// folder are one folder, which is a development checkout: there is nothing
    /// to reconcile against and the files are tracked.
    pub fn merge_new(&self, devices: &DeviceInventory, version: &str) -> Result<Vec<String>> {
        if !self.active.is_dir() {
            return Ok(Vec::new());
        }
        // Same folder means a development checkout, where the default and the
        // profile being flown are the same file and correcting one against
        // itself is noise at best.
        let upgrading =
            self.defaults != self.active && self.last_update().as_deref() != Some(version);

        let mut notes = Vec::new();
        let mut released = false;
        let mut files: Vec<PathBuf> = std::fs::read_dir(&self.active)?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("json"))
            .collect();
        files.sort();

        for path in files {
            let Some(name) = path.file_name().map(|n| n.to_string_lossy().into_owned()) else {
                continue;
            };
            // A profile that will not parse is left alone. Rewriting one we do
            // not understand is how an editing mistake becomes data loss.
            let Ok(mut profile) = Profile::load(&path) else {
                continue;
            };
            // Nor is one of another version: the daemon refuses it and says
            // why, and this would only write rows into a file nothing reads.
            if profile.schema_version != SCHEMA_VERSION {
                continue;
            }

            let mut have: std::collections::HashSet<(String, String)> = profile
                .bindings
                .iter()
                .map(|b| (b.device.clone(), b.led.clone()))
                .collect();
            let before = profile.bindings.len();
            let mut from_default = 0usize;
            let mut work = FieldWork::default();
            let mut aircraft = Vec::new();
            let mut rebase = false;

            if let Ok(shipped) = Profile::load(&self.defaults.join(&name)) {
                for b in &shipped.bindings {
                    if have.insert((b.device.clone(), b.led.clone())) {
                        profile.bindings.push(b.clone());
                        from_default += 1;
                    }
                }
                if upgrading {
                    rebase = true;
                    // With no base there is nothing to tell an untouched row
                    // from an edited one, so only fields go on, adding what
                    // does not clash, and lamps and settings stay put.
                    let was = self.merged_from(&name);
                    let fields = was.as_ref().map_or(&[][..], |w| &w.readouts[..]);
                    work = reconcile_fields(&mut profile, &shipped.readouts, fields);
                    if let Some(was) = &was {
                        work.lamps =
                            reconcile_lamps(&mut profile, &shipped.bindings, &was.bindings);
                        work.settings = reconcile_settings(&mut profile, &shipped, was);
                        work.slots = reconcile_slots(&mut profile, &shipped, was);
                        let (what, gave_up) =
                            self.reconcile_aircraft(&name, &mut profile, &shipped, was);
                        aircraft = what;
                        released |= gave_up;
                    }
                }
            }

            // Never the user's boards: their rows live in their own folder
            // (see `user_devices`), and a profile file never names one. In a
            // development checkout this file is a tracked default.
            for device in devices.devices.iter().filter(|d| !d.user) {
                for (_, led) in device.leds() {
                    if have.insert((device.key.clone(), led.name.clone())) {
                        profile.bindings.push(Binding::fresh(&device.key, led));
                    }
                }
            }

            let added = profile.bindings.len() - before;
            let order_changed = sort_bindings(&mut profile.bindings, devices);
            // Field work is counted rather than measured as a change in length:
            // a release that retires one field and adds another nets to zero
            // and would save nothing, and a release that retires two would
            // underflow the subtraction it used to be.
            let changed = added > 0 || !work.nothing() || !aircraft.is_empty() || order_changed;
            if changed {
                profile.save(&path)?;
            }
            // After the save, so a failed one leaves the old base to judge by
            // on the next try, and whether or not this release changed a row.
            if rebase {
                keep_base(&self.active, &self.defaults.join(&name), &name)?;
            }
            if !changed {
                continue;
            }
            let mut what = Vec::new();
            if added > 0 {
                what.push(format!(
                    "added {added} row(s), {from_default} from the shipped default"
                ));
            }
            if work.added > 0 {
                what.push(format!(
                    "added {} display field(s) from the shipped default",
                    work.added
                ));
            }
            if work.updated > 0 {
                what.push(format!(
                    "updated {} unchanged display field(s) to the new default",
                    work.updated
                ));
            }
            if work.removed > 0 {
                what.push(format!(
                    "removed {} display field(s) the default no longer ships",
                    work.removed
                ));
            }
            if work.lamps > 0 {
                what.push(format!(
                    "updated {} unchanged lamp row(s) to the new default",
                    work.lamps
                ));
            }
            if work.settings > 0 {
                what.push(format!(
                    "updated {} unchanged profile setting(s) to the new default",
                    work.settings
                ));
            }
            if work.slots > 0 {
                what.push(format!(
                    "updated {} unchanged page slot(s) to the new default",
                    work.slots
                ));
            }
            what.extend(aircraft);
            match what.is_empty() {
                true => notes.push(format!("{name}: reordered")),
                false => notes.push(format!("{name}: {}", what.join(", "))),
            }
        }
        // An aircraft given up belongs to a shipped profile the user does not
        // have yet. Seeding ran before this, while the aircraft was still
        // claimed, so it runs again for the split to arrive on this start.
        if released {
            for copied in self.seed()? {
                notes.push(format!("{copied}: added, split from a profile you had"));
            }
        }
        // Written whether or not anything changed: the question it answers is
        // "has this version had its turn", not "did it find work".
        if upgrading {
            std::fs::write(self.active.join(UPDATED), format!("{version}\r\n"))?;
        }
        Ok(notes)
    }

    /// Delete a profile, shipped or made by the user.
    ///
    /// A shipped one stays deleted only while other profiles claim all of its
    /// aircraft, because [`seed`](Self::seed) brings a default back for any
    /// aircraft nothing claims. That is the intent: an aircraft is never left
    /// without a profile by accident, and the editor says so before deleting.
    pub fn delete(&self, file: &str) -> Result<()> {
        // A bare file name, so nothing outside the active folder is reachable.
        if Path::new(file).file_name().and_then(|n| n.to_str()) != Some(file) {
            return Err(Error::NotAProfileFile(file.to_string()));
        }
        std::fs::remove_file(self.active.join(file))?;
        // The base goes with it: a profile the user later makes under the
        // same name is theirs from the start, and a default seeded back in
        // writes its own.
        let _ = std::fs::remove_file(self.active.join(BASE).join(file));
        Ok(())
    }

    /// Overwrite one active profile with its shipped default.
    ///
    /// Destroys user work, so it is never reached except by someone clicking
    /// reset. The lamps go back to how they shipped; the aircraft only where
    /// no other profile has taken them since, so a profile split with Copy
    /// to... is not claimed twice by resetting the half that shipped. If every
    /// shipped aircraft is taken, it keeps the ones it has.
    pub fn reset_to_default(&self, file: &str) -> Result<()> {
        let from = self.defaults.join(file);
        if !from.is_file() {
            return Err(Error::NoDefault(file.to_string()));
        }
        std::fs::create_dir_all(&self.active)?;
        let to = self.active.join(file);
        let Ok(mut shipped) = Profile::load(&from) else {
            std::fs::copy(&from, &to)?;
            return Ok(());
        };
        let others = self.claimed_except(Some(file));
        let free: Vec<String> = shipped
            .aircraft
            .iter()
            .filter(|a| !others.contains_key(*a))
            .cloned()
            .collect();
        if free.len() == shipped.aircraft.len() {
            std::fs::copy(&from, &to)?;
            return Ok(());
        }
        shipped.aircraft = if free.is_empty() {
            Profile::load(&to).map(|p| p.aircraft).unwrap_or_default()
        } else {
            free
        };
        shipped.save(&to)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_aircraft_gets_a_name_a_person_can_read() {
        assert_eq!(profile_name_for(NO_AIRCRAFT), "No aircraft");
        assert_eq!(file_stem(profile_name_for(NO_AIRCRAFT)), "no-aircraft");
        assert_eq!(profile_name_for("A-10C_2"), "A-10C_2");
    }

    #[test]
    fn file_stems_match_the_names_already_shipped() {
        // Aircraft names, which is how the daemon names what it writes.
        assert_eq!(file_stem("A-10C_2"), "a-10c-2");
        assert_eq!(file_stem("F-14BU"), "f-14bu");
        assert_eq!(file_stem("NONE"), "none");
        // Module keys, which is how the editor names a new profile.
        assert_eq!(file_stem("FA-18C_hornet"), "fa-18c-hornet");
        assert_eq!(file_stem("Christen Eagle II"), "christen-eagle-ii");
        // Profile names, which is how a copy is named.
        assert_eq!(file_stem("FA-18E"), "fa-18e");
        assert_eq!(file_stem("F/A-18C Hornet copy"), "f-a-18c-hornet-copy");
        // Nothing usable, so nothing: callers refuse rather than write ".json".
        assert_eq!(file_stem("   "), "");
    }

    fn target(mask: u16, shift: u8) -> BiosTarget {
        BiosTarget {
            module: String::new(),
            signal: String::new(),
            address: 0x7546,
            mask,
            shift,
        }
    }

    #[test]
    fn a_sketch_dimmer_word_takes_full_lamp_range_to_full_word() {
        // FA-18C INST_PNL_DIMMER, as the Hornet Sim Shop backlight reads it.
        let t = target(0xffff, 0);
        assert_eq!(t.lamp_max(), 255);
        assert_eq!(t.field_value(0), 0);
        assert_eq!(t.field_value(255), 65535);
        assert_eq!(t.field_value(128), 32896);
    }

    #[test]
    fn a_sketch_lamp_bit_takes_its_value_as_is() {
        let t = target(0x0008, 3);
        assert_eq!((t.field_max(), t.lamp_max()), (1, 1));
        assert_eq!(t.field_value(1), 1);
        assert_eq!(t.field_value(255), 1, "anything over the field is full");
        assert_eq!(t.field_value(0), 0);
    }

    #[test]
    fn devices_of_one_shape_on_two_protocols_are_not_the_same_hardware() {
        let spec = |key: &str, protocol: &str| -> DeviceSpec {
            serde_json::from_str(&format!(
                r#"{{"key": "{key}", "display_name": "{key}", "protocol": "{protocol}", "usb_pid": 0,
                    "parts": [{{"part_id": 0, "leds": [{{"index": 0, "name": "Backlight",
                    "kind": "dimmer", "max": 255}}]}}]}}"#
            ))
            .unwrap()
        };
        let frame = spec("MPD_L", TC_PROTOCOL);
        assert!(frame.same_hardware(&spec("MPD_R", TC_PROTOCOL)));
        assert!(!frame.same_hardware(&spec("HSS", SKETCH_PROTOCOL)));
    }

    #[test]
    fn a_sketch_field_with_no_room_writes_nothing() {
        // DCS-BIOS ships mask 0, shift 16 for a few controls.
        let t = target(0, 16);
        assert_eq!(t.field_value(255), 0);
    }

    fn lamp(kind: LedKind, max: u8) -> Led {
        Led {
            index: 4,
            name: "TEST".into(),
            label: String::new(),
            kind,
            max: Some(max),
            on_value: None,
            verified: true,
            note: String::new(),
            governs: Vec::new(),
            lights_display: false,
            backlight: false,
            bios: None,
            colour: None,
        }
    }

    #[test]
    fn a_row_without_colour_saves_without_one_and_a_coloured_one_keeps_it() {
        let plain = r#"{"device":"D","led":"L","any_of":[{"conditions":[]}]}"#;
        let b: Binding = serde_json::from_str(plain).unwrap();
        assert!(!serde_json::to_string(&b).unwrap().contains("colour"));

        let coloured = r#"{"device":"D","led":"L","colour":"0000FF","any_of":[{"conditions":[],"colour":"FF0000"}]}"#;
        let b: Binding = serde_json::from_str(coloured).unwrap();
        assert_eq!(
            b.colour,
            Some(LampColour {
                r: 0,
                g: 0,
                b: 0xFF
            })
        );
        assert_eq!(
            b.any_of[0].colour,
            Some(LampColour {
                r: 0xFF,
                g: 0,
                b: 0
            })
        );
        let again: Binding = serde_json::from_str(&serde_json::to_string(&b).unwrap()).unwrap();
        assert_eq!(again.any_of[0].colour, b.any_of[0].colour);
    }

    #[test]
    fn a_colour_is_six_hex_digits_both_ways() {
        let c: LampColour = "#00ff40".parse().unwrap();
        assert_eq!(
            c,
            LampColour {
                r: 0,
                g: 0xFF,
                b: 0x40
            }
        );
        assert_eq!(c.to_string(), "00FF40");
        let json = serde_json::to_string(&c).unwrap();
        assert_eq!(json, r#""00FF40""#);
        assert_eq!(serde_json::from_str::<LampColour>(&json).unwrap(), c);
        for bad in ["", "00FF4", "00FF400", "GG0000", "#"] {
            assert!(bad.parse::<LampColour>().is_err(), "{bad:?}");
        }
    }

    fn always_on(on: Option<u8>) -> Binding {
        Binding {
            device: "D".into(),
            led: "TEST".into(),
            conditions: Vec::new(),
            always: true,
            any_of: Vec::new(),
            pick: Pick::default(),
            blink: Blink::Steady,
            same_as: None,
            same_as_device: None,
            signal: None,
            stored: None,
            joined: None,
            colour: None,
            on,
            off: 0,
            note: String::new(),
        }
    }

    /// Always-on reads nothing, so it must resolve without any signal having
    /// arrived. If it returned `None` the sweep would drive the lamp to zero,
    /// which is the exact opposite of what the user asked for.
    #[test]
    fn always_on_resolves_with_no_signals_seen() {
        let led = lamp(LedKind::Indicator, 1);
        let value = always_on(None).resolve(&led, |_| panic!("must not read any signal"));
        assert_eq!(value, Some(1));
    }

    /// The same mechanism sets a fixed brightness, which is how a backlight is
    /// held at one level instead of following the cockpit dimmer.
    #[test]
    fn always_on_carries_a_chosen_brightness() {
        let led = lamp(LedKind::Dimmer, 255);
        assert_eq!(always_on(Some(128)).resolve(&led, |_| None), Some(128));
        // Still clamped to what the lamp accepts: an indicator acks 255 and
        // lights nothing, which is indistinguishable from a dead lamp.
        let indicator = lamp(LedKind::Indicator, 1);
        assert_eq!(always_on(Some(255)).resolve(&indicator, |_| None), Some(1));
    }

    /// An empty condition list means "not decided yet" and drives the lamp off.
    /// Always-on is a decision, so it must not be swept away as unassigned.
    #[test]
    fn always_on_is_not_a_placeholder() {
        assert!(!always_on(None).is_placeholder());
        let mut undecided = always_on(None);
        undecided.always = false;
        assert!(undecided.is_placeholder());
    }

    fn cond(source: &str, on_when: OnWhen) -> Condition {
        Condition {
            source: source.into(),
            on_when,
        }
    }

    /// The case `any_of` exists for: a multicrew lamp that follows whichever
    /// station is occupied. Each branch gates a brightness behind a station
    /// test, so the branch for the empty seat resolves to zero and the live one
    /// supplies the value.
    fn multicrew() -> Binding {
        Binding {
            device: "D".into(),
            led: "TEST".into(),
            conditions: Vec::new(),
            always: false,
            pick: Pick::default(),
            blink: Blink::Steady,
            same_as: None,
            same_as_device: None,
            signal: None,
            stored: None,
            joined: None,
            colour: None,
            any_of: vec![
                Branch {
                    conditions: vec![
                        cond("STATION", OnWhen::Equals(1)),
                        cond("CPG_BRIGHT", OnWhen::Scale([0, 65535].into())),
                    ],
                    blink: Blink::Steady,
                    colour: None,
                },
                Branch {
                    conditions: vec![
                        cond("STATION", OnWhen::Equals(0)),
                        cond("PLT_BRIGHT", OnWhen::Scale([0, 65535].into())),
                    ],
                    blink: Blink::Steady,
                    colour: None,
                },
            ],
            on: None,
            off: 0,
            note: String::new(),
        }
    }

    #[test]
    fn any_of_takes_the_branch_that_is_live() {
        let led = lamp(LedKind::Dimmer, 255);
        let binding = multicrew();

        // In the CPG seat: the CPG branch supplies its brightness and the PLT
        // branch is gated to zero, so the brighter of the two is the CPG value.
        let value = binding.resolve(&led, |s| match s {
            "STATION" => Some(1),
            "CPG_BRIGHT" => Some(65535),
            "PLT_BRIGHT" => Some(0),
            _ => None,
        });
        assert_eq!(value, Some(255));

        // In the PLT seat, with the CPG dimmer left high. The station test, not
        // the brightness, is what decides, which is the whole point.
        let value = binding.resolve(&led, |s| match s {
            "STATION" => Some(0),
            "CPG_BRIGHT" => Some(65535),
            "PLT_BRIGHT" => Some(32768),
            _ => None,
        });
        assert_eq!(value, Some(127));
    }

    #[test]
    fn a_closed_gate_is_read_before_the_scale_behind_it() {
        // Written scale first. The empty seat's dimmer has not arrived, yet the
        // lamp resolves, because its seat test closes that branch first.
        let mut binding = multicrew();
        for branch in &mut binding.any_of {
            branch.conditions.reverse();
        }
        let led = lamp(LedKind::Dimmer, 255);
        let value = binding.resolve(&led, |s| match s {
            "STATION" => Some(0),
            "PLT_BRIGHT" => Some(65535),
            _ => None,
        });
        assert_eq!(value, Some(255));
    }

    #[test]
    fn any_of_is_off_when_no_branch_holds() {
        let led = lamp(LedKind::Dimmer, 255);
        let value = multicrew().resolve(&led, |s| match s {
            "STATION" => Some(7),
            _ => Some(65535),
        });
        assert_eq!(value, Some(0), "no station matched, so nothing lights");
    }

    /// Same conservatism as a single group: a signal nobody has seen leaves the
    /// lamp at its swept value rather than forcing it somewhere.
    #[test]
    fn any_of_is_unresolved_while_a_deciding_signal_is_unseen() {
        let led = lamp(LedKind::Dimmer, 255);
        let value = multicrew().resolve(&led, |s| match s {
            "CPG_BRIGHT" | "PLT_BRIGHT" => Some(65535),
            // The station is what decides, and nothing has reported it yet.
            _ => None,
        });
        assert_eq!(value, None);
    }

    /// A branch already gated off stops before reading the rest of itself.
    ///
    /// Worth pinning, because it is what keeps a multicrew lamp working in the
    /// occupied seat when the other seat's dimmer has never been touched and so
    /// has never been exported. Requiring every branch to be fully readable
    /// would leave the lamp unresolved and therefore dark.
    #[test]
    fn a_branch_that_cannot_hold_does_not_need_the_rest_of_its_signals() {
        let led = lamp(LedKind::Dimmer, 255);
        let value = multicrew().resolve(&led, |s| match s {
            "STATION" => Some(1),
            "CPG_BRIGHT" => Some(65535),
            // The PLT branch is already false at the station test.
            _ => None,
        });
        assert_eq!(value, Some(255));
    }

    /// Two seats with a lighting knob each, and no signal saying which seat
    /// the player is in.
    fn two_knobs(pick: Pick) -> Binding {
        Binding {
            device: "D".into(),
            led: "TEST".into(),
            conditions: Vec::new(),
            always: false,
            pick,
            blink: Blink::Steady,
            same_as: None,
            same_as_device: None,
            signal: None,
            stored: None,
            joined: None,
            colour: None,
            any_of: vec![
                Branch {
                    conditions: vec![cond("PLT_KNOB", OnWhen::Scale([0, 8].into()))],
                    blink: Blink::Steady,
                    colour: None,
                },
                Branch {
                    conditions: vec![cond("RIO_KNOB", OnWhen::Scale([0, 8].into()))],
                    blink: Blink::Steady,
                    colour: None,
                },
            ],
            on: None,
            off: 0,
            note: String::new(),
        }
    }

    fn knobs(s: &str) -> Option<u32> {
        match s {
            "PLT_KNOB" => Some(2),
            "RIO_KNOB" => Some(8),
            _ => None,
        }
    }

    #[test]
    fn latest_follows_the_knob_last_turned_even_when_it_is_the_dimmer_one() {
        let led = lamp(LedKind::Dimmer, 255);
        // The pilot just turned theirs down to 2; the RIO's sits at 8 from
        // earlier. Brightest would ignore the pilot entirely.
        let moved = |s: &str| match s {
            "PLT_KNOB" => Some(5),
            "RIO_KNOB" => Some(3),
            _ => None,
        };
        let value = two_knobs(Pick::Latest).resolve_with_moves(&led, knobs, moved);
        assert_eq!(value, Some(63));
        let value = two_knobs(Pick::Brightest).resolve_with_moves(&led, knobs, moved);
        assert_eq!(
            value,
            Some(255),
            "brightest does not ask when anything moved"
        );
    }

    #[test]
    fn latest_is_the_brightest_until_a_knob_has_moved() {
        // Nothing turned since the mission loaded, so there is no one to
        // follow yet, and a lit panel is the safer guess than a dark one.
        let led = lamp(LedKind::Dimmer, 255);
        let value = two_knobs(Pick::Latest).resolve_with_moves(&led, knobs, |_| None);
        assert_eq!(value, Some(255));
    }

    #[test]
    fn latest_turned_to_zero_takes_the_value_at_zero() {
        // Turning your own knob fully off is a choice, not a reason to fall
        // back to the other seat's.
        let led = lamp(LedKind::Dimmer, 255);
        let mut binding = two_knobs(Pick::Latest);
        binding.off = 40;
        let read = |s: &str| match s {
            "PLT_KNOB" => Some(0),
            _ => Some(8),
        };
        let moved = |s: &str| (s == "PLT_KNOB").then_some(9);
        assert_eq!(binding.resolve_with_moves(&led, read, moved), Some(40));
    }

    #[test]
    fn pick_is_left_out_of_the_file_unless_it_is_latest() {
        let plain = serde_json::to_value(two_knobs(Pick::Brightest)).unwrap();
        assert!(
            plain.get("pick").is_none(),
            "every existing profile stays byte for byte"
        );
        let latest = serde_json::to_value(two_knobs(Pick::Latest)).unwrap();
        assert_eq!(latest["pick"], "latest");
        let back: Binding = serde_json::from_value(latest).unwrap();
        assert_eq!(back.pick, Pick::Latest);
    }

    /// The engine indexes a binding by every address it reads, so a signal
    /// named only inside a branch still has to be reported.
    #[test]
    fn sources_reach_inside_every_branch() {
        let binding = multicrew();
        let mut found: Vec<&str> = binding.sources().collect();
        found.sort_unstable();
        found.dedup();
        assert_eq!(found, vec!["CPG_BRIGHT", "PLT_BRIGHT", "STATION"]);
    }

    fn mirror_profile(same_as: Option<&str>) -> Profile {
        Profile {
            schema_version: 1,
            name: "t".into(),
            author: String::new(),
            profile_version: String::new(),
            aircraft: vec!["A".into()],
            module: "M".into(),
            font: None,
            haptics: Haptics::default(),
            bindings: vec![
                Binding {
                    device: "D".into(),
                    led: "Backlight".into(),
                    conditions: vec![cond("DIM", OnWhen::Scale([0, 65535].into()))],
                    always: false,
                    any_of: Vec::new(),
                    pick: Pick::default(),
                    blink: Blink::Steady,
                    same_as: None,
                    same_as_device: None,
                    signal: None,
                    stored: None,
                    joined: None,
                    colour: None,
                    on: None,
                    off: 0,
                    note: String::new(),
                },
                Binding {
                    device: "D".into(),
                    led: "FLAG".into(),
                    conditions: Vec::new(),
                    always: false,
                    any_of: Vec::new(),
                    pick: Pick::default(),
                    blink: Blink::Steady,
                    same_as: same_as.map(str::to_string),
                    same_as_device: None,
                    signal: None,
                    stored: None,
                    joined: None,
                    colour: None,
                    on: None,
                    off: 255,
                    note: String::new(),
                },
            ],
            readouts: Vec::new(),
            disabled_devices: Vec::new(),
            follows: BTreeMap::new(),
            screens: BTreeMap::new(),
            page_runs: BTreeMap::new(),
        }
    }

    /// A mirror follows the lamp it points at, which is the whole point: change
    /// the backlight and the governors above it move with it.
    #[test]
    fn a_mirror_follows_its_target() {
        let led = lamp(LedKind::Dimmer, 255);
        let profile = mirror_profile(Some("Backlight"));
        let flag = &profile.bindings[1];

        let value = profile.resolve_binding(flag, &led, |_| Some(65535));
        assert_eq!(value, Some(255));
        let value = profile.resolve_binding(flag, &led, |_| Some(32768));
        assert_eq!(value, Some(127));
    }

    /// The mirroring lamp keeps its own `off`, so it can follow the backlight at
    /// night and still hold a daylight floor when the console knob is at zero.
    /// This is exactly the FLAG case that left the flap lamps invisible once.
    #[test]
    fn a_mirror_keeps_its_own_daylight_floor() {
        let led = lamp(LedKind::Dimmer, 255);
        let profile = mirror_profile(Some("Backlight"));
        let value = profile.resolve_binding(&profile.bindings[1], &led, |_| Some(0));
        assert_eq!(
            value,
            Some(255),
            "console off means daylight, so the flags stay readable"
        );
    }

    /// A mirror reads no signal of its own, so the engine has to index it under
    /// the target's addresses or it would be written once and never follow.
    #[test]
    fn a_mirror_reports_the_signals_of_its_target() {
        let profile = mirror_profile(Some("Backlight"));
        assert_eq!(profile.sources_of(&profile.bindings[1]), vec!["DIM"]);
        // And without the mirror it reports nothing, because it reads nothing.
        let plain = mirror_profile(None);
        assert!(profile.sources_of(&plain.bindings[1]).is_empty());
    }

    /// A mirror can name a lamp on another device, and follows it the same way.
    #[test]
    fn a_mirror_follows_a_lamp_on_another_device() {
        let led = lamp(LedKind::Dimmer, 255);
        let mut profile = mirror_profile(Some("Backlight"));
        profile.bindings[1].device = "E".into();
        profile.bindings[1].same_as_device = Some("D".into());
        let flag = &profile.bindings[1];

        assert_eq!(
            profile.resolve_binding(flag, &led, |_| Some(32768)),
            Some(127)
        );
        assert_eq!(profile.sources_of(flag), vec!["DIM"]);
        // Without the device it looks on its own, which holds no `Backlight`.
        let mut local = profile.clone();
        local.bindings[1].same_as_device = None;
        assert!(local.sources_of(&local.bindings[1]).is_empty());
    }

    /// Pointing at a device that follows another reads the one it follows,
    /// whose rows are the ones in use.
    #[test]
    fn a_mirror_on_a_follower_reads_what_it_follows() {
        let led = lamp(LedKind::Dimmer, 255);
        let mut profile = mirror_profile(Some("Backlight"));
        profile.bindings[1].device = "E".into();
        profile.bindings[1].same_as_device = Some("F".into());
        profile.follows.insert("F".into(), "D".into());
        let flag = &profile.bindings[1];
        assert_eq!(
            profile.resolve_binding(flag, &led, |_| Some(65535)),
            Some(255)
        );
        let running = profile.with_followers();
        let flag = running.bindings.iter().find(|b| b.device == "E").unwrap();
        assert_eq!(running.sources_of(flag), vec!["DIM"]);
    }

    #[test]
    fn equals_drives_full_brightness() {
        let w = OnWhen::Equals(1);
        assert_eq!(w.resolve(1, 255, 0, 255), 255);
        assert_eq!(w.resolve(0, 255, 0, 255), 0);
    }

    #[test]
    fn not_equals_lights_on_every_other_value() {
        let w = OnWhen::NotEquals(1);
        assert_eq!(w.resolve(1, 255, 0, 255), 0);
        assert_eq!(w.resolve(0, 255, 0, 255), 255);
        assert_eq!(w.resolve(2, 255, 0, 255), 255);
        let read: OnWhen = serde_json::from_str(r#"{"not_equals": 1}"#).unwrap();
        assert!(matches!(read, OnWhen::NotEquals(1)));
    }

    #[test]
    fn on_is_clamped_to_the_lamp_range() {
        // Master_Caution is max 1; asking for 255 must not overflow it.
        assert_eq!(OnWhen::Equals(1).resolve(1, 255, 0, 1), 1);
    }

    #[test]
    fn multi_position_switch() {
        let w = OnWhen::In(vec![1, 2]);
        assert_eq!(w.resolve(0, 255, 0, 255), 0);
        assert_eq!(w.resolve(1, 255, 0, 255), 255);
        assert_eq!(w.resolve(2, 255, 0, 255), 255);
    }

    #[test]
    fn scale_maps_a_dimmer_across_the_lamp_range() {
        let w = OnWhen::Scale([0, 65535].into());
        assert_eq!(w.resolve(0, 255, 0, 255), 0);
        assert_eq!(w.resolve(65535, 255, 0, 255), 255);
        assert_eq!(w.resolve(32768, 255, 0, 255), 127);
    }

    #[test]
    fn scale_with_a_degenerate_range_is_off_not_a_panic() {
        assert_eq!(OnWhen::Scale([10, 10].into()).resolve(10, 255, 0, 255), 0);
    }

    #[test]
    fn a_reversed_scale_dims_as_the_knob_turns_up() {
        let w = OnWhen::Scale([65535, 0].into());
        assert_eq!(w.resolve(0, 255, 0, 255), 255);
        assert_eq!(w.resolve(65535, 255, 0, 255), 0);
        assert_eq!(w.resolve(32768, 255, 0, 255), 127);
    }

    /// The Mosquito's flood dimmer: black until 5237, full there, and dimming
    /// all the way to the stop.
    #[test]
    fn a_scale_is_dark_below_its_cut_off() {
        let w = OnWhen::Scale(Scale {
            dimmest: 65535,
            full: 5237,
            dark_below: Some(5237),
        });
        assert_eq!(w.resolve(0, 255, 0, 255), 0);
        assert_eq!(w.resolve(3802, 255, 0, 255), 0);
        assert_eq!(w.resolve(5237, 255, 0, 255), 255);
        assert_eq!(w.resolve(65535, 255, 0, 255), 0);
        assert!(w.resolve(35386, 255, 0, 255).abs_diff(127) <= 1);
    }

    #[test]
    fn a_plain_scale_keeps_its_pair_and_any_other_is_named() {
        let pair = r#"{"scale":[0,65535]}"#;
        let w: OnWhen = serde_json::from_str(pair).unwrap();
        assert_eq!(serde_json::to_string(&w).unwrap(), pair);

        let reversed = r#"{"scale":{"dimmest":65535,"full":5237}}"#;
        let w: OnWhen = serde_json::from_str(reversed).unwrap();
        assert_eq!(serde_json::to_string(&w).unwrap(), reversed);

        let cut = r#"{"scale":{"dimmest":65535,"full":5237,"dark_below":5237}}"#;
        let w: OnWhen = serde_json::from_str(cut).unwrap();
        assert_eq!(serde_json::to_string(&w).unwrap(), cut);

        // A reversed pair from a hand-written file is read, then saved named.
        let w: OnWhen = serde_json::from_str(r#"{"scale":[65535,5237]}"#).unwrap();
        assert_eq!(serde_json::to_string(&w).unwrap(), reversed);

        assert!(serde_json::from_str::<OnWhen>(r#"{"scale":{"dimest":1,"full":2}}"#).is_err());
    }

    #[test]
    fn a_scale_is_checked_against_its_highest_number() {
        let w = OnWhen::Scale(Scale {
            dimmest: 10,
            full: 20,
            dark_below: Some(30),
        });
        assert_eq!(w.highest(), Some(30));
    }

    /// The field was added once there was more than one protocol to name, so
    /// anything written before it exists has to keep loading. A device file
    /// from an older release, or one a user wrote by hand, says nothing about
    /// a protocol and means the only one there was.
    #[test]
    fn a_device_that_names_no_protocol_is_the_original_one() {
        let spec: DeviceSpec = serde_json::from_str(
            r#"{
              "key": "OLD_PANEL",
              "display_name": "Old panel",
              "usb_pid": 48901,
              "parts": []
            }"#,
        )
        .expect("a device without a protocol still parses");
        assert_eq!(spec.protocol, DEFAULT_PROTOCOL);
    }

    /// A device file may give one product id or a list, and one id writes
    /// back as a number, so files written before lists existed keep their
    /// shape when the editor saves them.
    #[test]
    fn usb_pid_is_one_number_or_a_list() {
        let one: UsbPids = serde_json::from_str("48484").unwrap();
        assert_eq!(one, UsbPids::one(0xbd64));
        assert_eq!(serde_json::to_string(&one).unwrap(), "48484");

        let many: UsbPids = serde_json::from_str("[48736, 48484]").unwrap();
        assert!(many.contains(0xbe60) && many.contains(0xbd64));
        assert!(!many.contains(0xbe62));
        assert_eq!(serde_json::to_string(&many).unwrap(), "[48736,48484]");
        assert_eq!(many.to_string(), "0xbe60|0xbd64");

        assert!(serde_json::from_str::<UsbPids>("[]").is_err());
    }

    /// A part may give one id or a list. The first is the part's id; the rest
    /// are kept for the panel, and the part writes back as it was written.
    #[test]
    fn part_id_is_one_number_or_a_list() {
        let one: Part = serde_json::from_str(r#"{"part_id": 48848}"#).unwrap();
        assert_eq!(one.part_id, 0xbed0);
        assert!(one.other_part_ids.is_empty());
        assert_eq!(
            serde_json::to_string(&one).unwrap(),
            r#"{"part_id":48848,"name":"","leds":[]}"#
        );

        let many: Part = serde_json::from_str(r#"{"part_id": [48848, 48080]}"#).unwrap();
        assert_eq!(many.part_id, 0xbed0);
        assert_eq!(many.other_part_ids, vec![0xbbd0]);
        assert_eq!(many.part_ids().collect::<Vec<_>>(), vec![0xbed0, 0xbbd0]);
        assert_eq!(
            serde_json::to_string(&many).unwrap(),
            r#"{"part_id":[48848,48080],"name":"","leds":[]}"#
        );

        assert!(serde_json::from_str::<Part>(r#"{"part_id": []}"#).is_err());
    }

    /// Parses the real inventory, so a change to `data/devices` that the
    /// Rust types cannot represent fails here rather than at runtime.
    #[test]
    fn ships_a_parseable_device_inventory() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/devices");
        let inventory = DeviceInventory::load_dir(&path).expect("data/devices parses");

        let pto2 = inventory
            .device("TAKEOFF_PLANEL_2")
            .expect("PTO2 present in the inventory");

        // Indices 0, 1, 2 are dimmers; 4..=17 are indicators. Measured, not assumed.
        let (_, backlight) = pto2.led("Backlight").expect("Backlight present");
        assert_eq!(backlight.kind, LedKind::Dimmer);
        assert_eq!(backlight.max_value(), 255);

        for name in ["Master_Caution", "HOOK", "FLAPS"] {
            let (_, led) = pto2.led(name).unwrap_or_else(|| panic!("{name} present"));
            assert_eq!(led.kind, LedKind::Indicator, "{name}");
            // The whole point: an indicator must never be driven with 255. The
            // device acks that and lights nothing, which reads as a dead lamp.
            assert_eq!(led.max_value(), 1, "{name}");
            assert_eq!(led.on_value(), 1, "{name}");
            assert_eq!(
                OnWhen::Equals(1).resolve(1, 255, 0, led.max_value()),
                1,
                "{name} must clamp a 255 request down to 1"
            );
        }
    }

    /// One USB interface can host several parts; the Orion II is the case that
    /// broke the earlier flat model.
    #[test]
    fn a_device_may_span_several_parts() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/devices");
        let inventory = DeviceInventory::load_dir(&path).unwrap();
        let orion = inventory.device("Orion_Throttle_Base_II").unwrap();
        assert!(orion.parts.len() > 1, "base plus handles");

        let (part, aa) = orion.led("A/A").expect("A/A present");
        assert_eq!(
            part.part_id, 0xbe60,
            "A/A belongs to the base, not the USB pid"
        );
        assert_eq!(aa.kind, LedKind::Indicator);
    }
}
