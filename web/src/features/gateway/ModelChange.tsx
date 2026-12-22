import { useId, useState } from 'react';
import type {
  GatewayPrice,
  GatewayModelChange,
  GatewayModelChangeResult,
  GatewayRoute,
  ModelBinding,
} from '@armillary/protocol';
import type { Api } from '../../api.ts';
import { ModelRates } from './ModelRates.tsx';
import { Icon } from '../../app/Menu.tsx';
import { toast } from '../../app/Toast.tsx';
import type { Translate } from '../../l10n.ts';
import { Failure } from '../../protocol.ts';
import { equal, object } from '../configuration/editor.ts';
import { newest } from '../configuration/schema.ts';
import { naturalOrder, replacementName, tagName, type Bound, type Roster } from '../configuration/roster.ts';
import { rejectionReasons } from './Usage.tsx';
import { instanceText } from '../configuration/instanceName.ts';
import { profileName } from '../configuration/model.ts';
import { declaredToolName, nativeToolKey } from '../conversation/nativeTools.ts';
import { FormDialog } from '../inspector/parts.tsx';
import { send } from './client.ts';

type Props = {
  api: Api;
  item: Bound;
  roster: Roster;
  discovered: string[];
  t: Translate;
  report: (error: unknown) => void;
  close: () => void;
};
type Review = { request: GatewayModelChange; result: GatewayModelChangeResult; original: GatewayPrice[] };

function Tools(binding: ModelBinding, t: Translate) {
  const values = object(binding.Parameters) && binding.Parameters.tools;
  return Array.isArray(values)
    ? values
        .map(declaredToolName)
        .flatMap((name) => {
          if (!name) return [];
          const key = nativeToolKey(name);
          return [key ? t(key) : name];
        })
        .join(', ')
    : '';
}

function Comparison({
  t,
  source,
  review,
  instance,
}: {
  t: Translate;
  source: ModelBinding;
  review: Review;
  instance: (id: string) => string;
}) {
  const { request, result } = review;
  const target = result.Target;
  const [references, showReferences] = useState(false);
  const [details, showDetails] = useState(false);
  const referencesId = useId();
  const detailsId = useId();
  const inPlace = source.Id === target.Id;
  const tags = (binding: ModelBinding) => binding.Capabilities.map((tag) => tagName(t, tag)).join(' · ');
  const labels: Record<string, string> = {
    Recipes: t('recipe'),
    Agents: t('agentDefinition'),
    Workflows: t('workflow'),
    Consumers: t('gatewayConsumers'),
  };
  const rows = [
    [t('fieldContextTokens'), source.ContextTokens, target.ContextTokens],
    [t('controlMaxOutputTokens'), source.MaxOutputTokens, target.MaxOutputTokens],
    [t('modelProfile'), profileName(t, source.Recipe?.Profile ?? '—'), profileName(t, target.Recipe?.Profile ?? '—')],
    [t('profileNativeTools'), Tools(source, t) || '—', Tools(target, t) || '—'],
    [t('gatewayModelTags'), tags(source), tags(target)],
  ];
  function fields(same: boolean) {
    return rows
      .filter(([, a, b]) => (a === b) === same)
      .map(([label, a, b]) => (
        <div className="ChangePair" key={label}>
          <span>{label}</span>
          <span>{a}</span>
          {!same && <strong>{b}</strong>}
        </div>
      ));
  }
  const shared = fields(true);
  return (
    <div className="ChangeReview">
      <div className="ChangeFlow">
        <div>
          <small>{instance(source.Instance.Id)}</small>
          <strong>{source.ProviderModel}</strong>
          <code>{source.Id}</code>
        </div>
        <span aria-hidden="true">→</span>
        <div>
          <small>{instance(target.Instance.Id)}</small>
          <strong>{target.ProviderModel}</strong>
          <code>{target.Id}</code>
        </div>
      </div>
      <div className="ChangeFacts">
        <div>
          <span>{t('gatewayRoutes')}</span>
          {request.Routes.map((r) => (
            <strong key={r.Id}>{r.Id}</strong>
          ))}
        </div>
        <div className="ChangeActions">
          {!!result.Impact.length && (
            <button
              type="button"
              aria-expanded={references}
              aria-controls={referencesId}
              onClick={() => showReferences(!references)}
            >
              <Icon name="link" />
              {t('gatewayChangeImpact')}
              <span className="ChangeCount">{result.Impact.length}</span>
            </button>
          )}
          <button type="button" aria-expanded={details} aria-controls={detailsId} onClick={() => showDetails(!details)}>
            <Icon name="list" />
            {t('recallDetails')}
          </button>
        </div>
      </div>
      {!!result.Impact.length && (
        <dl className="ChangeReferences" id={referencesId} hidden={!references}>
          {[...new Set(result.Impact.map((r) => r.Kind))].map((kind) => (
            <div key={kind}>
              <dt>{labels[kind] ?? kind}</dt>
              <dd>
                {result.Impact.filter((r) => r.Kind === kind).map((r) => (
                  <span key={r.Reference.Id}>{r.Reference.Id}</span>
                ))}
              </dd>
            </div>
          ))}
        </dl>
      )}
      {fields(false)}
      {(!equal(source.Recipe, target.Recipe) || !equal(source.Parameters, target.Parameters)) && (
        <p className="RateWarning">{t('gatewayChangeParameters')}</p>
      )}
      {source.Instance.Id !== target.Instance.Id && (
        <p className="RateWarning">{t('gatewayChangeInstance', { Name: instance(target.Instance.Id) })}</p>
      )}
      <div className="ChangeMore" id={detailsId} hidden={!details}>
        {shared.length > 0 && <small>{t('changeSame')}</small>}
        {shared}
        {request.ProviderModel && !inPlace && (
          <p>{t(target.Revision > 1 ? 'gatewayChangeRestore' : 'gatewayChangeInherit')}</p>
        )}
        <p>{t('gatewayChangeScope')}</p>
      </div>
    </div>
  );
}

export function ModelChange({ api, item, roster, discovered, t, report, close }: Props) {
  const source = item.body as unknown as ModelBinding;
  const catalog = roster.catalog;
  const instances = newest(catalog.configs.Instances);
  const instance = (id: string) => instanceText(id, instances);
  const bindings = newest(catalog.configs.Bindings) as unknown as ModelBinding[];
  const routes = (newest(catalog.routes ?? []) as unknown as GatewayRoute[]).filter((route) =>
    route.Candidates.some((c) => c.Target.Kind === 'Model' && c.Target.Reference.Id === source.Id),
  );
  const [selected, setSelected] = useState<string[]>(() => routes.map((r) => r.Id));
  const [key, setKey] = useState(''),
    [name, setName] = useState<string>(),
    [filter, setFilter] = useState('');
  const [editing, setEditing] = useState(false);
  const [review, setReview] = useState<Review>(),
    [busy, setBusy] = useState(false),
    [error, setError] = useState('');
  const choices = [
    ...bindings
      .filter((b) => b.Id !== item.Id && b.Instance.Id === source.Instance.Id)
      .map((b) => ({
        key: 'binding/' + b.Id,
        model: b.ProviderModel,
        id: b.Id,
        label: b.Id + ' · ' + b.ProviderModel,
      })),
    ...discovered
      .filter(
        (model) =>
          model !== source.ProviderModel &&
          !bindings.some((b) => b.Instance.Id === source.Instance.Id && b.ProviderModel === model),
      )
      .map((model) => ({
        key: 'new/' + model,
        model,
        id: '',
        label: model,
      })),
  ].sort((a, b) => naturalOrder(a.model, b.model));
  const choice = choices.find((c) => c.key === key);
  const visible = choices.filter((c) => c.label.toLowerCase().includes(filter.trim().toLowerCase()));
  const complete = routes.length > 0 && routes.every((r) => selected.includes(r.Id));
  const proposed = choice && !choice.id ? replacementName(item, choice.model, roster.names, complete) : '';
  const target = choice?.id || (name ?? proposed).trim();
  const inPlace = complete && !choice?.id && target === source.Id;
  const duplicate =
    !inPlace &&
    routes.some(
      (r) =>
        selected.includes(r.Id) &&
        r.Candidates.some((c) => c.Target.Kind === 'Model' && c.Target.Reference.Id === target),
    );
  const taken = choice && !choice.id && !inPlace && roster.names.has(target);
  const valid =
    choice &&
    target &&
    selected.length > 0 &&
    selected.every((id) => routes.some((r) => r.Id === id)) &&
    !duplicate &&
    !taken;
  function back() {
    if (review && editing && (review.result.Prices.length || !review.result.CostIssue)) setEditing(false);
    else setReview(undefined);
    setError('');
  }
  async function submit(prices?: GatewayPrice[]) {
    const previewOnly = prices !== undefined;
    if (busy || (!review && !valid)) return;
    const request = review
      ? { ...review.request, PriceChanges: prices ?? review.request.PriceChanges }
      : {
          PriceChanges: [],
          Source: { Id: source.Id, Revision: source.Revision },
          Target: target,
          Routes: routes.filter((r) => selected.includes(r.Id)).map(({ Id, Revision }) => ({ Id, Revision })),
          ...(!choice?.id ? { ProviderModel: choice?.model } : {}),
        };
    setBusy(true);
    setError('');
    try {
      const result = await send<GatewayModelChangeResult>(api, {
        operation: 'Models/Change',
        input: { ...request, ...(review && !previewOnly ? { Confirm: review.result.Digest } : {}) },
      });
      if (!result.Applied) {
        setReview({ request, result, original: review?.original ?? result.Prices });
        setEditing(!review && !result.Prices.length && !!result.CostIssue);
        return;
      }
      close();
      toast(
        t('gatewayChangeDone', {
          Name: result.Target.Id === source.Id ? result.Target.ProviderModel : result.Target.Id,
        }),
      );
      await roster.refresh().catch(report);
    } catch (fault) {
      if (!previewOnly || (fault instanceof Failure && fault.code === 'Gateway.RevisionConflict')) setReview(undefined);
      if (fault instanceof Failure) {
        const params = object(fault.params) ? fault.params : {};
        const reason =
          typeof params.Reason === 'string' && Object.hasOwn(rejectionReasons, params.Reason)
            ? rejectionReasons[params.Reason as keyof typeof rejectionReasons]
            : undefined;
        const issue = reason
          ? t(reason)
          : fault.code === 'Binding.NativeToolUnsupported'
            ? t('bindingToolUnsupported')
            : fault.code === 'Binding.MediaUnsupported'
              ? t('bindingMediaUnsupported')
              : fault.code === 'Gateway.QuotaDisabled'
                ? t('gatewayRejectionQuota')
                : t('gatewayChangeRefused');
        const details = [params.Route, params.Recipe, params.Tool, params.Medium, params.Cause]
          .filter(Boolean)
          .join(' · ');
        setError(
          [
            review && !previewOnly && !fault.rejected
              ? t('gatewayChangeUnknown')
              : fault.code === 'Gateway.RevisionConflict'
                ? t('gatewayChangeStale')
                : issue,
            details,
            fault.code,
          ]
            .filter(Boolean)
            .join(' · '),
        );
      } else report(fault);
      if (review || (fault instanceof Failure && fault.code === 'Gateway.RevisionConflict'))
        void roster.refresh().catch(report);
    } finally {
      setBusy(false);
    }
  }
  return (
    <FormDialog wide label={t('gatewayChangeModel')} close={close}>
      <section className="ModelChange" aria-busy={busy}>
        {review ? (
          <>
            <Comparison t={t} source={source} review={review} instance={instance} />
            <ModelRates
              key={review.result.Digest + String(editing)}
              result={review.result}
              original={review.original}
              staged={review.request.PriceChanges ?? []}
              driver={String(instances.find((i) => i.Id === review.result.Target.Instance.Id)?.Driver ?? '')}
              sameInstance={source.Instance.Id === review.result.Target.Instance.Id}
              t={t}
              busy={busy}
              editing={editing}
              back={back}
              edit={() => setEditing(true)}
              apply={(changes) => void submit(changes)}
            />
            {!editing && review.result.CostIssue && <p role="alert">{t('gatewayChangeCost')}</p>}
            {!editing && !!review.request.PriceChanges?.length && (
              <small className="RateWarning">{t('rateShared')}</small>
            )}
          </>
        ) : !routes.length ? (
          <p>{t('gatewayChangeUnrouted')}</p>
        ) : !choices.length ? (
          <p>{t('gatewayChangeNoTarget')}</p>
        ) : (
          <>
            <div className="ChangeFlow">
              <div>
                <small>{instance(source.Instance.Id)}</small>
                <strong>{source.ProviderModel}</strong>
                <code>{source.Id}</code>
              </div>
              <span aria-hidden="true">→</span>
              <div>
                <small>{choice ? instance(source.Instance.Id) : t('gatewayChangeTarget')}</small>
                <strong>{choice ? choice.model : t('gatewayChangePick')}</strong>
                {choice?.id && <code>{choice.id}</code>}
                {choice && !choice.id && (
                  <input
                    className="ChangeName"
                    aria-label={t('gatewayBindingName')}
                    title={t('gatewayBindingName')}
                    disabled={busy}
                    value={name ?? proposed}
                    maxLength={128}
                    onChange={(e) => {
                      setName(e.target.value);
                      setError('');
                    }}
                  />
                )}
              </div>
            </div>
            <div className="ChangeChoices">
              {choices.length > 8 && (
                <input
                  type="search"
                  placeholder={t('gatewayModelFilter')}
                  aria-label={t('gatewayModelFilter')}
                  value={filter}
                  disabled={busy}
                  onChange={(e) => {
                    setFilter(e.target.value);
                    setKey('');
                    setName(undefined);
                    setError('');
                  }}
                />
              )}
              <div className="ChangeList">
                {!visible.length && <p>{t('gatewayModelsMatchNone', { Text: filter })}</p>}
                {visible.map((c) => (
                  <button
                    type="button"
                    disabled={busy}
                    key={c.key}
                    aria-pressed={c.key === key}
                    title={c.label}
                    onClick={() => {
                      setKey(c.key);
                      setName(undefined);
                      setError('');
                    }}
                  >
                    <span>
                      {c.key === key && <span aria-hidden="true">✓ </span>}
                      {c.id || c.model}
                    </span>
                    <small>{c.id ? c.model : t('gatewayChangeNew')}</small>
                  </button>
                ))}
              </div>
            </div>
            <div className="ChangeRoutes">
              <small>{t('gatewayRoutes')}</small>
              <div className="chip-choices" role="group" aria-label={t('gatewayRoutes')}>
                {routes.map((route) => {
                  const candidate = route.Candidates.find(
                    (c) => c.Target.Kind === 'Model' && c.Target.Reference.Id === source.Id,
                  )!;
                  const rank = [...new Set(route.Candidates.map((c) => c.Priority))]
                    .sort((a, b) => a - b)
                    .indexOf(candidate.Priority);
                  const on = selected.includes(route.Id);
                  return (
                    <button
                      type="button"
                      className="chip-choice"
                      key={route.Id}
                      aria-pressed={on}
                      disabled={busy || (!on && selected.length >= 128)}
                      onClick={() => {
                        setSelected(on ? selected.filter((id) => id !== route.Id) : [...selected, route.Id]);
                        setError('');
                      }}
                    >
                      {route.Id}
                      <small>
                        {rank === 0 ? t('gatewayChangeFirst') : t('gatewayChangeFallback', { Rank: String(rank + 1) })}
                        {!route.Enabled ? ' · ' + t('stateDisabled') : ''}
                      </small>
                    </button>
                  );
                })}
              </div>
            </div>
            {(duplicate || taken) && (
              <p role="alert">{t(duplicate ? 'gatewayChangeDuplicate' : 'gatewayChangeTaken')}</p>
            )}
          </>
        )}
        {error && <p role="alert">{error}</p>}
        {!(review && editing) && (
          <div className="actions">
            <button type="button" className="quiet" disabled={busy} onClick={review ? back : close}>
              {t(review ? 'inspectBack' : 'dismiss')}
            </button>
            {!!routes.length && !!choices.length && (
              <button
                type="button"
                className="primary"
                onClick={() => void submit()}
                disabled={busy || (review ? !!review.result.CostIssue : !valid)}
              >
                {t(review ? 'gatewayChangeConfirm' : 'gatewayChangePreview')}
              </button>
            )}
          </div>
        )}
      </section>
    </FormDialog>
  );
}
