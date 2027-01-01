import { useEffect, useRef, useState } from 'react';
import type { DeviceView, ScreenAssignment, ScreenConfiguration, ScreenTargets } from '@armillary/protocol';
import { supports, type Api } from '../../api.ts';
import type { Translate } from '../../l10n.ts';
import { Icon } from '../../app/Menu.tsx';
import { EditorActions } from '../../app/EditorActions.tsx';
import { confirmAction } from '../../app/Confirm.tsx';
import { DialogHead } from './DialogParts.tsx';
import { targets, forgetRecord } from './screenDirectory.ts';
import { LiveScreen } from './LiveScreen.tsx';
import { DisplaySettings, type Owner } from './DisplaySettings.tsx';
import './phoneDirectory.css';

type Dialog =
  | { kind: 'watch'; screen: ScreenConfiguration }
  | { kind: 'edit'; owner?: string; current?: ScreenAssignment; pending?: ScreenConfiguration };

/** The screens of each computer: a list on its card, the dialogs that add, change and show them. */
export function useDeviceScreens(
  api: Api,
  t: Translate,
  items: DeviceView[] | undefined,
  report: (error: unknown) => void,
) {
  const enabled =
    api.holds('Devices:Join') &&
    api.holds('Phones:Read') &&
    api.holds('Phones:Manage') &&
    supports(api, 'DeviceScreens');
  const [result, received] = useState<{ api: Api; data: ScreenTargets }>();
  const [attempt, refresh] = useState(0);
  const [panel, open] = useState<Dialog>();
  const viewer = useRef<HTMLDialogElement>(null);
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
  useEffect(() => {
    if (panel?.kind === 'watch') viewer.current?.showModal();
  }, [panel]);
  const close = () => {
    open(undefined);
    refresh((count) => count + 1);
  };
  if (!enabled || !directory || !items)
    return { add: undefined, notice: null, records: null, dialog: null, forDevice: () => null };
  const owners: Owner[] = [
    ...items
      .filter((device) => device.Membership !== 'Revoked')
      .map((device) => ({ Id: device.Id, Name: device.Name })),
    ...directory.Devices.map((device) => ({ ...device, Record: true })),
  ];
  const nodes = items.filter(
    (device) => device.Membership === 'Active' && device.Online && device.Capabilities?.ScreenRegistration,
  );
  const canWatch = api.holds('Phones:Control') && api.holds('Approvals:Write');
  const bound = (id: string) => directory.Targets.filter((item) => item.DeviceId === id);
  const add = (owner?: string) => open({ kind: 'edit', ...(owner ? { owner } : {}) });
  const forDevice = (id: string) => {
    const screens = bound(id);
    if (!screens.length) return null;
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
              {canWatch && (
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
      </ul>
    );
  };
  return {
    add,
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
      ) : panel?.kind === 'watch' ? (
        <dialog ref={viewer} className="device-dialog screen-view" aria-label={panel.screen.Name} onClose={close}>
          <DialogHead title={panel.screen.Name} t={t} icon="eye" close={close} />
          <LiveScreen
            api={api}
            t={t}
            id={panel.screen.TargetId}
            revision={panel.screen.BindingRevision}
            configuration={panel.screen.Revision}
          />
        </dialog>
      ) : null,
  };
}
