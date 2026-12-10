import { useId, useState, type ReactNode } from 'react';

/** Keep field values mounted when the operator temporarily closes a task form. */
export function FormPanel({ label, className, children }: { label: string; className: string; children: ReactNode }) {
  const id = useId();
  const [open, setOpen] = useState(false);
  return (
    <div className={className}>
      <button type="button" aria-expanded={open} aria-controls={id} onClick={() => setOpen(!open)}>
        {label}
      </button>
      <div id={id} hidden={!open}>
        {children}
      </div>
    </div>
  );
}
