import assert from 'node:assert/strict';
import test from 'node:test';
import { frozenComposition } from '../src/features/agents/frozenComposition.ts';
import { sessionSnapshot } from './support/sessionSnapshot.mjs';

test('a snapshot without child definitions retains its primary bindings', () => {
  const snapshot = structuredClone(sessionSnapshot);
  snapshot.recipe.skillBindings = { guide: { id: 'guide', revision: 3 } };
  const { primary, children } = frozenComposition(snapshot);
  assert.equal(children.size, 0);
  assert.deepEqual(primary.model, { binding: snapshot.binding, instance: snapshot.instance });
  assert.deepEqual(primary.skills, snapshot.recipe.skillBindings);
});

test('each frozen alias has its own node and only its own tools and delegation targets', () => {
  const snapshot = structuredClone(sessionSnapshot);
  const reference = { id: 'support', revision: 2 };
  const reviewer = { id: 'reviewer', revision: 1 };
  const definition = {
    ...reference,
    modelBinding: { id: snapshot.binding.id, revision: snapshot.binding.revision },
    prompt: { mode: 'none' },
    tools: ['Read'],
    delegates: ['review'],
  };
  const model = { binding: snapshot.binding, instance: snapshot.instance };
  snapshot.recipe.agents = { bindings: { research: reference, backup: reference, review: reviewer } };
  snapshot.recipe.permissions = { allowedTools: ['Read', 'Grep'], requireApproval: ['Read'] };
  snapshot.recipe.skillBindings = { guide: { id: 'guide', revision: 3 } };
  snapshot.toolDefinitions = [{ name: 'Read' }, { name: 'Grep' }];
  snapshot.agentDefinitions = {
    research: { definition, model },
    backup: { definition, model },
    review: { definition: { ...definition, ...reviewer, tools: [], delegates: ['research'] }, model },
  };
  const { primary, children } = frozenComposition(snapshot);
  assert.deepEqual([...children.keys()], ['research', 'backup', 'review']);
  assert.deepEqual(primary.delegates, ['research', 'backup', 'review']);
  assert.deepEqual(children.get('research').agent.delegates, ['review']);
  assert.deepEqual(children.get('backup').agent.delegates, ['review']);
  assert.deepEqual(children.get('review').agent.delegates, ['research']);
  assert.deepEqual(children.get('review').agent.tools, []);
  assert.deepEqual(children.get('research').agent.tools, [
    { name: 'Read', definition: { name: 'Read' }, approval: true },
  ]);
  assert.deepEqual(children.get('research').agent.skills, {});
});
