import { useState } from 'react';
import { Menu } from './Menu.tsx';
import { applyTheme, storedTheme, SWATCHES, THEME_NAMES, THEMES, resolved, type Theme } from './theme.ts';

/** The header's theme chooser: each theme with swatches of its colours. */
export function ThemeMenu({ label, system }: { label: string; system: string }) {
  const [theme, setTheme] = useState<Theme>(storedTheme);
  return (
    <Menu
      icon="palette"
      label={label}
      className="theme-button"
      content={THEMES.map((choice) => {
        const shown = resolved(choice);
        return (
          <button
            key={choice}
            type="button"
            className="theme-choice"
            aria-pressed={choice === theme}
            onClick={() => {
              applyTheme(choice);
              setTheme(choice);
            }}
          >
            <span className="theme-swatch" aria-hidden="true">
              {SWATCHES[shown].map((colour, index) => (
                <i key={index} style={{ background: colour }} />
              ))}
            </span>
            <span>{choice === 'system' ? system : THEME_NAMES[shown]}</span>
          </button>
        );
      })}
    />
  );
}
