import assert from 'node:assert/strict';
import test from 'node:test';
import { frozenComposition } from '../src/features/agents/frozenComposition.ts';
import { sessionSnapshot } from './support/sessionSnapshot.mjs';

test('a snapshot without child definitions retains its primary bindings', () => {
  const snapshot = structuredClone(sessionSnapshot);
  snapshot.Recipe.SkillBindings = { guide: { Id: 'guide' } };
  snapshot.ConfigurationRevisions = { Skills: { guide: 3 } };
  const { primary, children } = frozenComposition(snapshot);
  assert.equal(children.size, 0);
  assert.deepEqual(primary.model, { Binding: snapshot.Binding, Instance: snapshot.Instance });
  assert.deepEqual(primary.skills, { guide: { Id: 'guide', Revision: 3 } });
});

test('each frozen alias has its own node and only its own tools and delegation targets', () => {
  const snapshot = structuredClone(sessionSnapshot);
  const reference = { Id: 'support' };
  const reviewer = { Id: 'reviewer' };
  const definition = {
    ...reference,
    Revision: 2,
    ModelRoute: { Id: snapshot.Binding.Id },
    Prompt: { Mode: 'None' },
    Tools: ['Read'],
    Delegates: ['review'],
  };
  const model = { Binding: snapshot.Binding, Instance: snapshot.Instance };
  snapshot.Recipe.Agents = { Bindings: { research: reference, backup: reference, review: reviewer } };
  snapshot.Recipe.Permissions = { AllowedTools: ['Read', 'Grep'], RequireApproval: ['Read'] };
  snapshot.Recipe.SkillBindings = { guide: { Id: 'guide' } };
  snapshot.ConfigurationRevisions = { Skills: { guide: 3 }, Agents: { support: 2, reviewer: 1 } };
  snapshot.ToolDefinitions = [{ Name: 'Read' }, { Name: 'Grep' }];
  snapshot.AgentDefinitions = {
    research: { Definition: definition, Model: model },
    backup: { Definition: definition, Model: model },
    review: {
      Definition: { ...definition, ...reviewer, Revision: 1, Tools: [], Delegates: ['research'] },
      Model: model,
    },
  };
  const { primary, children } = frozenComposition(snapshot);
  assert.deepEqual([...children.keys()], ['research', 'backup', 'review']);
  assert.deepEqual(primary.delegates, ['research', 'backup', 'review']);
  assert.deepEqual(children.get('research').agent.delegates, ['review']);
  assert.deepEqual(children.get('backup').agent.delegates, ['review']);
  assert.deepEqual(children.get('review').agent.delegates, ['research']);
  assert.deepEqual(children.get('review').agent.tools, []);
  assert.deepEqual(children.get('research').agent.tools, [
    { name: 'Read', definition: { Name: 'Read' }, approval: true },
  ]);
  assert.deepEqual(children.get('research').agent.skills, {});
});

test('an inheriting child gets only eligible frozen grants with their original approval flags', () => {
  const snapshot = structuredClone(sessionSnapshot);
  snapshot.Recipe.Agents = { Bindings: { reader: { Id: 'reader' } } };
  snapshot.Recipe.Permissions = {
    AllowedTools: ['Read', 'Missing', 'Grep', 'AgentStart', 'TeamCreate', 'MainOnly'],
    RequireApproval: ['Read'],
    NativeTools: [
      { Tool: 'search', Driver: 'one' },
      { Tool: 'files', Driver: 'two' },
    ],
  };
  snapshot.ToolDefinitions = snapshot.Recipe.Permissions.AllowedTools.filter((name) => name !== 'Missing').map(
    (Name) => ({ Name, Attributes: { Scope: Name === 'MainOnly' ? 'Main' : 'Both' } }),
  );
  snapshot.Recipe.SkillBindings = { public: { Id: 'guide' }, private: { Id: 'secret' } };
  const Definition = { Tools: [], InheritTools: { Exclude: ['Grep', 'private', 'search'] }, Delegates: [] };
  snapshot.AgentDefinitions = {
    reader: { Definition, Model: { Binding: snapshot.Binding, Instance: snapshot.Instance } },
  };
  const child = () => frozenComposition(snapshot).children.get('reader').agent;
  assert.deepEqual(
    child().tools.map((t) => [t.name, t.approval]),
    [['Read', true]],
  );
  assert.deepEqual(child().nativeTools, [{ Tool: 'files', Driver: 'two' }]);
  assert.deepEqual(Object.keys(child().skills), ['public']);
  Definition.Delegates.push('reader');
  assert.deepEqual(
    child().tools.map((t) => t.name),
    ['Read', 'AgentStart', 'TeamCreate'],
  );
});
