import type { Translate } from '../l10n.ts';
import { Icon, Menu, type IconName } from './Menu.tsx';

/** Something done to the open object now and then. */
export interface EditorAction {
  label: string;
  icon: IconName;
  select: () => void;
  disabled?: boolean | undefined;
  /** It cannot be undone. */
  danger?: boolean;
}

/** What can be done with the open object: the rest in a menu, saving as the one button. */
export function EditorActions({
  t,
  items = [],
  save,
}: {
  t: Translate;
  items?: readonly (EditorAction | false | undefined)[];
  save?: { disabled: boolean; select: () => void } | undefined;
}) {
  const shown = items.filter((item) => !!item);
  const entry = (item: EditorAction) => (
    <button
      type="button"
      key={item.label}
      className={item.danger ? 'danger' : undefined}
      disabled={item.disabled}
      onClick={item.select}
    >
      <Icon name={item.icon} />
      {item.label}
    </button>
  );
  const safe = shown.filter((item) => !item.danger);
  const dangerous = shown.filter((item) => item.danger);
  return (
    <div className="editor-actions">
      {shown.length > 0 && (
        <Menu
          icon="more"
          label={t('moreActions')}
          content={
            <>
              {safe.map(entry)}
              {safe.length > 0 && dangerous.length > 0 && <hr />}
              {dangerous.map(entry)}
            </>
          }
        />
      )}
      {save && (
        <button type="button" className="primary" disabled={save.disabled} onClick={save.select}>
          {t('save')}
        </button>
      )}
    </div>
  );
}
