import { useEffect, useRef, useState } from 'react';
import type { Translate } from '../l10n.ts';

/**
 * A JSON or code panel that opens read-only; the operator presses Edit before typing and Done afterwards.
 * Content that does not parse keeps the panel editable, so the error can be corrected in place.
 */
export function CodeEditor({
  value,
  onChange,
  t,
  rows = 12,
  disabled,
  invalid,
  id,
  className,
  label,
}: {
  value: string;
  onChange: (value: string) => void;
  t: Translate;
  rows?: number;
  disabled?: boolean;
  invalid?: boolean;
  id?: string;
  className?: string;
  label?: string;
}) {
  const [editing, setEditing] = useState(false);
  const area = useRef<HTMLTextAreaElement>(null);
  const open = editing || !!invalid;
  useEffect(() => {
    if (editing) area.current?.focus();
  }, [editing]);
  return (
    <div className={open ? 'code-editor editing' : 'code-editor'}>
      <textarea
        ref={area}
        id={id}
        className={className}
        value={value}
        rows={rows}
        readOnly={!open}
        spellCheck={false}
        aria-label={label}
        aria-invalid={invalid}
        disabled={disabled}
        onChange={(event) => onChange(event.target.value)}
        onKeyDown={(event) => {
          if (event.key === 'Escape' && editing && !invalid) {
            event.preventDefault();
            setEditing(false);
          }
        }}
      />
      <button
        type="button"
        className="code-toggle"
        disabled={disabled || (open && !!invalid)}
        aria-pressed={open}
        onClick={() => setEditing(!editing)}
      >
        <svg viewBox="0 0 16 16" aria-hidden="true">
          <path d={open ? 'M3.5 8.5l3 3 6-7' : 'M10.5 2.5l3 3-8 8H2.5v-3z M9 4l3 3'} />
        </svg>
        {t(open ? 'codeDone' : 'codeEdit')}
      </button>
    </div>
  );
}
