import { useState, type ReactNode } from 'react';
import { Icon, type IconName } from '../../app/Menu.tsx';
import { toast } from '../../app/Toast.tsx';
import { formatDate, stateText, stateTone, type Translate } from '../../l10n.ts';

/** A state as a coloured tag. */
export function StateTag({ state, t }: { state: string; t: Translate }) {
  return <span className={`tag ${stateTone(state) ?? ''}`}>{stateText(t, state)}</span>;
}

/** How far an instant is from now, as a point on the clock would be told; the instant itself on hover. */
export function Distance({ instant, label }: { instant: string | number; label?: string }) {
  const minutes = Math.abs(Date.now() - new Date(instant).getTime()) / 60_000;
  const text =
    minutes < 60
      ? `${Math.max(1, Math.round(minutes))}m`
      : minutes < 48 * 60
        ? `${Math.round(minutes / 60)}h`
        : `${Math.round(minutes / 1440)}d`;
  const full = label ? `${label} ${formatDate(instant)}` : formatDate(instant);
  return (
    <span className="info-count" title={full}>
      {text}
    </span>
  );
}

/** A state as a point of its colour; a state that needs a person is spelled out. */
export function StateDot({ state, t }: { state: string; t: Translate }) {
  const tone = stateTone(state);
  if (tone === 'wait' || tone === 'bad') return <StateTag state={state} t={t} />;
  return (
    <span
      className={`state-dot ${tone ?? ''}`}
      role="img"
      aria-label={stateText(t, state)}
      title={stateText(t, state)}
    />
  );
}

/** Rows of one kind on one surface, under a name. */
export function Group({ label, end, children }: { label?: string; end?: ReactNode; children: ReactNode }) {
  return (
    <section className="info-group" aria-label={label}>
      {(label || end) && (
        <div className="part-head">
          <h3>{label}</h3>
          {end}
        </div>
      )}
      <div className="info-rows">{children}</div>
    </section>
  );
}

/** A row that opens what it names. */
export function OpenRow({
  icon,
  title,
  detail,
  end,
  open,
  ...data
}: {
  icon?: IconName;
  title: ReactNode;
  detail?: ReactNode;
  end?: ReactNode;
  open: () => void;
} & Record<`data-${string}`, string>) {
  return (
    <button type="button" className="info-row" onClick={open} {...data}>
      {icon && <Icon name={icon} />}
      <span className="info-text">
        <span className="info-title">{title}</span>
        {detail && <small>{detail}</small>}
      </span>
      {end}
      <Icon name="next" />
    </button>
  );
}

/** A value under its name, or beside the icon that stands for the name. */
export function Fact({ label, icon, children }: { label: string; icon?: IconName; children: ReactNode }) {
  return (
    <div className={icon ? 'info-fact marked' : 'info-fact'} title={icon && label}>
      {icon ? (
        <>
          <Icon name={icon} />
          <span className="sr-only">{label}</span>
        </>
      ) : (
        <span>{label}</span>
      )}
      <div>{children}</div>
    </div>
  );
}

/** An identifier shortened to its head; pressing it copies the whole. */
export function Identifier({ value, t }: { value: string; t: Translate }) {
  return (
    <button
      type="button"
      className="info-id"
      title={`${t('keyCopy')} · ${value}`}
      onClick={() => void navigator.clipboard?.writeText(value).then(() => toast(t('keyCopied')))}
    >
      {value.slice(0, 8)}
    </button>
  );
}

/** Used against its limit. */
export function Meter({ label, used, limit, text }: { label: string; used: number; limit: number; text: string }) {
  return (
    <div className="info-meter">
      <span>{label}</span>
      <span>{text}</span>
      <progress max={Math.max(1, limit)} value={Math.min(used, limit)} aria-label={label} />
    </div>
  );
}

/** Views of one object, one shown at a time. */
export function Segments<Key extends string>({
  label,
  items,
  value,
  choose,
}: {
  label: string;
  items: ReadonlyArray<readonly [Key, string]>;
  value: Key;
  choose: (key: Key) => void;
}) {
  return (
    <div className="info-segments" role="group" aria-label={label}>
      {items.map(([key, name]) => (
        <button key={key} type="button" aria-pressed={value === key} onClick={() => choose(key)}>
          {name}
        </button>
      ))}
    </div>
  );
}

/** Details that open in place. */
export function Fold({ label, children }: { label: ReactNode; children: ReactNode }) {
  const [open, setOpen] = useState(false);
  return (
    <details className="disclosure" onToggle={(event) => setOpen(event.currentTarget.open)}>
      <summary>{label}</summary>
      {open && children}
    </details>
  );
}

/** A form in front of the page. */
export function FormDialog({
  label,
  close,
  wide = false,
  children,
}: {
  label: string;
  close: () => void;
  wide?: boolean;
  children: ReactNode;
}) {
  return (
    <dialog
      className={wide ? 'branch-dialog access-dialog wide' : 'branch-dialog access-dialog'}
      aria-label={label}
      ref={(node) => {
        if (node && !node.open) node.showModal();
      }}
      onClose={(event) => {
        if (event.target === event.currentTarget) close();
      }}
      // The panel behind it closes on Escape as well.
      onKeyDown={(event) => event.stopPropagation()}
    >
      <h3>{label}</h3>
      {children}
    </dialog>
  );
}
