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
export const resources = ['Models', 'Recipes', 'Workspaces'] as const;

export async function principals(api: Api, after?: string): Promise<PrincipalList> {
  const value = await api.request(route('ListPrincipals', {}, after ? { After: after } : undefined));
  validate('PrincipalList', value);
  return value as PrincipalList;
}
export async function createPrincipal(
  api: Api,
  id: string,
  name: string,
  access: PrincipalAccess,
): Promise<PrincipalView> {
  const value = await api.request(route('CreatePrincipal'), { Id: id, Name: name, Access: access });
  validate('PrincipalView', value);
  return value as PrincipalView;
}
export async function setAccess(api: Api, id: string, access: PrincipalAccess): Promise<PrincipalView> {
  const value = await api.request(route('SetPrincipalAccess', { PrincipalId: id }), access);
  validate('PrincipalView', value);
  return value as PrincipalView;
}
export async function setEnabled(api: Api, id: string, enabled: boolean): Promise<PrincipalView> {
  const value = await api.request(route(enabled ? 'EnablePrincipal' : 'DisablePrincipal', { PrincipalId: id }));
  validate('PrincipalView', value);
  return value as PrincipalView;
}
export async function keys(api: Api, principal: string, after?: string): Promise<KeyList> {
  const value = await api.request(route('ListKeys', { PrincipalId: principal }, after ? { After: after } : undefined));
  validate('KeyList', value);
  return value as KeyList;
}
export async function issueKey(
  api: Api,
  principal: string,
  key: { Name: string; Access: PrincipalAccess; ExpiresAt?: string },
): Promise<KeyIssued> {
  const value = await api.request(route('CreateKey', { PrincipalId: principal }), key);
  validate('KeyIssued', value);
  return value as KeyIssued;
}
export async function revokeKey(api: Api, principal: string, key: string): Promise<KeyView> {
  const value = await api.request(route('RevokeKey', { PrincipalId: principal, KeyId: key }));
  validate('KeyView', value);
  return value as KeyView;
}

/** The text a grant field shows: `all`, or the granted IDs separated by commas. */
export function grantText(grant: ResourceGrant): string {
  return grant.Kind === 'All' ? 'All' : grant.Ids.join(', ');
}
/** The grant a field names: `all`, or comma-separated IDs; an empty field grants none. */
export function grantOf(text: string): ResourceGrant {
  const trimmed = text.trim();
  if (trimmed === 'All') return { Kind: 'All' };
  return {
    Kind: 'Ids',
    Ids: [
      ...new Set(
        trimmed
          .split(',')
          .map((id) => id.trim())
          .filter(Boolean),
      ),
    ],
  };
}
