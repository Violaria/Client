import type { DeviceAbility, RecipeDeviceGrant } from '@armillary/protocol';
import { Icon, type IconName } from '../../app/Menu.tsx';
import { object } from './editor.ts';
import type { Context } from './Fields.tsx';
import { USUAL, switched } from './deviceAbilities.ts';

const ABILITIES = [
  { key: 'Commands', icon: 'run', label: 'recipeDeviceCommands' },
  { key: 'Transfer', icon: 'send', label: 'recipeDeviceTransfer' },
  { key: 'Shell', icon: 'task', label: 'recipeDeviceShell' },
  { key: 'Watch', icon: 'eye', label: 'recipeDeviceWatch' },
  { key: 'Operate', icon: 'keyboard', label: 'recipeDeviceOperate' },
] as const satisfies readonly { key: DeviceAbility; icon: IconName; label: string }[];
/** The devices a recipe's Sessions see and what they may do with each: every device, or those listed. */
export function RecipeDevices({ context }: { context: Context }) {
  const { t } = context;
  const value = context.body.Devices;
  const limited = Array.isArray(value);
  const grants: RecipeDeviceGrant[] = limited
    ? value.filter(object).map((grant) => ({
        ...(Array.isArray(grant.Phones) ? { Phones: grant.Phones as RecipeDeviceGrant['Phones'] } : {}),
        Device: String(grant.Device),
        Abilities: Array.isArray(grant.Abilities) ? (grant.Abilities as DeviceAbility[]) : [],
      }))
    : [];
  if (grants.some((g) => g.Phones))
    return (
      <p>
        {t('phoneConvertNote')} · {t('phoneConvert')}
      </p>
    );
  const known = context.catalog.devices ?? [];
  const write = (next: RecipeDeviceGrant[]) => context.set(['Devices'], next);
  const find = (device: string) => grants.find((grant) => grant.Device === device);
  const screens = context.catalog.screens;
  const recorded = (device: string) => !!screens?.Devices.some((record) => record.Id === device);
  const offered = (device: string, grant: RecipeDeviceGrant) =>
    ABILITIES.filter(({ key }) => {
      if (grant.Abilities.includes(key)) return true;
      if (key === 'Watch') return !!screens?.Targets.some((target) => target.DeviceId === device);
      if (key === 'Operate') return !!screens?.Inputs.some((input) => input.DeviceId === device);
      return !recorded(device);
    });
  const toggle = (device: string) =>
    write(
      find(device)
        ? grants.filter((grant) => grant.Device !== device)
        : [...grants, { Device: device, Abilities: recorded(device) ? ['Watch'] : [...USUAL] }],
    );
  const ability = (device: string, key: DeviceAbility) =>
    write(
      grants.map((grant) =>
        grant.Device !== device ? grant : { ...grant, Abilities: switched(grant.Abilities, key) },
      ),
    );
  const listed = [
    { id: '*', name: t('recipeDevicesEach'), online: undefined as boolean | undefined },
    ...known.map((device) => ({ id: device.Id, name: `#${device.Number} ${device.Name}`, online: device.Online })),
    ...(screens?.Devices ?? []).map((record) => ({ id: record.Id, name: record.Name, online: undefined })),
    ...grants
      .filter(
        (grant) =>
          grant.Device !== '*' && !recorded(grant.Device) && !known.some((device) => device.Id === grant.Device),
      )
      .map((grant) => ({ id: grant.Device, name: grant.Device, online: undefined })),
  ];
  return (
    <div className="recipe-tools recipe-devices">
      <section>
        <div className="tool-tiles">
          <div className={limited ? 'tool-tile' : 'tool-tile on'}>
            <button
              type="button"
              className="tool-name"
              aria-pressed={!limited}
              onClick={() => (limited ? context.remove(['Devices']) : write([]))}
            >
              {t('recipeDevicesAll')}
            </button>
          </div>
        </div>
      </section>
      <section>
        <h3>{t('recipeDevicesListed')}</h3>
        <div className="tool-tiles">
          {listed.map((device) => {
            const grant = find(device.id);
            return (
              <div key={device.id} className={grant ? 'tool-tile on' : 'tool-tile'}>
                <button
                  type="button"
                  className="tool-name"
                  aria-pressed={Boolean(grant)}
                  title={device.id}
                  onClick={() => toggle(device.id)}
                >
                  {device.online !== undefined && <i className={`state-dot ${device.online ? 'good' : ''}`} />}
                  {device.name}
                </button>
                {grant &&
                  offered(device.id, grant).map((item) => (
                    <button
                      key={item.key}
                      type="button"
                      className="tool-mark"
                      aria-pressed={grant.Abilities.includes(item.key)}
                      aria-label={t(item.label)}
                      title={t(item.label)}
                      onClick={() => ability(device.id, item.key)}
                    >
                      <Icon name={item.icon} />
                    </button>
                  ))}
              </div>
            );
          })}
        </div>
      </section>
    </div>
  );
}
