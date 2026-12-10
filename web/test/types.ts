// Compile-time contract of the registry bindings. `tsc` checks this file; every line marked as an expected error
// names something the Protocol registry does not hold.
import { supports } from '../src/api.ts';
import { route } from '../src/routes.ts';
import { normalize, translator } from '../src/l10n.ts';
import type { Kind } from '../src/features/configuration/editor.ts';
import type { Command, Kind as GatewayKind } from '../src/features/gateway/client.ts';

const host = { features: [] };

route('listSessions');
route('getJob', { sessionId: 's', jobId: 'j' });
route('listJobs', { sessionId: 's' }, { before: '1' });
// @ts-expect-error an unregistered operation
route('listEverything');
// @ts-expect-error a path parameter is missing
route('getJob', { sessionId: 's' });
// @ts-expect-error path parameters are required
route('getJob');
// @ts-expect-error a parameter the path does not hold
route('getJob', { sessionId: 's', jobId: 'j', runId: 'r' });

supports(host, 'workflowWaits');
// @ts-expect-error an unregistered feature
supports(host, 'workflowWait');

translator(normalize('en'));
// @ts-expect-error an unregistered language
translator('fr');

export const registeredKind: Kind = 'recipes';
// @ts-expect-error an unregistered configuration kind
export const unregisteredKind: Kind = 'recipe';

export const gatewayCommand: Command = { operation: 'configurations/list', input: {} };
// @ts-expect-error a sub-path the gateway operation table does not hold
export const unregisteredCommand: Command = { operation: 'configurations/remove', input: {} };
export const instancePolicies: GatewayKind = 'instancePolicies';
// @ts-expect-error an unregistered gateway configuration kind
export const unregisteredGatewayKind: GatewayKind = 'instancePolicy';
