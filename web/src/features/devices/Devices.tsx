import { useCallback, useEffect, useRef, useState } from 'react';
import type { DeviceFolder, DeviceProgramView, DeviceView } from '@armillary/protocol';
import type { Api } from '../../api.ts';
import { confirmAction } from '../../app/Confirm.tsx';
import { EditorActions } from '../../app/EditorActions.tsx';
import { Icon } from '../../app/Menu.tsx';
import { toast } from '../../app/Toast.tsx';
import { formatDate, type Translate } from '../../l10n.ts';
import { Failure } from '../../protocol.ts';
import { devices } from '../folders/folders.ts';
import { Distance } from '../inspector/parts.tsx';

import { deleteDevice, deleteFolder, renameDevice, revokeDevice, setDevicePrograms } from './client.ts';
import { platformName, renameProblem, shownOrder } from './names.ts';

/** The devices of the signed-in principal with their folders: renaming them, and forgetting devices and folders. */
export function Devices({
  api,
  t,
  report,
  changed,
}: {
  api: Api;
  t: Translate;
  report: (error: unknown) => void;
  /** Reads the Host's lists again, so the workspace choice and the Session list follow a change. */
  changed: () => Promise<void>;
}) {
  // Undefined until the Host has answered once.
  const [items, setItems] = useState<DeviceView[]>(),
    [busy, setBusy] = useState(false),
    [renaming, setRenaming] = useState<string>();
  const current = useRef(api);
  const load = useCallback(
    /** `explain` gives its own text to a refusal that this page can say more about than the fault's code. */
    async (change?: () => Promise<void>, explain?: (error: unknown) => string | undefined) => {
      setBusy(true);
      try {
        try {
          await change?.();
        } finally {
          const list = await devices(api);
          if (current.current === api) setItems(list);
          if (change) void changed().catch(() => undefined);
        }
      } catch (error) {
        if (current.current !== api) return;
        const text = explain?.(error);
        if (text) toast(text, 'bad');
        else report(error);
      } finally {
        if (current.current === api) setBusy(false);
      }
    },
    [api],
  );
  useEffect(() => {
    current.current = api;
    setItems(undefined);
    void load();
  }, [api, load]);
  const manages = api.holds('Sessions:Write');
  const writes = manages && !busy;
  async function rename(device: DeviceView, draft: string) {
    setRenaming(undefined);
    const problem = renameProblem(items ?? [], device.Id, draft);
    if (problem === 'taken') toast(t('deviceNameTakenError'), 'bad');
    if (problem) return;
    await load(async () => {
      const renamed = await renameDevice(api, device.Id, draft);
      toast(t('deviceRenamedTo', { Old: device.Name, Name: renamed.Name }));
    });
  }
  async function forget(device: DeviceView) {
    if (!(await confirmAction(t('deviceDeleteConfirm', { Name: device.Name }), t('deviceDelete')))) return;
    await load(
      async () => {
        await deleteDevice(api, device.Id);
        toast(t('deviceDeleted', { Name: device.Name }));
      },
      // The Host refuses while one of the device's folders has Sessions.
      (error) =>
        error instanceof Failure && error.code === 'Folder.InUse'
          ? t('deviceBusyError', { Name: device.Name })
          : undefined,
    );
  }
  async function revoke(device: DeviceView) {
    if (!(await confirmAction(t('deviceRevokeConfirm', { Name: device.Name }), t('deviceRevokeAction')))) return;
    await load(async () => {
      await revokeDevice(api, device.Id);
      toast(t('deviceRevoked', { Name: device.Name }));
    });
  }
  async function allow(device: DeviceView, program: DeviceProgramView, allowed: boolean) {
    const grants = device.Programs.filter((entry) => (entry.Name === program.Name ? allowed : entry.Allowed)).map(
      (entry) => ({ Name: entry.Name, Sha256: entry.Sha256 }),
    );
    await load(async () => {
      await setDevicePrograms(api, device.Id, grants);
      toast(
        t(allowed ? 'deviceProgramAllowedTo' : 'deviceProgramWithdrawn', { Name: program.Name, Device: device.Name }),
      );
    });
  }
  async function forgetFolder(folder: DeviceFolder) {
    const question = t('folderDeleteConfirm', { Path: folder.Path, Device: folder.Device });
    if (!(await confirmAction(question, t('folderDelete')))) return;
    await load(async () => {
      await deleteFolder(api, folder.DeviceId, folder.Id);
      toast(t('folderDeleted', { Path: folder.Path }));
    });
  }
  return (
    <main className="devices" aria-busy={busy}>
      <header className="devices-head">
        <h1>{t('deviceNoun')}</h1>
        <button
          type="button"
          className="icon-button"
          title={t('refresh')}
          aria-label={t('refresh')}
          disabled={busy}
          onClick={() => void load()}
        >
          <Icon name="refresh" />
        </button>
      </header>
      {items && (
        <div className="device-gallery">
          {shownOrder(items).map((device) => (
            <Card
              key={device.Id}
              device={device}
              others={items}
              t={t}
              manages={manages}
              writes={writes}
              renaming={renaming === device.Id}
              startRename={() => setRenaming(device.Id)}
              cancelRename={() => setRenaming(undefined)}
              rename={(draft) => void rename(device, draft)}
              forget={() => void forget(device)}
              revoke={() => void revoke(device)}
              allow={(program, allowed) => void allow(device, program, allowed)}
              forgetFolder={(folder) => void forgetFolder(folder)}
            />
          ))}
          {items.length === 0 && (
            <div className="device-card new">
              <Icon name="device" />
              <span>{t('deviceConnect')}</span>
              <code>arml device connect</code>
            </div>
          )}
        </div>
      )}
    </main>
  );
}

function Card({
  device,
  others,
  t,
  manages,
  writes,
  renaming,
  startRename,
  cancelRename,
  rename,
  forget,
  revoke,
  allow,
  forgetFolder,
}: {
  device: DeviceView;
  others: DeviceView[];
  t: Translate;
  /** Whether the principal may change devices; `writes` is also false while a change is under way. */
  manages: boolean;
  writes: boolean;
  renaming: boolean;
  startRename: () => void;
  cancelRename: () => void;
  rename: (draft: string) => void;
  forget: () => void;
  revoke: () => void;
  allow: (program: DeviceProgramView, allowed: boolean) => void;
  forgetFolder: (folder: DeviceFolder) => void;
}) {
  const active = device.Membership === 'Active';
  const state = t(
    device.Membership === 'Revoked'
      ? 'deviceMembershipRevoked'
      : device.Membership === 'Expired'
        ? 'deviceMembershipExpired'
        : device.Online
          ? 'deviceOnline'
          : 'deviceOffline',
  );
  const lease = t('deviceLeaseUntil', { Time: formatDate(device.LeaseExpiresAt) });
  const capabilities = device.Capabilities;
  return (
    <article className="device-card" data-online={device.Online} data-membership={device.Membership}>
      <header className="device-top">
        <span className="device-mark" aria-hidden="true">
          <Icon name="device" />
        </span>
        <span className="device-title">
          {renaming ? (
            <NameInput device={device} others={others} t={t} rename={rename} cancel={cancelRename} />
          ) : (
            <button
              type="button"
              className="device-name"
              title={t('deviceRenameAction')}
              disabled={!writes}
              onClick={startRename}
            >
              {device.Name}
            </button>
          )}
          <small>
            <i
              className={`state-dot ${active ? (device.Online ? 'good' : '') : 'bad'}`}
              role="img"
              aria-label={state}
              title={active ? `${state} · ${lease}` : state}
            />
            {!active && <span className="device-membership">{state}</span>}
            <span className="device-number" title={t('deviceNumber')}>
              #{device.Number}
            </span>
            <span>{platformName(device.Platform)}</span>
            <Distance instant={device.SeenAt} label={t('deviceSeen')} />
            <button
              type="button"
              className="device-id"
              title={`${t('deviceCopyId')} · ${device.Id}`}
              onClick={() => void navigator.clipboard?.writeText(device.Id).then(() => toast(t('deviceIdCopied')))}
            >
              {device.Id.slice(0, 8)}
            </button>
          </small>
        </span>
        {manages && (
          <EditorActions
            t={t}
            items={[
              { label: t('deviceRenameAction'), icon: 'write', disabled: !writes, select: startRename },
              ...(device.Membership === 'Revoked'
                ? []
                : [
                    {
                      label: t('deviceRevokeAction'),
                      icon: 'key' as const,
                      danger: true,
                      disabled: !writes,
                      select: revoke,
                    },
                  ]),
              { label: t('deviceDelete'), icon: 'trash', danger: true, disabled: !writes, select: forget },
            ]}
          />
        )}
      </header>
      {(capabilities || device.Jobs > 0) && (
        <ul className="device-specs">
          {capabilities?.Cpus !== undefined && (
            <li title={t('deviceCpus', { Count: capabilities.Cpus })}>
              <Icon name="chip" />
              {capabilities.Cpus}
            </li>
          )}
          {capabilities?.MemoryBytes !== undefined && (
            <li title={t('deviceMemory', { Size: gibibytes(capabilities.MemoryBytes) })}>
              <Icon name="gauge" />
              {gibibytes(capabilities.MemoryBytes)}
            </li>
          )}
          {capabilities?.Gpus.map((gpu, index) => (
            <li key={index} title={gpu.Model}>
              <Icon name="bolt" />
              {gpu.Model.replace(/^NVIDIA (GeForce )?/, '')}
              {gpu.MemoryBytes !== undefined && <small>{gibibytes(gpu.MemoryBytes)}</small>}
            </li>
          ))}
          {device.Jobs > 0 && (
            <li className="device-jobs" title={t('deviceRunningJobs', { Count: device.Jobs })}>
              <Icon name="run" />
              {device.Jobs}
            </li>
          )}
        </ul>
      )}
      {device.Programs.length > 0 && (
        <ul className="device-folders device-programs">
          {device.Programs.map((program) => (
            <li key={program.Name}>
              <Icon name="task" />
              <span className="device-program-name">{program.Name}</span>
              <code title={`${program.Path}\n${program.Sha256}`}>{program.Path}</code>
              {program.Interpreter && (
                <span className="device-program-kind" title={t('deviceProgramInterpreterHint')}>
                  {t('deviceProgramInterpreter')}
                </span>
              )}
              <input
                type="checkbox"
                role="switch"
                checked={program.Allowed}
                disabled={!writes}
                title={t(program.Allowed ? 'deviceProgramAllowed' : 'deviceProgramNotAllowed')}
                aria-label={`${t('deviceProgramAllow')} ${program.Name}`}
                onChange={(event) => allow(program, event.target.checked)}
              />
            </li>
          ))}
        </ul>
      )}
      {device.Folders.length > 0 && (
        <ul className="device-folders">
          {device.Folders.map((folder) => (
            <li key={folder.Id}>
              <Icon name="folder" />
              <code title={folder.Path}>{folder.Path}</code>
              {folder.Sessions > 0 && (
                <span className="device-sessions" title={t('folderSessions', { Count: folder.Sessions })}>
                  <Icon name="session" />
                  {folder.Sessions}
                </span>
              )}
              {manages && (
                <button
                  type="button"
                  className="icon-button danger"
                  title={t('folderDelete')}
                  aria-label={`${t('folderDelete')} ${folder.Path}`}
                  disabled={!writes}
                  onClick={() => forgetFolder(folder)}
                >
                  <Icon name="trash" />
                </button>
              )}
            </li>
          ))}
        </ul>
      )}
    </article>
  );
}

/** A size in GiB, as devices state memory. */
function gibibytes(bytes: number): string {
  return `${Math.round(bytes / 1_073_741_824)} GiB`;
}

/** The name in place, as typed: Enter or leaving the field keeps it, Escape keeps the present name. */
function NameInput({
  device,
  others,
  t,
  rename,
  cancel,
}: {
  device: DeviceView;
  others: DeviceView[];
  t: Translate;
  rename: (draft: string) => void;
  cancel: () => void;
}) {
  const [draft, setDraft] = useState(device.Name);
  const field = useRef<HTMLInputElement>(null);
  // Escape leaves the field too; what it left is not kept.
  const kept = useRef(false);
  useEffect(() => {
    field.current?.focus();
    field.current?.select();
  }, []);
  const problem = renameProblem(others, device.Id, draft);
  const settle = (keep: boolean) => {
    if (kept.current) return;
    kept.current = true;
    if (keep) rename(draft);
    else cancel();
  };
  return (
    <input
      ref={field}
      className="device-name-input"
      value={draft}
      aria-label={t('deviceNewName')}
      aria-invalid={problem === 'taken' || problem === 'empty'}
      title={problem === 'taken' ? t('deviceNameTakenError') : undefined}
      autoFocus
      onChange={(event) => setDraft(event.target.value)}
      onKeyDown={(event) => {
        if (event.key === 'Enter') settle(true);
        else if (event.key === 'Escape') settle(false);
      }}
      onBlur={() => settle(true)}
    />
  );
}
