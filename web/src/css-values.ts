/* A value the style sheets give the whole document. */
export function cssValue(name: string): string {
  return getComputedStyle(document.documentElement)
    .getPropertyValue(name)
    .trim();
}

/* A duration of the style sheets, which may be written in seconds or in milliseconds. */
export function cssMilliseconds(name: string): number {
  const value = cssValue(name);
  return parseFloat(value) * (value.endsWith("ms") ? 1 : 1000);
}

/* A length for the whole document. Null gives the value back to the style sheets. */
export function writeProperty(
  name: string,
  pixels: number | null | undefined,
): void {
  const { style } = document.documentElement;
  const value = pixels === null || pixels === undefined ? "" : `${pixels}px`;
  if (style.getPropertyValue(name) !== value) style.setProperty(name, value);
}
