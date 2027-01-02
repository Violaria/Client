import { useEffect, useRef, useState } from 'react';
import type {
  DeviceView,
  ScreenAssignment,
  ScreenConfiguration,
  ScreenInput,
  ScreenTargets,
} from '@armillary/protocol';
import type { Api } from '../../api.ts';
import type { Translate } from '../../l10n.ts';
import { Icon } from '../../app/Menu.tsx';
import { EditorActions } from '../../app/EditorActions.tsx';
import { confirmAction } from '../../app/Confirm.tsx';
import { DialogHead } from './DialogParts.tsx';
import { forgetRecord, inputState, orderInput, screensManaged, targets } from './screenDirectory.ts';
import { LiveScreen } from './LiveScreen.tsx';
import { endWork } from './client.ts';
import { toast } from '../../app/Toast.tsx';
import { screenKeys } from './screenKeys.ts';
import { DisplaySettings, type Owner } from './DisplaySettings.tsx';
import { InputSettings } from './InputSettings.tsx';
import './phoneDirectory.css';

type Dialog =
  | { kind: 'watch'; screen: ScreenConfiguration }
  | { kind: 'input'; owner: string }
  | { kind: 'edit'; owner?: string; current?: ScreenAssignment; pending?: ScreenConfiguration };

/** The screens and the keyboard and mouse of each computer: a list on its card, and their dialogs. */
export function useDeviceScreens(
  api: Api,
  t: Translate,
  items: DeviceView[] | undefined,
  report: (error: unknown) => void,
) {
  const enabled = screensManaged(api);
  const [result, received] = useState<{ api: Api; data: ScreenTargets }>();
  const [attempt, refresh] = useState(0);
  const [panel, open] = useState<Dialog>();
  const viewer = useRef<HTMLDialogElement>(null);
  const keys = useRef(screenKeys());
  const [paused, mark] = useState<ReadonlyMap<string, boolean>>(new Map());
  const directory = result?.api === api ? result.data : undefined;
  useEffect(() => {
    open(undefined);
    received(undefined);
  }, [api]);
  useEffect(() => {
    if (!enabled || !items) return;
    let active = true;
    targets(api)
      .then((data) => {
        if (active) received({ api, data });
      })
      .catch((error) => {
        if (active) report(error);
      });
    return () => {
      active = false;
    };
  }, [api, items, attempt, enabled]);
  const canControl = api.holds('Phones:Control') && api.holds('Approvals:Write');
  const learn = (id: string, value: boolean | undefined) => mark((known) => new Map(known).set(id, value === true));
  const answering = (directory?.Inputs ?? []).filter((input) =>
    items?.some((device) => device.Id === input.NodeId && device.Online),
  );
  useEffect(() => {
    if (!canControl) return;
    let active = true;
    for (const input of answering)
      inputState(api, input).then(
        (state) => active && learn(input.DeviceId, state.Paused),
        // The dialog tells why a module does not answer.
        () => undefined,
      );
    return () => {
      active = false;
    };
    // The list of devices is read again and again; a module is asked only when it or its settings change.
  }, [api, answering.map((input) => input.DeviceId + input.NodeId + input.Revision).join(), canControl]);
  const order = (input: ScreenInput) =>
    orderInput(api, input, paused.get(input.DeviceId) ? 'Resume' : 'Pause').then(
      (state) => learn(input.DeviceId, state.Paused),
      report,
    );
  useEffect(() => {
    if (panel?.kind !== 'watch') return;
    keys.current = screenKeys();
    viewer.current?.showModal();
  }, [panel]);
  const close = () => {
    open(undefined);
    refresh((count) => count + 1);
  };
  if (!enabled || !directory || !items)
    return {
      add: undefined,
      addInput: () => undefined,
      notice: null,
      records: null,
      dialog: null,
      forDevice: () => null,
    };
  const owners: Owner[] = [
    ...items
      .filter((device) => device.Membership !== 'Revoked')
      .map((device) => ({ Id: device.Id, Name: device.Name })),
    ...directory.Devices.map((device) => ({ ...device, Record: true })),
  ];
  const nodes = items.filter(
    (device) => device.Membership === 'Active' && device.Online && device.Capabilities?.ScreenRegistration,
  );
  const bound = (id: string) => directory.Targets.filter((item) => item.DeviceId === id);
  const add = (owner?: string) => open({ kind: 'edit', ...(owner ? { owner } : {}) });
  const channel = (id: string) => directory.Inputs.find((item) => item.DeviceId === id);
  const control = (owner: string) => open({ kind: 'input', owner });
  const addInput = (id: string) => (channel(id) || !nodes.length ? undefined : () => control(id));
  const watched = panel?.kind === 'watch' ? watching(panel.screen) : undefined;
  function watching(screen: ScreenConfiguration) {
    const owner = directory!.Targets.find((item) => item.Configuration.TargetId === screen.TargetId)?.DeviceId;
    const input = owner === undefined ? undefined : channel(owner);
    if (!input || !canControl || !nodes.some((node) => node.Id === input.NodeId)) return;
    return { input, halted: paused.get(input.DeviceId) === true };
  }
  const forDevice = (id: string) => {
    const screens = bound(id);
    const input = channel(id);
    if (!screens.length && !input) return null;
    const holder = input && items.find((candidate) => candidate.Id === input.NodeId);
    const halted = paused.get(id) === true;
    const turn = t(halted ? 'deviceInputResume' : 'deviceInputPause');
    return (
      <ul className="device-screens">
        {screens.map((item) => {
          const screen = item.Configuration;
          const node = items.find((candidate) => candidate.Id === item.NodeId);
          const live = !!node && nodes.includes(node);
          return (
            <li className="device-screen" key={screen.TargetId}>
              <Icon name="desktop" />
              <span>
                <strong>{screen.Name}</strong>
                <small>
                  {live
                    ? t('screenCapturedBy', { Name: node.Name })
                    : t('screenNodeOffline', { Name: node?.Name ?? '—' })}
                </small>
              </span>
              {canControl && (
                <button
                  type="button"
                  className="icon-button"
                  title={t('phoneWatch')}
                  aria-label={t('phoneWatch')}
                  disabled={!live}
                  onClick={() => open({ kind: 'watch', screen })}
                >
                  <Icon name="eye" />
                </button>
              )}
              <button
                type="button"
                className="icon-button"
                title={t('deviceScreenSettings')}
                aria-label={t('deviceScreenSettings')}
                onClick={() => open({ kind: 'edit', current: item })}
              >
                <Icon name="tune" />
              </button>
            </li>
          );
        })}
        {input && (
          <li className="device-screen">
            <Icon name="keyboard" />
            <span>
              <strong>{t('deviceInputTitle')}</strong>
              <small>
                {halted
                  ? t('deviceInputPaused')
                  : holder && nodes.includes(holder)
                    ? screens.length > 0 && screens.every((item) => item.Placement?.MaximumError === 0)
                      ? t('screenBySoftware')
                      : t(screens.some((item) => !item.Placement) ? 'deviceInputViaUnmeasured' : 'deviceInputVia', {
                          Name: holder.Name,
                        })
                    : t('screenNodeOffline', { Name: holder?.Name ?? '—' })}
              </small>
            </span>
            {canControl && (
              <button
                type="button"
                className="icon-button"
                title={turn}
                aria-label={turn}
                disabled={!holder || !nodes.includes(holder)}
                onClick={() => void order(input)}
              >
                <Icon name={halted ? 'run' : 'pause'} />
              </button>
            )}
            <button
              type="button"
              className="icon-button"
              title={t('deviceInputSettings')}
              aria-label={t('deviceInputSettings')}
              onClick={() => control(id)}
            >
              <Icon name="tune" />
            </button>
          </li>
        )}
      </ul>
    );
  };
  return {
    add,
    addInput,
    notice: directory.Pending.length ? (
      <ul className="device-notices">
        {directory.Pending.map((pending) => (
          <li key={pending.TargetId}>
            <Icon name="desktop" />
            <span>{t('screenPendingNotice', { Name: pending.Name })}</span>
            <button type="button" className="quiet" onClick={() => open({ kind: 'edit', pending })}>
              {t('screenAssignOwner')}
            </button>
          </li>
        ))}
      </ul>
    ) : null,
    records: directory.Devices.map((device) => (
      <article key={device.Id} className="device-card device-record">
        <header className="device-top">
          <span className="device-mark">
            <Icon name="desktop" />
          </span>
          <span className="device-title">
            <strong className="device-name">{device.Name}</strong>
            <small>{t('deviceRecordKind')}</small>
          </span>
          <EditorActions
            t={t}
            items={[
              { label: t('screenAdd'), icon: 'desktop', select: () => add(device.Id) },
              !!addInput(device.Id) && { label: t('deviceInputAdd'), icon: 'keyboard', select: addInput(device.Id)! },
              !bound(device.Id).length && {
                label: t('deviceDelete'),
                icon: 'trash',
                danger: true,
                select: async () => {
                  if (await confirmAction(t('deviceForgetRecord', { Name: device.Name }), t('deviceDelete')))
                    forgetRecord(api, device.Id).then(close, report);
                },
              },
            ]}
          />
        </header>
        {forDevice(device.Id)}
      </article>
    )),
    forDevice,
    dialog:
      panel?.kind === 'edit' ? (
        <DisplaySettings
          api={api}
          t={t}
          owners={owners}
          nodes={nodes}
          directory={directory}
          owner={panel.owner}
          current={panel.current}
          pending={panel.pending}
          close={close}
        />
      ) : panel?.kind === 'input' ? (
        <InputSettings
          api={api}
          t={t}
          computer={owners.find((item) => item.Id === panel.owner)!}
          nodes={nodes}
          directory={directory}
          canCalibrate={canControl}
          changed={() => refresh((count) => count + 1)}
          close={close}
        />
      ) : panel?.kind === 'watch' ? (
        <dialog
          ref={viewer}
          className="device-dialog screen-view"
          aria-label={panel.screen.Name}
          onClose={close}
          onKeyDown={(event) => {
            const pressed = watched && keys.current(event.nativeEvent, performance.now());
            if (!pressed) return;
            event.preventDefault();
            if (pressed !== 'Pause' && pressed !== 'Toggle') return;
            // Both keys stop the input. Only the button gives it back.
            if (watched.halted) close();
            else void order(watched.input);
          }}
        >
          <DialogHead title={panel.screen.Name} t={t} icon="eye" close={close} />
          <LiveScreen
            api={api}
            t={t}
            id={panel.screen.TargetId}
            revision={panel.screen.BindingRevision}
            configuration={panel.screen.Revision}
          />
          {watched && (
            <div className="device-dialog-foot">
              {watched.halted && <span role="status">{t('deviceInputPaused')}</span>}
              <button
                type="button"
                className={watched.halted ? 'head-action' : 'quiet'}
                title={watched.halted ? undefined : t('handoffPauseKeys')}
                aria-keyshortcuts="Control+Space"
                onClick={() => void order(watched.input)}
              >
                <Icon name={watched.halted ? 'run' : 'pause'} />
                {t(watched.halted ? 'handoffResume' : 'handoffPause')}
              </button>
              <button
                type="button"
                className="quiet danger"
                title={t('deviceWorkEndHint')}
                onClick={() =>
                  endWork(api, watched.input.DeviceId).then(
                    (ended) => toast(t(ended ? 'deviceWorkEnded' : 'deviceWorkNone'), ended ? undefined : 'info'),
                    report,
                  )
                }
              >
                <Icon name="stop" />
                {t('deviceWorkEnd')}
              </button>
            </div>
          )}
        </dialog>
      ) : null,
  };
}
