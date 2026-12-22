import { useState } from 'react';
import type { SettingsSnapshot } from '@armillary/protocol';
import type { Translate } from '../../l10n.ts';
import { Select } from '../../app/Select.tsx';
import { Fact, Group } from '../inspector/parts.tsx';
import { at, object } from './editor.ts';
import type { Context } from './Fields.tsx';
import { newest } from './schema.ts';
import { promptSource } from '../agents/frozenComposition.ts';
import { destinations, reach, sources, exclusions } from './layers.ts';

function level(t: Translate, name: string) {
  switch (name) {
    case 'Global':
      return t('layerGlobal');
    case 'User':
      return t('layerUser');
    case 'Recipe':
      return t('recipe');
    case 'Workspace':
      return t('layerWorkspace');
    case 'Session':
      return t('sessionSettings');
    default:
      return name;
  }
}
const fields = {
  SkillBindings: 'skill',
  CapabilityBindings: 'capabilityBinding',
  Instructions: 'layerInstructions',
  Permissions: 'fieldPermissions',
} as const;

export function FrozenLayers({ settings, t }: { settings: SettingsSnapshot; t: Translate }) {
  return (
    <Group label={t('layerSource')}>
      {settings.Levels.map((item) => (
        <Fact key={item.Level} label={level(t, item.Level)}>
          {item.Id} · {item.Revision || '—'}
        </Fact>
      ))}
      {Object.entries(settings.Skills).map(([alias, source]) => (
        <Fact key={'skill' + alias} label={t('skill') + ' · /' + alias}>
          {level(t, source)}
        </Fact>
      ))}
      {Object.entries(settings.CapabilityBindings).map(([alias, source]) => (
        <Fact key={'cap' + alias} label={t('capabilityBinding') + ' · ' + alias}>
          {level(t, source)}
        </Fact>
      ))}
      {settings.Instructions.map(({ Level, Prompt }, i) => (
        <Fact key={i} label={t('layerInstructions') + ' · ' + promptSource(Prompt)}>
          {level(t, Level)}
        </Fact>
      ))}
      {settings.Files.map((file) => (
        <Fact key={file.Path} label={file.Path}>
          {file.Error ? t('layerSkipped') + ' · ' + file.Error : file.Sha256}
        </Fact>
      ))}
    </Group>
  );
}

type Props = { context: Context; owner: string; workspaces: string[] };
export function GlobalReach({ context, owner, workspaces }: Props) {
  const {
    body,
    t,
    catalog: { configs },
  } = context;
  const groups = destinations(reach(configs, body, owner, workspaces));
  return (
    <section className="layer-reach">
      <h3>{t('layerReach')}</h3>
      {!groups.length && <span className="muted">{t('layerEmpty')}</span>}
      {groups.map(({ entries, targets }, index) => (
        <div className="reach-group" key={index}>
          {groups.length > 1 &&
            [...entries].map(([field, names]) => (
              <p key={field}>
                <strong>{t(fields[field])}</strong> {names.join(', ')}
              </p>
            ))}
          {targets.size ? (
            [...targets].map(([ids, places]) => (
              <div key={JSON.stringify(places)}>
                <div className="reach-places">
                  {places.map((place) => (
                    <span className="tag" key={place}>
                      {place}
                    </span>
                  ))}
                </div>
                <ul>
                  {ids.map((name) => (
                    <li key={name}>{name}</li>
                  ))}
                </ul>
              </div>
            ))
          ) : (
            <span className="muted">{t('layerEmpty')}</span>
          )}
        </div>
      ))}
    </section>
  );
}

export function RecipeSources({
  context,
  owner,
  workspaces,
  field,
}: Props & { field: 'SkillBindings' | 'CapabilityBindings' | 'Instructions' }) {
  const {
    body,
    t,
    catalog: { configs },
  } = context;
  const [place, choose] = useState(workspaces[0] ?? '');
  const global = newest(configs.GlobalSettings)[0] ?? {};
  const user = newest(configs.UserSettings).find((item) => item.Id === owner) ?? {};
  const local = newest(configs.WorkspaceSettings).filter((item) => item[field] || item.Without);
  const workspace = local.find((item) => item.Id === place) ?? {};
  const inherited = sources(global, user, {}, {}).filter((entry) => entry.field === field);
  const effective = sources(global, user, body, workspace).filter((entry) => entry.field === field);
  const exclusion = field === 'SkillBindings' ? 'Skills' : 'CapabilityBindings';
  const raw = at(body, ['Without', exclusion]);
  const disabled =
    field !== 'Instructions' && Array.isArray(raw)
      ? raw.filter((name): name is string => typeof name === 'string')
      : [];
  const names = [...new Set([...inherited.map((entry) => entry.name), ...disabled.filter((name) => name !== '*')])];
  const toggle = (name?: string) => {
    const next = exclusions(names, disabled, name);
    if (!object(body.Without)) context.set(['Without'], { [exclusion]: next });
    else if (next.length) context.set(['Without', exclusion], next);
    else if (Object.keys(body.Without).length === 1) context.remove(['Without']);
    else context.remove(['Without', exclusion]);
  };
  const available =
    field === 'Instructions' ? [] : names.filter((name) => !object(body[field]) || !Object.hasOwn(body[field], name));
  const other = effective.filter(
    (entry) => entry.source === 'Workspace' || (field === 'Instructions' && entry.source !== 'Recipe'),
  );
  if (!available.length && !other.length && !local.length && !disabled.length) return null;
  const group = new Set([...inherited, ...other].map((item) => item.source));
  const common = group.size === 1 ? [...group][0] : undefined;
  return (
    <section className="recipe-sources">
      <div className="source-head">
        <h3>{common ? level(t, common) : t('layerSource')}</h3>
        {local.length > 0 && (
          <Select aria-label={t('workspace')} value={place} onChange={(event) => choose(event.target.value)}>
            {workspaces.map((id) => (
              <option key={id} value={id}>
                {id}
              </option>
            ))}
          </Select>
        )}
        {(available.length > 0 || disabled.length > 0) && (
          <label>
            <input type="checkbox" checked={!disabled.length} onChange={() => toggle()} />
            {t('accessGrantAll')}
          </label>
        )}
      </div>
      <div className="source-grid">
        {available.map((name) => {
          const item = inherited.find((entry) => entry.name === name);
          const on = !disabled.includes('*') && !disabled.includes(name);
          const source = item?.source ?? 'Global';
          const id = at(source === 'User' ? user : global, [field, name, 'Id']);
          return (
            <label key={name} title={typeof id === 'string' ? id : undefined}>
              <input type="checkbox" checked={on} onChange={() => toggle(name)} />
              <span>{name}</span>
              <small>{common && typeof id === 'string' ? id : level(t, source)}</small>
            </label>
          );
        })}
        {other.map(({ source, name }) => (
          <div key={source + name}>
            <span>{name}</span>
            <small>{level(t, source)}</small>
          </div>
        ))}
      </div>
    </section>
  );
}
