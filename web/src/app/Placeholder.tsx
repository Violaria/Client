import { Icon, type IconName } from './Menu.tsx';
import type { Translate } from '../l10n.ts';

/** Content that is on its way: three faint dots, shown only when the wait is noticeable. */
export function Waiting({ t }: { t: Translate }) {
  return (
    <div className="waiting late" role="status" aria-label={t('loading')}>
      <i />
      <i />
      <i />
    </div>
  );
}

/** A place with nothing in it: a faint mark of what would be there. The words are its label and tooltip. */
export function Vacant({ icon, label }: { icon: IconName; label: string }) {
  return (
    <div className="vacant" role="note" aria-label={label} title={label}>
      <Icon name={icon} />
    </div>
  );
}
