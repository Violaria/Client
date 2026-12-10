import { useId, useState } from 'react';
import type { ReactNode } from 'react';

export type Panel = { key: string; label: string; content: ReactNode };

/** A side panel whose tabs keep their content mounted, so drafts and results survive switching. */
export function SidePanel({ panels, label, className }: { panels: Panel[]; label: string; className?: string }) {
  const id = useId();
  const [chosen, choose] = useState(panels[0]?.key);
  const current = panels.find((panel) => panel.key === chosen) ?? panels[0];
  if (!current) return null;
  return (
    <aside className={className ? `side-panel ${className}` : 'side-panel'} aria-label={label}>
      {panels.length > 1 && (
        <div className="side-tabs" role="tablist" aria-label={label}>
          {panels.map((panel) => (
            <button
              key={panel.key}
              type="button"
              role="tab"
              id={`${id}-${panel.key}-tab`}
              aria-controls={`${id}-${panel.key}`}
              aria-selected={panel === current}
              tabIndex={panel === current ? 0 : -1}
              onClick={() => choose(panel.key)}
              onKeyDown={(event) => {
                const index = panels.indexOf(panel),
                  step = event.key === 'ArrowRight' ? 1 : event.key === 'ArrowLeft' ? -1 : 0;
                if (!step) return;
                event.preventDefault();
                const next = panels[(index + step + panels.length) % panels.length]!;
                choose(next.key);
                document.getElementById(`${id}-${next.key}-tab`)?.focus();
              }}
            >
              {panel.label}
            </button>
          ))}
        </div>
      )}
      {panels.map((panel) => (
        <div
          key={panel.key}
          id={`${id}-${panel.key}`}
          role={panels.length > 1 ? 'tabpanel' : undefined}
          aria-labelledby={panels.length > 1 ? `${id}-${panel.key}-tab` : undefined}
          className="side-body"
          hidden={panel !== current}
        >
          {panel.content}
        </div>
      ))}
    </aside>
  );
}
