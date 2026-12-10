import type { McpConnectionList, McpDiscovery } from '@armillary/protocol';
import { supports } from '../../api.ts';
import type { Api } from '../../api.ts';
import { route } from '../../routes.ts';
import { Failure, validate } from '../../protocol.ts';
export async function connections(api: Api): Promise<McpConnectionList> {
  if (!supports(api, 'mcpTools')) throw new Failure('mcp.unsupported', 'Host does not support MCP tools');
  const value = await api.request(route('listMcpConnections'));
  validate('McpConnectionList', value);
  return value as McpConnectionList;
}
export async function discover(api: Api, id: string): Promise<McpDiscovery> {
  if (!supports(api, 'mcpTools')) throw new Failure('mcp.unsupported', 'Host does not support MCP tools');
  const value = await api.request(route('probeMcpConnection', { serverId: id }));
  validate('McpDiscovery', value);
  const result = value as McpDiscovery;
  if (result.serverId !== id) throw new Failure('protocol.invalid', 'MCP discovery belongs to a different server');
  return result;
}
