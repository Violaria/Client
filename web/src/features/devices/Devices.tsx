import { useCallback, useEffect, useRef, useState, type ReactNode } from 'react';
import type {
  DeviceCapabilities,
  DeviceConnections,
  DeviceFolder,
  DeviceIcon,
  DeviceMemory,
  DeviceMemoryModule,
  DeviceProgramView,
  DeviceView,
  TransferView,
} from '@armillary/protocol';
import { supports, type Api } from '../../api.ts';
import { useDeviceScreens } from './Displays.tsx';
import { confirmAction } from '../../app/Confirm.tsx';
import { EditorActions } from '../../app/EditorActions.tsx';
import { Icon, Menu, type IconName } from '../../app/Menu.tsx';
import { toast } from '../../app/Toast.tsx';
import { formatDate, type Translate } from '../../l10n.ts';
import { Failure } from '../../protocol.ts';
import { devices } from '../folders/folders.ts';
import { Distance } from '../inspector/parts.tsx';

import { Pairing } from './Pairing.tsx';
import { ScreenTime } from './ScreenTime.tsx';
import { Copyable, DialogHead } from './DialogParts.tsx';
import { DeviceMark } from './DeviceMark.tsx';
import { Vacant } from '../../app/Placeholder.tsx';
import {
  connections,
  deleteDevice,
  unmountFolder,
  mountFolder,
  listTransfers,
  renameFolder,
  setFolderMode,
  revokeDevice,
  setDevicePrograms,
  updateDevice,
} from './client.ts';
import {
  counted,
  diskKindName,
  diskSize,
  grouped,
  hardwareName,
  linkSpeed,
  renameProblem,
  shownOrder,
  size,
} from './names.ts';
import { deviceIcons } from './icons.ts';
import { SystemMark, systemDetails, systemName } from './systems.tsx';
import { extraCards, galleryProfiles } from './gallery.ts';

const profiles = galleryProfiles(import.meta.env.VITE_DEVICE_GALLERY);
const readOnly = () => {};

/** The devices of the signed-in principal with their folders: their details, names and icons, and forgetting devices and folders. */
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
    [shown, setShown] = useState<string>(),
    [transfers, setTransfers] = useState<TransferView[]>([]);
  const [links, setLinks] = useState<{ api: Api; report: DeviceConnections }>();
  const [pairing, setPairing] = useState<Api>();
  const [timing, setTiming] = useState(false);
  const screens = useDeviceScreens(api, t, items, report);
  const current = useRef(api);
  const load = useCallback(
    /** `explain` gives its own text to a refusal that this page can say more about than the fault's code. */
    async (change?: () => Promise<void>, explain?: (error: unknown) => string | undefined) => {
      setBusy(true);
      try {
        try {
          await change?.();
        } finally {
          const [list, moved] = await Promise.all([devices(api), listTransfers(api).catch(() => [])]);
          if (current.current === api) {
            setItems(list);
            setTransfers(moved.filter((transfer) => transfer.State === 'Running'));
          }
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
  // Running transfers are followed closely; new ones are looked for now and then.
  const moving = transfers.length > 0;
  useEffect(() => {
    const timer = window.setInterval(
      () => {
        void listTransfers(api)
          .then((moved) => {
            if (current.current === api) setTransfers(moved.filter((transfer) => transfer.State === 'Running'));
          })
          .catch(() => undefined);
      },
      moving ? 2000 : 15000,
    );
    return () => window.clearInterval(timer);
  }, [api, moving]);
  const manages = api.holds('Sessions:Write');
  const writes = manages && !busy;
  async function rename(device: DeviceView, draft: string) {
    const problem = renameProblem(items ?? [], device.Id, draft);
    if (problem === 'taken') toast(t('deviceNameTakenError'), 'bad');
    if (problem) return;
    await load(async () => {
      const renamed = await updateDevice(api, device.Id, { Name: draft.trim() });
      toast(t('deviceRenamedTo', { Old: device.Name, Name: renamed.Name }));
    });
  }
  async function choose(device: DeviceView, icon: DeviceIcon) {
    if ((device.Icon ?? 'Desktop') === icon) return;
    await load(async () => {
      await updateDevice(api, device.Id, { Icon: icon });
      toast(t('deviceIconChanged', { Name: device.Name, Icon: t(deviceIcons[icon].label) }));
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
  async function unmount(folder: DeviceFolder) {
    const question = t('folderDeleteConfirm', { Path: folder.Path, Device: folder.Device, Count: folder.Sessions });
    if (!(await confirmAction(question, t('folderDelete')))) return;
    await load(async () => {
      await unmountFolder(api, folder.DeviceId, folder.Id);
      toast(t('folderDeleted', { Path: folder.Path }));
    });
  }
  async function mount(folder: DeviceFolder) {
    await load(async () => {
      await mountFolder(api, folder.DeviceId, folder.Id);
      toast(t('folderMounted', { Path: folder.Path }));
    });
  }
  async function mountMode(folder: DeviceFolder, readOnly: boolean) {
    await load(async () => {
      await setFolderMode(api, folder.DeviceId, folder.Id, readOnly ? 'ReadOnly' : 'ReadWrite');
      toast(
        t('folderModeChanged', { Path: folder.Path, Mode: t(readOnly ? 'folderModeReadOnly' : 'folderModeReadWrite') }),
      );
    });
  }
  async function nameMount(folder: DeviceFolder, name: string) {
    await load(async () => {
      const named = await renameFolder(api, folder.DeviceId, folder.Id, name);
      toast(t('folderRenamed', { Name: named.Name ?? folderName(named.Path) }));
    });
  }
  const [preview, setPreview] = useState<string>();
  const cards = items ? extraCards(items, profiles) : [];
  const selectedCard = cards.find((card) => card.Id === preview);
  const shownDevice = items?.find((device) => device.Id === shown);
  return (
    <main className="devices" aria-busy={busy}>
      <header className="devices-head">
        <h1>{t('deviceNoun')}</h1>
        {screens.add && (
          <button
            type="button"
            className="head-action head-secondary"
            title={t('screenAdd')}
            aria-label={t('screenAdd')}
            onClick={() => screens.add?.()}
          >
            <Icon name="desktop" />
            <span className="wide-only">{t('screenAdd')}</span>
          </button>
        )}
        {api.holds('Sessions:Read') && (
          <button
            type="button"
            className="icon-button"
            title={t('deviceConnections')}
            aria-label={t('deviceConnections')}
            disabled={busy}
            onClick={async () => {
              setBusy(true);
              try {
                const result = await connections(api);
                if (current.current === api) setLinks({ api, report: result });
              } catch (e) {
                if (current.current === api) report(e);
              } finally {
                if (current.current === api) setBusy(false);
              }
            }}
          >
            <Icon name="link" />
          </button>
        )}
        {supports(api, 'ScreenTime') && api.holds('Sessions:Read') && (
          <button
            type="button"
            className="icon-button"
            title={t('screenTime')}
            aria-label={t('screenTime')}
            onClick={() => setTiming(true)}
          >
            <Icon name="clock" />
          </button>
        )}
        {api.holds('Devices:Join') && (
          <button type="button" className="head-action" disabled={busy || !items} onClick={() => setPairing(api)}>
            <Icon name="plus" />
            {t('devicePair')}
          </button>
        )}
        <button
          type="button"
          className="icon-button"
          title={t('refresh')}
          aria-label={t('refresh')}
          disabled={busy}
          onClick={() => {
            void load();
          }}
        >
          <Icon name="refresh" />
        </button>
      </header>
      {screens.notice}
      {items && (
        <div className="device-gallery">
          {shownOrder(items).map((device) => (
            <Card
              key={device.Id}
              device={device}
              screens={screens.forDevice(device.Id)}
              addScreen={screens.add && device.Membership !== 'Revoked' ? () => screens.add?.(device.Id) : undefined}
              addInput={device.Membership !== 'Revoked' ? screens.addInput(device.Id) : undefined}
              transfers={transfers.filter(
                (transfer) => transfer.From.Device === device.Id || transfer.To.Device === device.Id,
              )}
              t={t}
              manages={manages}
              writes={writes}
              open={() => setShown(device.Id)}
              forget={() => void forget(device)}
              revoke={() => void revoke(device)}
              allow={(program, allowed) => void allow(device, program, allowed)}
              unmount={(folder) => void unmount(folder)}
              mount={(folder) => void mount(folder)}
              mountMode={(folder, readOnly) => void mountMode(folder, readOnly)}
              nameMount={(folder, name) => void nameMount(folder, name)}
            />
          ))}
          {screens.records}
          {cards.map((device) => (
            <Card
              key={device.Id}
              device={device}
              transfers={[]}
              t={t}
              manages={false}
              writes={false}
              open={() => setPreview(device.Id)}
              forget={readOnly}
              revoke={readOnly}
              allow={readOnly}
              unmount={readOnly}
              mount={readOnly}
              mountMode={readOnly}
              nameMount={readOnly}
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
      {items && pairing === api && api.holds('Devices:Join') && (
        <Pairing api={api} items={items} t={t} close={() => setPairing(undefined)} />
      )}
      {links?.api === api && api.holds('Sessions:Read') && (
        <Connections t={t} data={links.report} items={items ?? []} close={() => setLinks(undefined)} />
      )}
      {selectedCard && (
        <DeviceDetails
          key={selectedCard.Id}
          device={selectedCard}
          t={t}
          writes={false}
          close={() => setPreview(undefined)}
          rename={readOnly}
          choose={readOnly}
        />
      )}
      {screens.dialog}
      {timing && <ScreenTime api={api} t={t} report={report} close={() => setTiming(false)} />}
      {shownDevice && (
        <DeviceDetails
          key={shownDevice.Id}
          device={shownDevice}
          t={t}
          writes={writes}
          close={() => setShown(undefined)}
          rename={(draft) => void rename(shownDevice, draft)}
          choose={(icon) => void choose(shownDevice, icon)}
        />
      )}
    </main>
  );
}

function Card({
  device,
  screens,
  addScreen,
  addInput,
  transfers,
  t,
  manages,
  writes,
  open,
  forget,
  revoke,
  allow,
  unmount,
  mount,
  mountMode,
  nameMount,
}: {
  device: DeviceView;
  screens?: React.ReactNode;
  addScreen?: (() => void) | undefined;
  addInput?: (() => void) | undefined;
  /** The running transfers this device sends or receives. */
  transfers: TransferView[];
  t: Translate;
  /** Whether the principal may change devices; `writes` is also false while a change is under way. */
  manages: boolean;
  writes: boolean;
  /** Opens the device's details, where it is renamed and its icon chosen. */
  open: () => void;
  forget: () => void;
  revoke: () => void;
  allow: (program: DeviceProgramView, allowed: boolean) => void;
  unmount: (folder: DeviceFolder) => void;
  mount: (folder: DeviceFolder) => void;
  /** Mounts a folder read-only or read-write on the Host's side. */
  mountMode: (folder: DeviceFolder, readOnly: boolean) => void;
  nameMount: (folder: DeviceFolder, name: string) => void;
}) {
  /** The folder whose name is being edited. */
  const [naming, setNaming] = useState<string | null>(null);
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
        <button
          type="button"
          className="device-mark"
          title={t('deviceOpenDetails')}
          aria-label={t('deviceOpenDetails')}
          onClick={open}
        >
          <Icon name={deviceIcons[device.Icon ?? 'Desktop'].icon} />
        </button>
        <span className="device-title">
          <button type="button" className="device-name" title={t('deviceOpenDetails')} onClick={open}>
            {device.Name}
          </button>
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
            <span className="device-system" title={systemDetails(device.Capabilities?.System, device.Platform)}>
              <SystemMark system={device.Capabilities?.System} platform={device.Platform} />
              <span>{systemName(device.Capabilities?.System, device.Platform)}</span>
            </span>
            <Distance instant={device.SeenAt} label={t('deviceSeen')} />
            {device.Jobs > 0 && (
              <span className="device-jobs" title={`${t('deviceSpecJobs')} · ${device.Jobs}`}>
                <Icon name="run" />
                {device.Jobs}
              </span>
            )}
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
        {(manages || addScreen) && (
          <EditorActions
            t={t}
            items={[
              addScreen && { label: t('screenAdd'), icon: 'desktop', select: addScreen },
              addInput && { label: t('deviceInputAdd'), icon: 'keyboard', select: addInput },
              ...(!manages
                ? []
                : device.Membership === 'Revoked'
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
              manages && { label: t('deviceDelete'), icon: 'trash', danger: true, disabled: !writes, select: forget },
            ]}
          />
        )}
      </header>
      {screens}
      <ul className="device-specs">
        <ComputeRows capabilities={capabilities} t={t} />
      </ul>
      {transfers.length > 0 && (
        <ul className="device-moves">
          {transfers.map((transfer) => (
            <Move key={transfer.Id} transfer={transfer} sends={transfer.From.Device === device.Id} t={t} />
          ))}
        </ul>
      )}
      <div className="device-reach">
        <span
          className={`reach-tile${capabilities?.ShellAccess ? ' on' : ''}`}
          title={`${t('deviceSpecShell')} · ${t(capabilities?.ShellAccess ? 'deviceSpecShellAllowed' : 'deviceProgramNotAllowed')}`}
        >
          <Icon name="terminal" />
          <span>{t('deviceSpecShell')}</span>
          <b>{t(capabilities?.ShellAccess ? 'deviceSpecShellAllowed' : 'deviceProgramNotAllowed')}</b>
        </span>
        <Menu
          panel
          className="reach-tile"
          label={t('deviceReachPrograms')}
          disabled={device.Programs.length === 0}
          content={
            <ul className="reach-list">
              {device.Programs.map((program) => (
                <li key={program.Name}>
                  <Icon name="run" />
                  <span className="reach-name">
                    <strong>{program.Name}</strong>
                    <code title={`${program.Path}\n${program.Sha256}`}>{program.Path}</code>
                  </span>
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
          }
        >
          <Icon name="run" />
          <span>{t('deviceReachPrograms')}</span>
          <b>
            {device.Programs.length === 0
              ? '—'
              : `${device.Programs.filter((program) => program.Allowed).length}/${device.Programs.length}`}
          </b>
        </Menu>
        <Menu
          panel
          className="reach-tile"
          label={t('deviceReachWorkspaces')}
          disabled={device.Folders.length === 0}
          content={
            <ul className="reach-list">
              {device.Folders.map((folder) => (
                <li
                  key={folder.Id}
                  className={folder.Unmounted ? 'unmounted' : folder.Mode === 'ReadOnly' ? 'read-only' : undefined}
                >
                  <Icon name={folder.Mode === 'ReadOnly' && !folder.Unmounted ? 'lock' : 'folder'} />
                  <span className="reach-name">
                    {naming === folder.Id ? (
                      <input
                        className="reach-rename"
                        autoFocus
                        defaultValue={folder.Name ?? ''}
                        placeholder={folderName(folder.Path)}
                        aria-label={`${t('folderRename')} ${folder.Path}`}
                        onKeyDown={(event) => {
                          if (event.key === 'Escape') setNaming(null);
                          if (event.key !== 'Enter') return;
                          setNaming(null);
                          nameMount(folder, event.currentTarget.value);
                        }}
                        onBlur={() => setNaming(null)}
                      />
                    ) : (
                      <strong>{folder.Name ?? folderName(folder.Path)}</strong>
                    )}
                    <code title={folder.Path}>{folder.Path}</code>
                  </span>
                  {folder.Unmounted ? (
                    <span className="mount-mode">{t('folderUnmounted')}</span>
                  ) : (
                    folder.Mode === 'ReadOnly' && <span className="mount-mode">{t('folderModeReadOnly')}</span>
                  )}
                  {folder.Sessions > 0 && (
                    <span className="device-sessions" title={t('folderSessions', { Count: folder.Sessions })}>
                      <Icon name="session" />
                      {folder.Sessions}
                    </span>
                  )}
                  {manages && !folder.Unmounted && (
                    <input
                      type="checkbox"
                      role="switch"
                      checked={folder.Mode === 'ReadOnly'}
                      disabled={!writes || folder.DeviceMode === 'ReadOnly'}
                      title={t(folder.DeviceMode === 'ReadOnly' ? 'folderModeDeviceLocked' : 'folderReadOnlySwitch')}
                      aria-label={`${t('folderReadOnlySwitch')} ${folder.Path}`}
                      onChange={(event) => mountMode(folder, event.target.checked)}
                    />
                  )}
                  {manages && (
                    <button
                      type="button"
                      className="icon-button"
                      title={t('folderRename')}
                      aria-label={`${t('folderRename')} ${folder.Path}`}
                      disabled={!writes}
                      onClick={() => setNaming(folder.Id)}
                    >
                      <Icon name="write" />
                    </button>
                  )}
                  {manages &&
                    (folder.Unmounted ? (
                      <button
                        type="button"
                        className="icon-button"
                        title={t('folderMount')}
                        aria-label={`${t('folderMount')} ${folder.Path}`}
                        disabled={!writes}
                        onClick={() => mount(folder)}
                      >
                        <Icon name="plug" />
                      </button>
                    ) : (
                      <button
                        type="button"
                        className="icon-button"
                        title={t('folderDelete')}
                        aria-label={`${t('folderDelete')} ${folder.Path}`}
                        disabled={!writes}
                        onClick={() => unmount(folder)}
                      >
                        <Icon name="eject" />
                      </button>
                    ))}
                </li>
              ))}
            </ul>
          }
        >
          <Icon name="folder" />
          <span>{t('deviceReachWorkspaces')}</span>
          <b>
            {device.Folders.length === 0 ? '—' : device.Folders.length}
            {device.Folders.some((folder) => folder.Mode === 'ReadOnly') && (
              <span className="reach-lock" title={t('folderModeReadOnly')}>
                <Icon name="lock" />
              </span>
            )}
          </b>
        </Menu>
      </div>
    </article>
  );
}

/** The last part of a folder's path, as its name until one is given. */
function folderName(path: string): string {
  return path.split(/[\\/]/).filter(Boolean).pop() ?? path;
}

/** A running transfer on the card of one of its ends: what moves, to or from which device, and how far. */
function Move({ transfer, sends, t }: { transfer: TransferView; sends: boolean; t: Translate }) {
  const other = sends ? transfer.To : transfer.From;
  const name = transfer.From.Path.split(/[\\/]/).pop() || transfer.From.Path;
  const share = transfer.Bytes > 0 ? transfer.DeliveredBytes / transfer.Bytes : 1;
  const way =
    transfer.Mode === 'Relay'
      ? t('transferRelay')
      : transfer.Mode === 'Bridge'
        ? t('transferBridge')
        : transfer.Endpoint
          ? t('transferDirect', { Endpoint: transfer.Endpoint })
          : t(transfer.State === 'Running' ? 'transferDirectTrying' : 'transferDirectPlain');
  const hint = [
    `#${transfer.From.Number} ${transfer.From.Name}:${transfer.From.Path}`,
    `→ #${transfer.To.Number} ${transfer.To.Name}:${transfer.To.Path}`,
    t('transferProgress', { Done: size(transfer.DeliveredBytes), Total: size(transfer.Bytes) }),
    way,
  ].join('\n');
  return (
    <li title={hint}>
      <Icon name={sends ? 'send' : 'import'} />
      <span className="device-move-name">{name}</span>
      <span className="device-move-other">
        {sends ? '→' : '←'} #{other.Number} {other.Name}
      </span>
      <span className="transfer-meter">
        <i style={{ inlineSize: `${Math.round(share * 100)}%` }} />
      </span>
      <small>{Math.floor(share * 100)}%</small>
    </li>
  );
}

const memoryModules: Record<DeviceMemoryModule, string> = {
  Rdimm: 'RDIMM',
  Lrdimm: 'LRDIMM',
  Udimm: 'UDIMM',
  SoDimm: 'SO-DIMM',
};

/** The generation and module type of memory, such as `DDR5 RDIMM`. */
function memoryName(memory: DeviceMemory | undefined): string | undefined {
  const name = [memory?.Kind, memory?.Module && memoryModules[memory.Module]].filter(Boolean).join(' ');
  return name || undefined;
}

/** How many modules there are and the speed they run at. */
function memoryNote(memory: DeviceMemory | undefined, t: Translate): string | undefined {
  const parts = [
    memory?.Modules !== undefined && t('deviceMemoryModules', { Count: memory.Modules }),
    memory?.SpeedMts !== undefined && `${memory.SpeedMts} MT/s`,
  ].filter((part): part is string => typeof part === 'string');
  return parts.length > 0 ? parts.join(' · ') : undefined;
}

/** A size in GiB, as devices state memory. */
function gibibytes(bytes: number): string {
  return `${Math.round(bytes / 1_073_741_824)} GiB`;
}

/** The processors, memory and GPUs of a device, as rows of its card; processors and GPUs of one model share a row. */
function ComputeRows({ capabilities, t }: { capabilities: DeviceCapabilities | undefined; t: Translate }) {
  // Each kind has one row, so cards stand at one height; further models are counted on the first.
  const processors = grouped(capabilities?.Processors ?? [], (cpu) => `${cpu.Model}\t${cpu.Cores}\t${cpu.Threads}`);
  const gpus = grouped(capabilities?.Gpus ?? [], (gpu) => `${gpu.Model}\t${gpu.MemoryBytes}`);
  const more = (count: number) => (count > 1 ? ` +${count - 1}` : '');
  const cpu = processors[0];
  const gpu = gpus[0];
  const cores = processors.reduce((sum, { item, count }) => sum + (item.Cores ?? 0) * count, 0);
  const threads = processors.reduce((sum, { item, count }) => sum + (item.Threads ?? 0) * count, 0);
  const video = gpus.reduce((sum, { item, count }) => sum + (item.MemoryBytes ?? 0) * count, 0);
  return (
    <>
      <li>
        <Icon name="chip" />
        <span title={processors.map(({ item }) => item.Model).join('\n')}>
          {cpu ? counted(hardwareName(cpu.item.Model), cpu.count) + more(processors.length) : t('deviceSpecCpu')}
        </span>
        <span>
          {cores > 0 && threads > 0
            ? t('deviceSpecCoresThreads', { Cores: String(cores), Threads: String(threads) })
            : capabilities?.Cpus !== undefined
              ? t('deviceSpecThreads', { Count: capabilities.Cpus })
              : '—'}
        </span>
      </li>
      <li>
        <Icon name="ram" />
        <span>{memoryName(capabilities?.Memory) ?? t('deviceSpecMemory')}</span>
        <span>{capabilities?.MemoryBytes !== undefined ? gibibytes(capabilities.MemoryBytes) : '—'}</span>
      </li>
      <li className={gpu ? undefined : 'absent'}>
        <Icon name="gpu" />
        <span title={gpus.map(({ item }) => item.Model).join('\n')}>
          {gpu ? counted(hardwareName(gpu.item.Model), gpu.count) + more(gpus.length) : t('deviceSpecGpu')}
        </span>
        <span>{video > 0 ? gibibytes(video) : '—'}</span>
      </li>
    </>
  );
}

/** A device's details: its name and icon, which are changed here, and its hardware. */
function DeviceDetails({
  device,
  t,
  writes,
  close,
  rename,
  choose,
}: {
  device: DeviceView;
  t: Translate;
  writes: boolean;
  close: () => void;
  rename: (draft: string) => void;
  choose: (icon: DeviceIcon) => void;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  useEffect(() => dialog.current?.showModal(), []);
  const [draft, setDraft] = useState(device.Name);
  useEffect(() => setDraft(device.Name), [device.Name]);
  const capabilities = device.Capabilities;
  const chosen = device.Icon ?? 'Desktop';
  const keep = () => {
    if (draft.trim() && draft.trim() !== device.Name) rename(draft);
    else setDraft(device.Name);
  };
  const facts: [string, ReactNode][] = [];
  const system = capabilities?.System;
  if (system && (system.Build || system.Base || system.Kernel))
    facts.push([
      t('deviceSpecSystem'),
      <div key="system" className="device-spec">
        <SystemMark system={system} platform={device.Platform} />
        <span>
          {systemName(system, device.Platform)}
          {system.Base && <small>{t('deviceSystemBase', { Base: system.Base })}</small>}
        </span>
        <span>{system.Build ?? ''}</span>
        {system.Kernel && (
          <code>
            <span>{t('deviceSystemKernel', { Kernel: system.Kernel })}</span>
          </code>
        )}
      </div>,
    ]);
  if (capabilities) {
    const processors = capabilities.Processors ?? [];
    for (const { item: cpu, count } of grouped(processors, (cpu) => `${cpu.Model}\t${cpu.Cores}\t${cpu.Threads}`))
      facts.push([
        t('deviceSpecCpu'),
        <Spec
          key={`cpu${cpu.Model}`}
          icon="chip"
          name={counted(hardwareName(cpu.Model), count)}
          title={cpu.Model}
          amount={
            cpu.Cores !== undefined && cpu.Threads !== undefined
              ? t('deviceSpecCoresThreads', { Cores: String(cpu.Cores * count), Threads: String(cpu.Threads * count) })
              : ''
          }
        />,
      ]);
    if (processors.length === 0 && capabilities.Cpus !== undefined)
      facts.push([
        t('deviceSpecCpu'),
        <Spec key="cpu" icon="chip" name="" amount={t('deviceSpecThreads', { Count: capabilities.Cpus })} />,
      ]);
    if (capabilities.MemoryBytes !== undefined)
      facts.push([
        t('deviceSpecMemory'),
        <Spec
          key="memory"
          icon="ram"
          name={memoryName(capabilities.Memory) ?? ''}
          note={memoryNote(capabilities.Memory, t)}
          amount={gibibytes(capabilities.MemoryBytes)}
        />,
      ]);
    for (const { item: gpu, count } of grouped(capabilities.Gpus, (gpu) => `${gpu.Model}\t${gpu.MemoryBytes}`))
      facts.push([
        t('deviceSpecGpu'),
        <Spec
          key={`gpu${gpu.Model}${gpu.MemoryBytes}`}
          icon="gpu"
          name={counted(hardwareName(gpu.Model), count)}
          title={gpu.Model}
          amount={gpu.MemoryBytes !== undefined ? gibibytes(gpu.MemoryBytes) : ''}
        />,
      ]);
    for (const { item: disk, count } of grouped(
      capabilities.Disks ?? [],
      (disk) => `${disk.Model}\t${disk.Bytes}\t${disk.Kind}`,
    ))
      facts.push([
        t('deviceSpecDisks'),
        <Spec
          key={`disk${disk.Model}${disk.Bytes}${disk.Kind}`}
          icon="disk"
          name={counted(disk.Model, count)}
          note={disk.Kind && diskKindName(disk.Kind)}
          amount={disk.Bytes !== undefined ? diskSize(disk.Bytes) : ''}
        />,
      ]);
    for (const adapter of capabilities.Adapters ?? [])
      facts.push([
        t('deviceSpecNetwork'),
        <Spec
          key={`nic${adapter.Name}`}
          icon={adapter.Kind === 'Wireless' ? 'wireless' : 'ethernet'}
          name={adapter.Model ?? adapter.Name}
          title={adapter.Name}
          amount={adapter.SpeedMbps !== undefined ? linkSpeed(adapter.SpeedMbps) : ''}
          lines={adapter.Addresses}
        />,
      ]);
  }
  // Rows of one kind share their heading, written once.
  const sections = facts.reduce<{ heading: string; rows: ReactNode[] }[]>((all, [heading, row]) => {
    const last = all[all.length - 1];
    if (last?.heading === heading) last.rows.push(row);
    else all.push({ heading, rows: [row] });
    return all;
  }, []);
  return (
    <dialog ref={dialog} className="branch-dialog device-details" aria-label={t('deviceDetails')} onClose={close}>
      <header>
        <span className="device-details-mark" aria-hidden="true">
          <Icon name={deviceIcons[chosen].icon} />
        </span>
        <input
          className="device-details-name"
          value={draft}
          readOnly={!writes}
          aria-label={t('deviceNewName')}
          spellCheck={false}
          onChange={(event) => setDraft(event.target.value)}
          onBlur={keep}
          onKeyDown={(event) => {
            if (event.key === 'Enter') event.currentTarget.blur();
            else if (event.key === 'Escape' && draft !== device.Name) {
              // Escape gives the name back first; a second Escape closes the dialog.
              event.preventDefault();
              setDraft(device.Name);
            }
          }}
        />
        <button type="button" className="icon-button" aria-label={t('workbenchClosePane')} onClick={close}>
          <Icon name="close" />
        </button>
      </header>
      <p className="device-details-meta">
        <span>#{device.Number}</span>
        <span className="device-system">
          <SystemMark system={capabilities?.System} platform={device.Platform} />
          <span>{systemName(capabilities?.System, device.Platform)}</span>
        </span>
        <button
          type="button"
          className="device-id"
          title={t('deviceCopyId')}
          onClick={() => void navigator.clipboard?.writeText(device.Id).then(() => toast(t('deviceIdCopied')))}
        >
          {device.Id}
        </button>
      </p>
      <div className="device-icon-choice" role="radiogroup" aria-label={t('deviceIconLabel')}>
        {(Object.keys(deviceIcons) as DeviceIcon[]).map((icon) => (
          <button
            key={icon}
            type="button"
            role="radio"
            aria-checked={icon === chosen}
            disabled={!writes}
            onClick={() => choose(icon)}
          >
            <Icon name={deviceIcons[icon].icon} />
            <span>{t(deviceIcons[icon].label)}</span>
          </button>
        ))}
      </div>
      {sections.length > 0 && (
        <dl className="device-facts">
          {sections.map(({ heading, rows }) => (
            <div key={heading}>
              <dt>{heading}</dt>
              <dd>{rows}</dd>
            </div>
          ))}
        </dl>
      )}
      <p className="device-details-times">
        <span>
          {t('deviceSeen')} {formatDate(device.SeenAt)}
        </span>
        {device.Membership === 'Active' && (
          <span>{t('deviceLeaseUntil', { Time: formatDate(device.LeaseExpiresAt) })}</span>
        )}
        {device.CapabilitiesAt && <span>{t('deviceCapabilitiesAt', { Time: formatDate(device.CapabilitiesAt) })}</span>}
      </p>
    </dialog>
  );
}

/** One piece of hardware: its icon, name and amount, and further lines such as addresses. */
function Spec({
  icon,
  name,
  title,
  note,
  amount,
  lines,
}: {
  icon: IconName;
  name: string;
  title?: string;
  note?: string;
  amount: string;
  lines?: string[];
}) {
  return (
    <div className="device-spec">
      <Icon name={icon} />
      <span title={title}>
        {name}
        {note && <small>{note}</small>}
      </span>
      <span>{amount}</span>
      {lines && lines.length > 0 && (
        <code>
          {lines.map((line) => (
            <span key={line}>{line}</span>
          ))}
        </code>
      )}
    </div>
  );
}

/** An explicit snapshot, never a claim about how a remote node verified its proxy. */
function Connections({
  t,
  data,
  items,
  close,
}: {
  t: Translate;
  data: DeviceConnections;
  items: DeviceView[];
  close: () => void;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  useEffect(() => dialog.current?.showModal(), []);
  return (
    <dialog ref={dialog} className="device-dialog" aria-label={t('deviceConnections')} onClose={close}>
      <DialogHead icon="link" title={t('deviceConnections')} t={t} close={() => dialog.current?.close()} />
      <dl className="device-facts">
        <div>
          <dt>{t('devicePairHost')}</dt>
          <dd>
            <Copyable text={data.HostId} t={t} />
          </dd>
        </div>
        {data.Bind && (
          <div>
            <dt>{t('deviceListenerLabel')}</dt>
            <dd>
              <code>{data.Bind}</code>
            </dd>
          </div>
        )}
      </dl>
      {!data.Bind ? (
        <p className="device-dialog-note">{t('devicePairDisabled')}</p>
      ) : data.Items.length === 0 ? (
        <Vacant icon="link" label={t('deviceNoLinks')} />
      ) : (
        <ul className="device-links">
          {data.Items.map((link) => {
            const d = items.find((item) => item.Id === link.DeviceId);
            return (
              <li key={link.DeviceId}>
                <DeviceMark id={link.DeviceId} />
                <strong>{d ? `#${d.Number} ${d.Name}` : link.DeviceId}</strong>
                <span className="device-link-tags">
                  <span>{link.Carrier === 'Tcp' ? 'TCP' : 'WebSocket'}</span>
                  <span>TLS {link.TlsVersion}</span>
                  <span>{link.KeyExchange}</span>
                  <span className="good" title={t('deviceDualSignedHint')}>
                    <Icon name="shield" />
                    {t('deviceDualSigned')}
                  </span>
                </span>
              </li>
            );
          })}
        </ul>
      )}
      {data.Bind && (
        <details className="device-switch">
          <summary>{t('deviceFromEndpoint')}</summary>
          <p className="device-dialog-note">{t('deviceSwitchHelp')}</p>
          <Copyable block text="arml device verify --endpoint NEW --trust-file host.json" t={t} />
          <Copyable block text="arml device connect --endpoint NEW --from-endpoint OLD --trust-file host.json" t={t} />
        </details>
      )}
    </dialog>
  );
}
