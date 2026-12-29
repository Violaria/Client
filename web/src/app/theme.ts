/** The console's themes; `system` follows the system's light or dark preference. */
export const THEMES = ['system', 'armillary', 'armillary-daylight', 'twilight', 'aurora', 'dawn'] as const;
export type Theme = (typeof THEMES)[number];
/** Each theme's background, surface, accent and text, for its swatch. */
export const SWATCHES: Record<Exclude<Theme, 'system'>, readonly [string, string, string, string]> = {
  armillary: ['#0a1024', '#17213f', '#e0bb63', '#e9edf6'],
  'armillary-daylight': ['#f2efe8', '#fbf9f5', '#8a5c16', '#18253d'],
  twilight: ['#24152c', '#8a3b4c', '#f6a982', '#f39fb0'],
  aurora: ['#061a1f', '#5ee3b0', '#5fd8e8', '#c8acf0'],
  dawn: ['#e6dcf4', '#fbe0d2', '#b84a33', '#3d2533'],
};
/** Theme names keep their own spelling in every language. */
export const THEME_NAMES: Record<Exclude<Theme, 'system'>, string> = {
  armillary: 'Armillary',
  'armillary-daylight': 'Armillary Daylight',
  twilight: 'Twilight',
  aurora: 'Aurora',
  dawn: 'Dawn',
};

const KEY = 'armillary.theme';
/** The themes with a light page. */
const LIGHT: ReadonlySet<Theme> = new Set(['armillary-daylight', 'dawn']);
const light = matchMedia('(prefers-color-scheme: light)');

export function storedTheme(): Theme {
  const value = localStorage.getItem(KEY);
  return (THEMES as readonly string[]).includes(value ?? '') ? (value as Theme) : 'system';
}
/** The theme a choice shows now. */
export function resolved(theme: Theme): Exclude<Theme, 'system'> {
  return theme === 'system' ? (light.matches ? 'armillary-daylight' : 'armillary') : theme;
}
function show(theme: Theme) {
  const shown = resolved(theme);
  const root = document.documentElement;
  if (shown === 'armillary') delete root.dataset.theme;
  else root.dataset.theme = shown;
  document.querySelector('meta[name="color-scheme"]')?.setAttribute('content', LIGHT.has(shown) ? 'light' : 'dark');
}
let current: Theme = 'system';
light.addEventListener('change', () => current === 'system' && show(current));
/** Shows a theme and keeps it for later visits. */
export function applyTheme(theme: Theme, keep = true) {
  current = theme;
  if (keep) localStorage.setItem(KEY, theme);
  show(theme);
}
