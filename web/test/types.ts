// Compile-time contract of the registry bindings. `tsc` checks this file; every line marked as an expected error
// names something the Protocol registry does not hold.
import { supports } from '../src/api.ts';
import { route } from '../src/routes.ts';
import { normalize, translator } from '../src/l10n.ts';
import type { Kind } from '../src/features/configuration/editor.ts';
import type { Command, Kind as GatewayKind } from '../src/features/gateway/client.ts';

const host = { features: [] };

route('ListSessions');
route('GetJob', { SessionId: 's', JobId: 'j' });
route('ListJobs', { SessionId: 's' }, { Before: '1' });
// @ts-expect-error an unregistered operation
route('listEverything');
// @ts-expect-error a path parameter is missing
route('GetJob', { SessionId: 's' });
// @ts-expect-error path parameters are required
route('GetJob');
// @ts-expect-error a parameter the path does not hold
route('GetJob', { SessionId: 's', JobId: 'j', runId: 'r' });

supports(host, 'WorkflowWaits');
// @ts-expect-error an unregistered feature
supports(host, 'workflowWait');

translator(normalize('en'));
translator('fr');
// @ts-expect-error an unregistered language
translator('xx-XX');

export const registeredKind: Kind = 'Recipes';
// @ts-expect-error an unregistered configuration kind
export const unregisteredKind: Kind = 'Recipe';

export const gatewayCommand: Command = { operation: 'Configurations/List', input: {} };
// @ts-expect-error a sub-path the gateway operation table does not hold
export const unregisteredCommand: Command = { operation: 'configurations/remove', input: {} };
export const instancePolicies: GatewayKind = 'InstancePolicies';
// @ts-expect-error an unregistered gateway configuration kind
export const unregisteredGatewayKind: GatewayKind = 'instancePolicy';
