import { SandboxControls } from './SandboxControls.tsx';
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
  SandboxView,
  TransferView,
} from '@armillary/protocol';
import type { Api } from '../../api.ts';
import { confirmAction } from '../../app/Confirm.tsx';
import { EditorActions } from '../../app/EditorActions.tsx';
import { Icon, type IconName } from '../../app/Menu.tsx';
import { toast } from '../../app/Toast.tsx';
import { formatDate, type Translate } from '../../l10n.ts';
import { Failure } from '../../protocol.ts';
import { devices } from '../folders/folders.ts';
import { Distance } from '../inspector/parts.tsx';

import { Pairing } from './Pairing.tsx';
import {
  connections,
  deleteDevice,
  deleteFolder,
  listSandboxes,
  listTransfers,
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
  platformName,
  renameProblem,
  shownOrder,
  size,
} from './names.ts';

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
  const [refresh, setRefresh] = useState(0);
  const [links, setLinks] = useState<{ api: Api; report: DeviceConnections }>();
  const [pairing, setPairing] = useState<Api>();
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
  async function forgetFolder(folder: DeviceFolder) {
    const question = t('folderDeleteConfirm', { Path: folder.Path, Device: folder.Device });
    if (!(await confirmAction(question, t('folderDelete')))) return;
    await load(async () => {
      await deleteFolder(api, folder.DeviceId, folder.Id);
      toast(t('folderDeleted', { Path: folder.Path }));
    });
  }
  const shownDevice = items?.find((device) => device.Id === shown);
  return (
    <main className="devices" aria-busy={busy}>
      <header className="devices-head">
        <h1>{t('deviceNoun')}</h1>
        {api.holds('Sessions:Read') && (
          <button
            type="button"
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
            {t('deviceConnections')}
          </button>
        )}
        {api.holds('Devices:Join') && (
          <button type="button" disabled={busy || !items} onClick={() => setPairing(api)}>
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
            setRefresh((count) => count + 1);
            void load();
          }}
        >
          <Icon name="refresh" />
        </button>
      </header>
      <SandboxInventory api={api} t={t} refresh={refresh} />
      <SandboxControls api={api} t={t} refresh={refresh} />
      {items && (
        <div className="device-gallery">
          {shownOrder(items).map((device) => (
            <Card
              key={device.Id}
              device={device}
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
      {items && pairing === api && api.holds('Devices:Join') && (
        <Pairing api={api} items={items} t={t} close={() => setPairing(undefined)} />
      )}
      {links?.api === api && api.holds('Sessions:Read') && (
        <Connections t={t} data={links.report} items={items ?? []} close={() => setLinks(undefined)} />
      )}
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

function SandboxInventory({ api, t, refresh }: { api: Api; t: Translate; refresh: number }) {
  const identity = api.identity;
  const [result, setResult] = useState<{ api: Api; identity: Api['identity']; items?: SandboxView[] }>();
  useEffect(() => {
    let active = true;
    let timer: number | undefined;
    async function read() {
      try {
        const items = await listSandboxes(api);
        if (active && api.identity === identity) setResult({ api, identity, items });
        if (!items.length) return;
      } catch {
        if (active && api.identity === identity) setResult({ api, identity });
      }
      if (active && api.identity === identity) timer = window.setTimeout(read, 15000);
    }
    void read();
    return () => {
      active = false;
      window.clearTimeout(timer);
    };
  }, [api, identity, refresh]);
  if (result?.api !== api || result.identity !== identity || result.items?.length === 0) return null;
  if (!result.items) return <p role="status">{t('sandboxUnavailable')}</p>;
  return (
    <section className="sandbox-inventory" aria-label={t('sandboxInventory')}>
      <h2>{t('sandboxInventory')}</h2>
      {result.items.map((guest) => (
        <div key={guest.Id} className="sandbox-row">
          <Icon name="server" />
          <strong>{guest.Name}</strong>
          <span>{t('sandboxPrincipal', { Name: guest.PrincipalId })}</span>
          <span className="sandbox-connection">
            <i
              className={`state-dot ${guest.Connection === 'Online' ? 'good' : guest.Connection === 'Inactive' ? 'bad' : ''}`}
              aria-hidden="true"
            />
            {t(
              guest.Connection === 'Online'
                ? 'sandboxOnline'
                : guest.Connection === 'Offline'
                  ? 'sandboxOffline'
                  : 'sandboxInactive',
            )}
          </span>
        </div>
      ))}
    </section>
  );
}

function Card({
  device,
  transfers,
  t,
  manages,
  writes,
  open,
  forget,
  revoke,
  allow,
  forgetFolder,
}: {
  device: DeviceView;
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
          {capabilities && <ComputeRows capabilities={capabilities} t={t} />}
          {capabilities?.ShellAccess && (
            <li>
              <Icon name="task" />
              <span>{t('deviceSpecShell')}</span>
              <span>{t('deviceSpecShellAllowed')}</span>
            </li>
          )}
          {device.Jobs > 0 && (
            <li className="device-jobs">
              <Icon name="run" />
              <span>{t('deviceSpecJobs')}</span>
              <span>{device.Jobs}</span>
            </li>
          )}
        </ul>
      )}
      {transfers.length > 0 && (
        <ul className="device-moves">
          {transfers.map((transfer) => (
            <Move key={transfer.Id} transfer={transfer} sends={transfer.From.Device === device.Id} t={t} />
          ))}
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

/** The icon and the name of each kind of device. */
const deviceIcons: Record<DeviceIcon, { icon: IconName; label: Parameters<Translate>[0] }> = {
  Desktop: { icon: 'desktop', label: 'deviceIconDesktop' },
  Workstation: { icon: 'tower', label: 'deviceIconWorkstation' },
  Laptop: { icon: 'laptop', label: 'deviceIconLaptop' },
  Tablet: { icon: 'tablet', label: 'deviceIconTablet' },
  Server: { icon: 'server', label: 'deviceIconServer' },
  Cloud: { icon: 'cloud', label: 'deviceIconCloud' },
  MiniPc: { icon: 'minipc', label: 'deviceIconMiniPc' },
  SingleBoard: { icon: 'board', label: 'deviceIconSingleBoard' },
  Nas: { icon: 'nas', label: 'deviceIconNas' },
  Router: { icon: 'router', label: 'deviceIconRouter' },
  VirtualMachine: { icon: 'virtual', label: 'deviceIconVirtualMachine' },
  Container: { icon: 'container', label: 'deviceIconContainer' },
};

/** The processors, memory and GPUs of a device, as rows of its card; processors and GPUs of one model share a row. */
function ComputeRows({ capabilities, t }: { capabilities: DeviceCapabilities; t: Translate }) {
  const processors = capabilities.Processors ?? [];
  return (
    <>
      {processors.length > 0
        ? grouped(processors, (cpu) => `${cpu.Model}\t${cpu.Cores}\t${cpu.Threads}`).map(({ item: cpu, count }) => (
            <li key={`cpu${cpu.Model}${cpu.Cores}`}>
              <Icon name="chip" />
              <span title={cpu.Model}>{counted(hardwareName(cpu.Model), count)}</span>
              <span>
                {cpu.Cores !== undefined && cpu.Threads !== undefined
                  ? t('deviceSpecCoresThreads', {
                      Cores: String(cpu.Cores * count),
                      Threads: String(cpu.Threads * count),
                    })
                  : capabilities.Cpus !== undefined
                    ? t('deviceSpecThreads', { Count: capabilities.Cpus })
                    : ''}
              </span>
            </li>
          ))
        : capabilities.Cpus !== undefined && (
            <li>
              <Icon name="chip" />
              <span>{t('deviceSpecCpu')}</span>
              <span>{t('deviceSpecThreads', { Count: capabilities.Cpus })}</span>
            </li>
          )}
      {capabilities.MemoryBytes !== undefined && (
        <li>
          <Icon name="ram" />
          <span>{memoryName(capabilities.Memory) ?? t('deviceSpecMemory')}</span>
          <span>{gibibytes(capabilities.MemoryBytes)}</span>
        </li>
      )}
      {grouped(capabilities.Gpus, (gpu) => `${gpu.Model}\t${gpu.MemoryBytes}`).map(({ item: gpu, count }) => (
        <li key={`gpu${gpu.Model}${gpu.MemoryBytes}`}>
          <Icon name="gpu" />
          <span title={gpu.Model}>{counted(hardwareName(gpu.Model), count)}</span>
          <span>{gpu.MemoryBytes !== undefined ? gibibytes(gpu.MemoryBytes) : ''}</span>
        </li>
      ))}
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
        <span>{platformName(device.Platform)}</span>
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
    <dialog
      ref={dialog}
      className="branch-dialog access-dialog device-pair"
      aria-label={t('deviceConnections')}
      onClose={close}
    >
      <h3>{t('deviceConnections')}</h3>
      <p>
        {t('devicePairHost')} <code>{data.HostId}</code>
      </p>
      {data.Bind ? (
        <>
          <p>{t('deviceListener', { Address: data.Bind })}</p>
          {data.Items.length === 0 && <p>{t('deviceNoLinks')}</p>}
          {data.Items.map((link) => {
            const d = items.find((item) => item.Id === link.DeviceId);
            return (
              <p key={link.DeviceId}>
                {t('deviceObserved', {
                  Device: d ? '#' + d.Number + ' ' + d.Name : link.DeviceId,
                  Carrier: link.Carrier === 'Tcp' ? 'TCP' : 'WebSocket',
                  Tls: link.TlsVersion,
                  Group: link.KeyExchange,
                })}
              </p>
            );
          })}
          <p>{t('deviceConnectionScope')}</p>
          <details>
            <summary>{t('deviceFromEndpoint')}</summary>
            <p>{t('deviceSwitchHelp')}</p>
            <code>arml device verify --endpoint NEW --trust-file host.json</code>
            <br />
            <code>arml device connect --endpoint NEW --from-endpoint OLD --trust-file host.json</code>
          </details>
        </>
      ) : (
        <p>{t('devicePairDisabled')}</p>
      )}
      <div className="actions">
        <button type="button" className="quiet" onClick={close}>
          {t('dismiss')}
        </button>
      </div>
    </dialog>
  );
}
