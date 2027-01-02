/** How long voice connections were open and runs operated devices, and the allowances that end both. */
import { useEffect, useRef, useState } from 'react';
import type { ScreenTime as Time, ScreenTimeUpdate } from '@armillary/protocol';
import type { Api } from '../../api.ts';
import type { Translate } from '../../l10n.ts';
import { toast } from '../../app/Toast.tsx';
import { Icon } from '../../app/Menu.tsx';
import { publishScreenTime, readScreenTime } from './client.ts';
import { DialogHead } from './DialogParts.tsx';
import { allowance, minutes } from './screenTimes.ts';

export function ScreenTime({
  api,
  t,
  report,
  close,
}: {
  api: Api;
  t: Translate;
  report: (error: unknown) => void;
  close: () => void;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [time, setTime] = useState<Time>();
  const [week, setWeek] = useState('');
  const [session, setSession] = useState('');
  const [busy, setBusy] = useState(false);
  const adopt = (read: Time) => {
    setTime(read);
    setWeek(String(read.WeekMinutes ?? ''));
    setSession(String(read.SessionMinutes ?? ''));
  };
  useEffect(() => {
    let alive = true;
    void readScreenTime(api)
      .then((value) => alive && adopt(value))
      .catch((error) => alive && report(error));
    return () => {
      alive = false;
    };
  }, [api, report]);
  // The dialog opens with its figures, so it never shows an empty frame.
  useEffect(() => {
    if (time && !dialog.current?.open) dialog.current?.showModal();
  }, [time]);
  if (!time) return null;
  const used = time.ListenMs + time.OperateMs;
  const changed = week !== String(time.WeekMinutes ?? '') || session !== String(time.SessionMinutes ?? '');
  const save = async () => {
    const update: ScreenTimeUpdate = {
      ExpectedRevision: time.Revision,
      ...allowance('WeekMinutes', week),
      ...allowance('SessionMinutes', session),
    };
    setBusy(true);
    try {
      adopt(await publishScreenTime(api, update));
      toast(t('configPublished'));
    } catch (error) {
      report(error);
    } finally {
      setBusy(false);
    }
  };
  const field = (label: string, value: string, change: (value: string) => void) => (
    <label className="screen-time-field">
      <span>{label}</span>
      <input
        type="number"
        min={1}
        max={10080}
        step={1}
        value={value}
        placeholder={t('screenTimeUnlimited')}
        disabled={busy || !api.holds('Sessions:Write')}
        onChange={(event) => change(event.target.value)}
      />
    </label>
  );
  return (
    <dialog ref={dialog} className="device-dialog" aria-label={t('screenTime')} onClose={close}>
      <DialogHead icon="clock" title={t('screenTime')} t={t} close={() => dialog.current?.close()} />
      <section className="screen-time-use">
        <div>
          <strong>{t('screenTimeWeek')}</strong>
          <span>
            {time.WeekMinutes
              ? t('screenTimeOf', { Used: minutes(used), Limit: String(time.WeekMinutes) })
              : t('screenTimeMinutes', { Count: Number(minutes(used)) })}
          </span>
        </div>
        {time.WeekMinutes && (
          <progress
            aria-label={t('screenTimeWeek')}
            max={time.WeekMinutes * 60_000}
            value={Math.min(used, time.WeekMinutes * 60_000)}
          />
        )}
        {(
          [
            ['mic', 'screenTimeListen', time.ListenMs],
            ['keyboard', 'screenTimeOperate', time.OperateMs],
          ] as const
        ).map(([icon, label, spent]) => (
          <div key={label}>
            <span>
              <Icon name={icon} />
              {t(label)}
            </span>
            <span>{t('screenTimeMinutes', { Count: Number(minutes(spent)) })}</span>
          </div>
        ))}
      </section>
      <form
        className="screen-time"
        onSubmit={(event) => {
          event.preventDefault();
          void save();
        }}
      >
        {field(t('screenTimeWeekLimit'), week, setWeek)}
        {field(t('screenTimeSessionLimit'), session, setSession)}
        {api.holds('Sessions:Write') && (
          <div className="device-dialog-foot">
            <button type="submit" className="head-action" disabled={busy || !changed}>
              {t('save')}
            </button>
          </div>
        )}
      </form>
    </dialog>
  );
}
