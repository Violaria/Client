import type { SessionSettingsUpdate, SessionSettingsView } from '@armillary/protocol';
import type { Api } from '../../api.ts';
import { route } from '../../routes.ts';
import { validate } from '../../protocol.ts';

/** The Session's settings and the controls its Route offers. */
export async function readSessionSettings(api: Api, session: string): Promise<SessionSettingsView> {
  const value = await api.request(route('SessionSettings', { SessionId: session }));
  validate('SessionSettingsView', value);
  return value as SessionSettingsView;
}

/** Publishes the whole settings at the revision the editor started from. */
export async function publishSessionSettings(
  api: Api,
  session: string,
  update: SessionSettingsUpdate,
): Promise<SessionSettingsView> {
  const value = await api.request(route('PublishSessionSettings', { SessionId: session }), update);
  validate('SessionSettingsView', value);
  return value as SessionSettingsView;
}
