import type { PhoneAction, PhoneResourceGrant, RecipeDeviceGrant } from '@armillary/protocol';
import type { Context } from './Fields.tsx';
import { phoneActions, phoneStates } from '../devices/phones.ts';

export function RecipePhones({ context, focusPhone }: { context: Context; focusPhone?: string | undefined }) {
  const { t, body, catalog } = context;
  const devices: RecipeDeviceGrant[] = Array.isArray(body.Devices) ? body.Devices : [];
  const resources = catalog.phones ?? [];
  const legacy = devices.flatMap((d) =>
    (d.Phones ?? []).map((g) => ({
      node: d.Device,
      grant: g,
      valid: resources.some(
        (r) =>
          r.Device === d.Device &&
          r.Legacy &&
          r.Binding === 'Active' &&
          r.BindingRevision === 1 &&
          r.Phone.PhoneId === g.PhoneId,
      ),
    })),
  );
  if (legacy.length) {
    const converted = legacy.filter((g) => g.valid).map((g) => ({ ...g.grant, BindingRevision: 1 }));
    const remaining = devices.map((d) => ({ Device: d.Device, Abilities: d.Abilities }));
    return (
      <section className="recipe-tools">
        <p>{t('phoneConvertNote')}</p>
        {legacy.map(({ grant, node, valid }) => (
          <p key={node + grant.PhoneId}>
            {node} · {grant.PhoneId.slice(0, 12)} · {valid ? t('phoneRevision') + ' 1' : t('phoneMissing')}
            <br />
            {grant.Applications.map(
              (a) => a.Package + ' · ' + a.Actions.map((x) => t(phoneActions[x])).join(', '),
            ).join(' / ')}
          </p>
        ))}
        <button
          disabled={!catalog.phones}
          onClick={() => context.set([], { ...body, Devices: remaining, Phones: converted })}
        >
          {t('phoneConvert')} ({legacy.length} → {converted.length})
        </button>
      </section>
    );
  }
  const grants: PhoneResourceGrant[] = Array.isArray(body.Phones) ? body.Phones : [];
  const live = resources
    .filter((r) => r.Binding === 'Active')
    .sort((a, b) => Number(b.Phone.PhoneId === focusPhone) - Number(a.Phone.PhoneId === focusPhone));
  const remove = (grant: PhoneResourceGrant) => grants.filter((g) => g !== grant);
  const write = (value: PhoneResourceGrant[]) => context.set(['Phones'], value);
  const stale = grants.filter(
    (g) => !live.some((r) => r.Phone.PhoneId === g.PhoneId && r.BindingRevision === g.BindingRevision),
  );
  function toggle(PhoneId: string, BindingRevision: number, pkg: string, action: PhoneAction) {
    const grant = grants.find((g) => g.PhoneId === PhoneId && g.BindingRevision === BindingRevision);
    const apps = grant?.Applications ?? [];
    const selected = apps.find((a) => a.Package === pkg)?.Actions ?? [];
    const Actions = selected.includes(action) ? selected.filter((x) => x !== action) : [...selected, action];
    const Applications = apps.filter((a) => a.Package !== pkg);
    if (Actions.length) Applications.push({ Package: pkg, Actions });
    const result = grant ? remove(grant) : [...grants];
    if (Applications.length) result.push({ PhoneId, BindingRevision, Applications });
    write(result);
  }
  return (
    <section className="recipe-tools">
      {!live.length && !stale.length && <span>{t(catalog.phones ? 'phoneSetup' : 'phoneUnavailable')}</span>}
      {stale.map((g) => (
        <p key={g.PhoneId + g.BindingRevision}>
          {g.PhoneId.slice(0, 12)} · v{g.BindingRevision} · {t('phoneMissing')}{' '}
          <button type="button" onClick={() => write(remove(g))}>
            {t('deviceDelete')}
          </button>
        </p>
      ))}
      {live.map(({ Phone, NodeName, BindingRevision }) => {
        const grant = grants.find((g) => g.PhoneId === Phone.PhoneId && g.BindingRevision === BindingRevision);
        return (
          <fieldset className="phone-grant" key={Phone.PhoneId}>
            <legend>
              {Phone.Name} · {NodeName} · {t(phoneStates[Phone.State])}
            </legend>
            {Phone.Applications.map((app) => {
              const selected = grant?.Applications.find((a) => a.Package === app.Package)?.Actions ?? [];
              return (
                <section key={app.Package}>
                  <code>{app.Package}</code>
                  <div>
                    {app.Actions.map((action) => (
                      <label key={action}>
                        <input
                          type="checkbox"
                          checked={selected.includes(action)}
                          disabled={stale.some((g) => g.PhoneId === Phone.PhoneId)}
                          onChange={() => toggle(Phone.PhoneId, BindingRevision, app.Package, action)}
                        />
                        {t(phoneActions[action])}
                      </label>
                    ))}
                  </div>
                </section>
              );
            })}
          </fieldset>
        );
      })}
    </section>
  );
}
