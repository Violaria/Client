import { useEffect, useRef, useState } from 'react';
import type { DeviceView, ScreenComponent, ScreenInput, ScreenInputState, ScreenTargets } from '@armillary/protocol';
import type { Api } from '../../api.ts';
import type { Translate } from '../../l10n.ts';
import { Icon } from '../../app/Menu.tsx';
import { Select } from '../../app/Select.tsx';
import { toast } from '../../app/Toast.tsx';
import { confirmAction } from '../../app/Confirm.tsx';
import { DialogHead } from './DialogParts.tsx';
import { Properties } from './ScreenSettings.tsx';
import {
  type ModuleChoice,
  assignInput,
  calibrate,
  component,
  discover,
  grouped,
  inputState,
  moduleChoices,
  partId,
  recognized,
  removeInput,
} from './screenDirectory.ts';

/** The settings a module starts with: its defaults, and what was saved for it. */
function settled({ module }: ModuleChoice, current: ScreenInput | undefined): ScreenComponent {
  const part = component(module);
  const saved = current && partId(current.Input) === partId(module) ? current.Input.Settings : {};
  const kept = Object.entries(saved).filter(([name]) => name in part.Settings);
  return { ...part, Settings: { ...part.Settings, ...Object.fromEntries(kept) } };
}
const key = ({ node, module }: ModuleChoice) => node.Id + '\u0000' + partId(module);

/** The keyboard and mouse of one computer: which module it is, whether it answers, and where the screens lie. */
export function InputSettings({
  api,
  t,
  computer,
  nodes,
  directory,
  canCalibrate,
  changed,
  close,
}: {
  api: Api;
  t: Translate;
  computer: { Id: string; Name: string };
  /** The paired devices online now that can capture and hold modules. */
  nodes: DeviceView[];
  directory: ScreenTargets;
  canCalibrate: boolean;
  changed: () => void;
  close: () => void;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const current: ScreenInput | undefined = directory.Inputs.find((item) => item.DeviceId === computer.Id);
  const [choices, found] = useState<ModuleChoice[]>();
  const [picked, pick] = useState('');
  const [settings, set] = useState<ScreenComponent>();
  const [attempt, rescan] = useState(0);
  const [state, know] = useState<ScreenInputState | 'silent'>();
  const [work, busy] = useState<'save' | 'calibrate'>();
  const [failed, fail] = useState(false);
  useEffect(() => {
    dialog.current?.showModal();
  }, []);
  useEffect(() => {
    let active = true;
    found(undefined);
    void Promise.allSettled(
      nodes.map((node) =>
        discover(api, node.Id, undefined, []).then(({ Catalog }) =>
          moduleChoices(node, Catalog.Items, directory.Inputs, computer.Id),
        ),
      ),
    ).then((results) => {
      if (!active) return;
      const list = results.flatMap((result) => (result.status === 'fulfilled' ? result.value : []));
      found(list);
      const saved = current && list.find((item) => item.node.Id === current.NodeId && same(item, current));
      const known = list.filter(recognized);
      const first = current ? saved : known.length === 1 ? known[0] : undefined;
      pick(first ? key(first) : '');
    });
    return () => {
      active = false;
    };
  }, [api, attempt]);
  useEffect(() => {
    know(undefined);
    if (!current) return;
    let active = true;
    inputState(api, current).then(
      (answer) => active && know(answer),
      () => active && know('silent'),
    );
    return () => {
      active = false;
    };
  }, [api, current?.DeviceId, current?.Revision, attempt]);
  const choice = choices?.find((item) => key(item) === picked);
  const part = choice && (settings ?? settled(choice, current));
  const unchanged =
    !!current &&
    !!choice &&
    !!part &&
    choice.node.Id === current.NodeId &&
    same(choice, current) &&
    Object.entries(settled(choice, current).Settings).every(([name, value]) => part.Settings[name] === value);
  async function run(kind: 'save' | 'calibrate', action: () => Promise<void>) {
    busy(kind);
    fail(false);
    try {
      await action();
    } catch {
      fail(true);
    } finally {
      busy(undefined);
    }
  }
  const save = () =>
    run('save', async () => {
      if (!choice || !part || unchanged) return;
      await assignInput(api, {
        DeviceId: computer.Id,
        NodeId: choice.node.Id,
        Revision: current?.Revision ?? 0,
        Input: part,
      });
      toast(t('deviceInputSaved'));
      changed();
    });
  const measure = () =>
    run('calibrate', async () => {
      if (!current) return;
      const result = await calibrate(api, current);
      const missed = result.Targets.filter(
        (item) => item.DeviceId === computer.Id && item.NodeId === current.NodeId && !item.Placement,
      );
      if (missed.length)
        toast(
          t('deviceInputCalibrateMissed', { Name: missed.map((item) => item.Configuration.Name).join(', ') }),
          'bad',
        );
      else toast(t('deviceInputCalibrated'));
      changed();
    });
  const drop = async () => {
    if (!current || !(await confirmAction(t('deviceInputDropConfirm', { Name: computer.Name }), t('deviceInputDrop'))))
      return;
    await run('save', async () => {
      await removeInput(api, current);
      close();
    });
  };
  const screens = directory.Targets.filter((item) => item.DeviceId === computer.Id);
  const measurable = screens.some((item) => item.NodeId === current?.NodeId);
  // A place without any error was told by the system, not measured.
  const told = (item: (typeof screens)[number]) => item.Placement?.MaximumError === 0;
  const title = t('deviceInputSettingsFor', { Name: computer.Name });
  const paused = typeof state === 'object' && state.Paused === true;
  const mark = !state ? '' : state === 'silent' ? 'bad' : state.State === 'Ready' && !paused ? 'good' : 'wait';
  const condition = !state
    ? t('loading')
    : state === 'silent'
      ? t('deviceInputSilent')
      : paused
        ? t('deviceInputPaused')
        : state.State === 'Ready'
          ? t('deviceInputReady')
          : t(state.State === 'Blocked' ? 'deviceInputBlocked' : 'deviceInputDetached');
  return (
    <dialog
      ref={dialog}
      className="device-dialog screen-settings display-settings"
      aria-label={title}
      onCancel={(event) => {
        if (work) event.preventDefault();
      }}
      onClose={close}
    >
      <DialogHead icon="keyboard" title={title} t={t} close={() => !work && close()} />
      <form
        onSubmit={(event) => {
          event.preventDefault();
          void save();
        }}
      >
        <fieldset disabled={!!work}>
          <label>
            <span className="display-label">
              {t('deviceInputModule')}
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
              disabled={!choices?.length}
              onChange={(event) => {
                pick(event.target.value);
                set(undefined);
              }}
            >
              {!choice && (
                <option value="" disabled>
                  {t(!choices ? 'loading' : choices.length ? 'screenPick' : 'deviceInputNoModule')}
                </option>
              )}
              {grouped(choices ?? [], (item) => item.module, computer.Id).map(({ node, items }) => (
                <optgroup
                  key={node?.Id ?? ''}
                  label={node ? t('screenByHardware', { Name: node.Name }) : t('screenBySoftware')}
                >
                  {items.map((item) => (
                    <option key={key(item)} value={key(item)}>
                      {item.module.Title}
                      {items.filter((other) => other.module.Title === item.module.Title).length > 1
                        ? ' · ' + item.module.Endpoint.slice(0, 6)
                        : ''}
                    </option>
                  ))}
                </optgroup>
              ))}
            </Select>
          </label>
          {choice && part && (
            <Properties t={t} item={{ ...choice.module, Capabilities: [] }} part={part} update={set} />
          )}
          {current && (
            <p className="input-state" role="status">
              <i className={mark} />
              <span>{condition}</span>
              {typeof state === 'object' &&
                state.Indicators.map((lamp) => <kbd key={lamp}>{lamp.replace('Lock', ' Lock')}</kbd>)}
            </p>
          )}
          {current && screens.length > 0 && (
            <section className="input-places">
              <div className="input-places-head">
                <h4>{t('deviceInputPlaces')}</h4>
                {canCalibrate && !screens.every(told) && (
                  <button
                    type="button"
                    className="quiet"
                    disabled={!measurable || typeof state !== 'object' || state.State !== 'Ready' || paused}
                    title={t('deviceInputCalibrateHint')}
                    onClick={() => void measure()}
                  >
                    {t(work === 'calibrate' ? 'deviceInputCalibrating' : 'deviceInputCalibrate')}
                  </button>
                )}
              </div>
              <ul>
                {screens.map((item) => (
                  <li key={item.Configuration.TargetId}>
                    <i className={item.Placement ? 'good' : 'wait'} />
                    <span>{item.Configuration.Name}</span>
                    <small>
                      {told(item)
                        ? t('deviceInputPlaceTold')
                        : item.Placement
                          ? t('deviceInputPlaceError', { Pixels: (item.Placement.MaximumError / 100).toFixed(1) })
                          : t('deviceInputPlaceMissing')}
                    </small>
                  </li>
                ))}
              </ul>
            </section>
          )}
        </fieldset>
        {choices && current && !choice && (
          <p className="phone-alert" role="status">
            {t('deviceInputModuleGone')}
          </p>
        )}
        {failed && (
          <p className="phone-alert" role="alert">
            {t('deviceInputFailed')}
          </p>
        )}
        <footer>
          {current && (
            <button type="button" className="danger" disabled={!!work} onClick={() => void drop()}>
              <Icon name="trash" />
              {t('deviceInputDrop')}
            </button>
          )}
          <button type="submit" className="primary" disabled={!choice || unchanged || !!work}>
            {t('save')}
          </button>
        </footer>
      </form>
    </dialog>
  );
}
function same({ module }: ModuleChoice, input: ScreenInput) {
  return partId(module) === partId(input.Input);
}
