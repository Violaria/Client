import { useEffect, useRef, useState } from 'react';
import type {
  DeviceView,
  ScreenAssignment,
  ScreenComponent,
  ScreenConfiguration,
  ScreenTargets,
} from '@armillary/protocol';
import type { Api } from '../../api.ts';
import type { Translate } from '../../l10n.ts';
import { Icon } from '../../app/Menu.tsx';
import { Select } from '../../app/Select.tsx';
import { toast } from '../../app/Toast.tsx';
import { confirmAction } from '../../app/Confirm.tsx';
import { DialogHead } from './DialogParts.tsx';
import {
  type Choice,
  pictureChoices,
  initialPicture,
  assign,
  component,
  discover,
  grouped,
  forgetRecord,
  partId,
  register,
  removeScreen,
} from './screenDirectory.ts';

/** A computer a screen can belong to: a paired device, or one recorded by name only. */
export interface Owner {
  Id: string;
  Name: string;
  Record?: boolean;
}
const created = '\u0000new';
const key = (node: string, part: Pick<ScreenComponent, 'Driver' | 'Endpoint'>) => node + '\u0000' + partId(part);

/** Adds a screen to a computer, or changes, moves or removes one. */
export function DisplaySettings({
  api,
  t,
  owners,
  nodes,
  directory,
  owner,
  current,
  pending,
  close,
}: {
  api: Api;
  t: Translate;
  owners: Owner[];
  /** The paired devices online now that can capture. */
  nodes: DeviceView[];
  directory: ScreenTargets;
  /** The computer whose card the dialog was opened from. */
  owner?: string | undefined;
  current?: ScreenAssignment | undefined;
  /** A configuration kept from before screens belonged to a computer. */
  pending?: ScreenConfiguration | undefined;
  close: () => void;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const previous = current?.Configuration ?? pending;
  const [computer, choose] = useState(current?.DeviceId ?? owner ?? '');
  const [newName, nameNew] = useState('');
  const [name, rename] = useState(previous?.Name ?? '');
  const [choices, found] = useState<Choice[]>();
  const [picked, pick] = useState('');
  const [settings, set] = useState<Record<string, string>>({});
  const [attempt, rescan] = useState(0);
  const [saving, busy] = useState(false);
  const [failed, fail] = useState(false);
  useEffect(() => {
    dialog.current?.showModal();
  }, []);
  useEffect(() => {
    let active = true;
    found(undefined);
    void Promise.allSettled(
      nodes.map((node) =>
        discover(api, node.Id, previous, directory.Targets).then(({ Catalog }) =>
          pictureChoices(node, Catalog.Items, current),
        ),
      ),
    ).then((results) => {
      if (!active) return;
      const list = results.flatMap((result) => (result.status === 'fulfilled' ? result.value : []));
      found(list);
      const offered = grouped(list, (item) => item.source, computer).flatMap((group) => group.items);
      const first = initialPicture(offered, current, pending);
      if (first) choosePicture(first, current?.Configuration.Source.Settings);
      else pick('');
    });
    return () => {
      active = false;
    };
  }, [api, attempt]);
  const groups = grouped(choices ?? [], (item) => item.source, computer);
  const usable = groups.flatMap((group) => group.items);
  const choice = usable.find((item) => key(item.node.Id, item.source) === picked);
  function choosePicture(item: Choice, kept?: Record<string, string>) {
    pick(key(item.node.Id, item.source));
    set({ ...component(item.source).Settings, ...kept });
  }
  const ownerName = owners.find((item) => item.Id === (current?.DeviceId ?? owner))?.Name;
  const count = directory.Targets.filter((item) => item.DeviceId === computer).length;
  const fallback = t('screenDefaultName', { Number: String(count + (current ? 0 : 1)) });
  const ready = !!choice && (computer === created ? !!newName.trim() : !!computer) && !saving;
  async function save() {
    if (!choice || !ready) return;
    busy(true);
    fail(false);
    let made: string | undefined;
    try {
      if (computer === created) made = (await register(api, newName.trim())).Id;
      const kept = current?.NodeId === choice.node.Id ? current.Configuration : undefined;
      const Configuration: ScreenConfiguration = {
        ...(previous ?? { TargetId: 'screen-new', BindingRevision: 1, Revision: 0 }),
        Name: name.trim() || fallback,
        Source: { ...component(choice.source), Settings: settings },
        Input: kept && partId(kept.Input) === partId(choice.input) ? kept.Input : component(choice.input),
        Extras: kept?.Extras.filter((part) => choice.extras.some((item) => partId(item) === partId(part))) ?? [],
      };
      await assign(api, { DeviceId: made ?? computer, NodeId: choice.node.Id, Configuration });
      const left = current && owners.find((item) => item.Id === current.DeviceId && item.Record);
      if (
        left &&
        left.Id !== (made ?? computer) &&
        directory.Targets.filter((item) => item.DeviceId === left.Id).length === 1
      )
        await forgetRecord(api, left.Id).catch(() => undefined);
      toast(t('deviceScreenSaved'));
      close();
    } catch {
      if (made) await forgetRecord(api, made).catch(() => undefined);
      fail(true);
    } finally {
      busy(false);
    }
  }
  async function drop() {
    if (!current) return;
    if (!(await confirmAction(t('screenDropConfirm', { Name: current.Configuration.Name }), t('screenDrop')))) return;
    busy(true);
    try {
      await removeScreen(api, current.Configuration);
      const record = owners.find((item) => item.Id === current.DeviceId && item.Record);
      if (record && directory.Targets.filter((item) => item.DeviceId === record.Id).length === 1)
        await forgetRecord(api, record.Id).catch(() => undefined);
      close();
    } catch {
      fail(true);
    } finally {
      busy(false);
    }
  }
  const title = current
    ? t('deviceScreenSettings')
    : owner && ownerName
      ? t('screenAddFor', { Name: ownerName })
      : t('screenAdd');
  return (
    <dialog
      ref={dialog}
      className="device-dialog screen-settings display-settings"
      aria-label={title}
      onCancel={(event) => {
        if (saving) event.preventDefault();
      }}
      onClose={close}
    >
      <DialogHead icon="desktop" title={title} t={t} close={() => !saving && close()} />
      <form
        onSubmit={(event) => {
          event.preventDefault();
          void save();
        }}
      >
        <fieldset disabled={saving}>
          {(!owner || current) && (
            <label>
              {t('screenOwner')}
              <Select value={computer} onChange={(event) => choose(event.target.value)}>
                {!computer && (
                  <option value="" disabled>
                    {t('screenPick')}
                  </option>
                )}
                {owners.map((item) => (
                  <option key={item.Id} value={item.Id}>
                    {item.Name}
                  </option>
                ))}
                <option value={created}>{t('screenNewComputer')}</option>
              </Select>
            </label>
          )}
          {computer === created && (
            <label>
              {t('screenComputerName')}
              <input value={newName} maxLength={96} autoFocus onChange={(event) => nameNew(event.target.value)} />
            </label>
          )}
          <label>
            <span className="display-label">
              {t('screenSource')}
              <button
                type="button"
                className="icon-button"
                title={t('refresh')}
                aria-label={t('refresh')}
                disabled={!choices}
                onClick={() => rescan(attempt + 1)}
              >
                <Icon name="refresh" />
              </button>
            </span>
            <Select
              value={choice ? picked : ''}
              disabled={!usable.length}
              onChange={(event) => {
                const item = choices?.find((entry) => key(entry.node.Id, entry.source) === event.target.value);
                if (item) choosePicture(item);
              }}
            >
              {!choice && (
                <option value="" disabled>
                  {t(!choices ? 'loading' : usable.length ? 'screenPick' : 'deviceScreenNoSource')}
                </option>
              )}
              {groups.map(({ node, items }) => (
                <optgroup
                  key={node?.Id ?? ''}
                  label={node ? t('screenByHardware', { Name: node.Name }) : t('screenBySoftware')}
                >
                  {items.map((item) => (
                    <option key={key(item.node.Id, item.source)} value={key(item.node.Id, item.source)}>
                      {item.source.Title}
                      {items.filter((other) => other.source.Title === item.source.Title).length > 1
                        ? ' · ' + item.source.Endpoint.slice(0, 6)
                        : ''}
                    </option>
                  ))}
                </optgroup>
              ))}
            </Select>
          </label>
          {choice?.source.Parameters.map((parameter) => (
            <label key={parameter.Name}>
              {parameter.Name === 'VideoMode' ? t('screenVideoMode') : parameter.Name}
              {parameter.Choices.length ? (
                <Select
                  value={settings[parameter.Name] ?? parameter.Default}
                  onChange={(event) => set({ ...settings, [parameter.Name]: event.target.value })}
                >
                  {parameter.Choices.map((value) => (
                    <option key={value} value={value}>
                      {value === 'Auto' ? t('screenFieldAuto') : value}
                    </option>
                  ))}
                </Select>
              ) : (
                <input
                  value={settings[parameter.Name] ?? parameter.Default}
                  maxLength={192}
                  onChange={(event) => set({ ...settings, [parameter.Name]: event.target.value })}
                />
              )}
            </label>
          ))}
          <label>
            {t('deviceScreenName')}
            <input
              value={name}
              maxLength={96}
              placeholder={fallback}
              onChange={(event) => rename(event.target.value)}
            />
          </label>
        </fieldset>
        {choices && previous && !choice && (
          <p className="phone-alert" role="status">
            {t('deviceScreenSourceGone')}
          </p>
        )}
        {failed && (
          <p className="phone-alert" role="alert">
            {t('screenConflict')}
          </p>
        )}
        <footer>
          {current && (
            <button type="button" className="danger" disabled={saving} onClick={() => void drop()}>
              <Icon name="trash" />
              {t('screenDrop')}
            </button>
          )}
          <button type="submit" className="primary" disabled={!ready}>
            {t('save')}
          </button>
        </footer>
      </form>
    </dialog>
  );
}
