import { Icon, type IconName } from '../../app/Menu.tsx';
import { toast } from '../../app/Toast.tsx';
import type { Translate } from '../../l10n.ts';

/** The head of a device dialog: its mark, its title and the way out. */
export function DialogHead({
  icon,
  title,
  t,
  close,
}: {
  icon: IconName;
  title: string;
  t: Translate;
  close: () => void;
}) {
  return (
    <div className="device-dialog-head">
      <span className="device-dialog-mark">
        <Icon name={icon} />
      </span>
      <h3>{title}</h3>
      <button type="button" className="icon-button" title={t('dismiss')} aria-label={t('dismiss')} onClick={close}>
        <Icon name="close" />
      </button>
    </div>
  );
}

/** A value to copy, such as an ID or a command, with its copy button. */
export function Copyable({ text, block = false, t }: { text: string; block?: boolean; t: Translate }) {
  return (
    <span className={block ? 'copyable block' : 'copyable'}>
      <code>{text}</code>
      <button
        type="button"
        className="icon-button"
        title={t('deviceCopy')}
        aria-label={`${t('deviceCopy')} ${text}`}
        onClick={() => void navigator.clipboard?.writeText(text).then(() => toast(t('keyCopied')))}
      >
        <Icon name="copy" />
      </button>
    </span>
  );
}
