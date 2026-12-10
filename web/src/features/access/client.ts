import { Scopes } from '@armillary/protocol';
import type {
  KeyIssued,
  KeyList,
  KeyView,
  PrincipalAccess,
  PrincipalList,
  PrincipalView,
  ResourceGrant,
  Scope,
} from '@armillary/protocol';
import type { Api } from '../../api.ts';
import { route } from '../../routes.ts';
import { validate } from '../../protocol.ts';

/** Every scope the Protocol registers, in registry order. */
export const scopes = Scopes as readonly Scope[];
/** The resource categories a grant names. */
export const resources = ['models', 'recipes', 'workspaces'] as const;

export async function principals(api: Api, after?: string): Promise<PrincipalList> {
  const value = await api.request(route('listPrincipals', {}, after ? { after } : undefined));
  validate('PrincipalList', value);
  return value as PrincipalList;
}
export async function createPrincipal(
  api: Api,
  id: string,
  name: string,
  access: PrincipalAccess,
): Promise<PrincipalView> {
  const value = await api.request(route('createPrincipal'), { id, name, access });
  validate('PrincipalView', value);
  return value as PrincipalView;
}
export async function setAccess(api: Api, id: string, access: PrincipalAccess): Promise<PrincipalView> {
  const value = await api.request(route('setPrincipalAccess', { principalId: id }), access);
  validate('PrincipalView', value);
  return value as PrincipalView;
}
export async function setEnabled(api: Api, id: string, enabled: boolean): Promise<PrincipalView> {
  const value = await api.request(route(enabled ? 'enablePrincipal' : 'disablePrincipal', { principalId: id }));
  validate('PrincipalView', value);
  return value as PrincipalView;
}
export async function keys(api: Api, principal: string, after?: string): Promise<KeyList> {
  const value = await api.request(route('listKeys', { principalId: principal }, after ? { after } : undefined));
  validate('KeyList', value);
  return value as KeyList;
}
export async function issueKey(
  api: Api,
  principal: string,
  key: { name: string; access: PrincipalAccess; expiresAt?: string },
): Promise<KeyIssued> {
  const value = await api.request(route('createKey', { principalId: principal }), key);
  validate('KeyIssued', value);
  return value as KeyIssued;
}
export async function revokeKey(api: Api, principal: string, key: string): Promise<KeyView> {
  const value = await api.request(route('revokeKey', { principalId: principal, keyId: key }));
  validate('KeyView', value);
  return value as KeyView;
}

/** The text a grant field shows: `all`, or the granted IDs separated by commas. */
export function grantText(grant: ResourceGrant): string {
  return grant.kind === 'all' ? 'all' : grant.ids.join(', ');
}
/** The grant a field names: `all`, or comma-separated IDs; an empty field grants none. */
export function grantOf(text: string): ResourceGrant {
  const trimmed = text.trim();
  if (trimmed === 'all') return { kind: 'all' };
  return {
    kind: 'ids',
    ids: [
      ...new Set(
        trimmed
          .split(',')
          .map((id) => id.trim())
          .filter(Boolean),
      ),
    ],
  };
}
