// The colours offered for a light that has colour, in User Devices and per
// block of a lamp's conditions. One list, so the two cannot drift apart.

/** At full: each channel one of VIRPIL's four levels, `00`, `40`, `80`, `FF`. */
export const LAMP_COLOURS: [string, string][] = [
  ["00FF00", "Green"],
  ["FF0000", "Red"],
  ["FF8000", "Amber"],
  ["FFFF00", "Yellow"],
  ["FFFFFF", "White"],
  ["0000FF", "Blue"],
  ["00FFFF", "Cyan"],
  ["FF00FF", "Magenta"],
];

/** A colour by its name, or by its hex where it has none. */
export const colourName = (hex: string): string =>
  LAMP_COLOURS.find(([h]) => h === hex.toUpperCase())?.[1] ?? hex.toUpperCase();

/**
 * The options for a colour select: the list, and `current` too where it is
 * not one of them, so a colour written by hand is shown rather than lost.
 */
export function colourOptions(current: string | undefined): [string, string][] {
  const c = current?.toUpperCase();
  return c && !LAMP_COLOURS.some(([h]) => h === c) ? [...LAMP_COLOURS, [c, c]] : LAMP_COLOURS;
}
