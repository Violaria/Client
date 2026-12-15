import test from 'node:test';
import assert from 'node:assert/strict';
import { boundRecipe, destinations, reach, sources, exclusions } from '../src/features/configuration/layers.ts';

test('Global reach respects branch patches, user overrides, workspace drops and standalone recipes', () => {
  const configs = {
    GlobalSettings: [{ Id: 'Global', Revision: 1, SkillBindings: { removed: { Id: 'old' } } }],
    UserSettings: [{ Id: 'me', Revision: 1, SkillBindings: { local: { Id: 'mine' } } }],
    RecipeFamilies: [
      {
        Id: 'Family',
        Revision: 2,
        Root: { Without: { Skills: ['*'] }, CapabilityBindings: { draw: { Id: 'Gemini' } } },
        Branches: { Full: { Without: null, CapabilityBindings: { draw: null } } },
      },
    ],
    Recipes: [
      { Id: 'Solo', Revision: 1 },
      { Id: 'Family@Full', Revision: 2 },
    ],
    WorkspaceSettings: [{ Id: 'Project', Revision: 1, Without: { CapabilityBindings: ['draw'] } }],
  };
  const rows = reach(
    configs,
    { Id: 'Global', CapabilityBindings: { draw: { Id: 'Image' } }, SkillBindings: { local: { Id: 'any' } } },
    'me',
    ['Project', 'Other'],
  );
  const targets = (name) => Object.fromEntries(rows.find((row) => row.entry.name === name).targets);
  assert.deepEqual(targets('draw'), { Other: ['Family@Full', 'Solo'] });
  assert.deepEqual(targets('removed'), { Project: ['Family@Full', 'Solo'], Other: ['Family@Full', 'Solo'] });
  assert.deepEqual(targets('local'), {});
});

test('sources distinguish aliases from skills and keep instruction parts in order', () => {
  const items = sources(
    { Instructions: 'Global', SkillBindings: { same: { Id: 'Shared' } } },
    { Instructions: 'Me' },
    {
      Prompts: { System: { Mode: 'Reference', Reference: { Id: 'System' } } },
      CapabilityBindings: { same: { Id: 'Cloud' } },
    },
    { Instructions: 'Local', SkillBindings: { same: { Id: 'Project' } } },
  );
  assert.deepEqual(
    items.filter((row) => row.field === 'Instructions').map((row) => row.source),
    ['Global', 'User', 'Recipe', 'Workspace'],
  );
  assert.deepEqual(
    items.filter((row) => row.name === 'same').map((row) => row.source),
    ['Workspace', 'Recipe'],
  );
});

test('shared reach is grouped without hiding workspace differences', () => {
  const rows = reach(
    {
      GlobalSettings: [],
      UserSettings: [],
      RecipeFamilies: [],
      Recipes: [{ Id: 'A' }, { Id: 'B' }],
      WorkspaceSettings: [{ Id: 'Other', Revision: 1, Without: { Skills: ['review'] } }],
    },
    { SkillBindings: { review: {}, loop: {} }, CapabilityBindings: { draw: {} } },
    'me',
    ['Project', 'Another', 'Other'],
  );
  const groups = destinations(rows);
  assert.equal(groups.length, 2);
  assert.deepEqual([...groups[0].targets.values()], [['Project', 'Another']]);
  assert.deepEqual([...groups[1].targets.values()], [['Project', 'Another', 'Other']]);
  assert.deepEqual([...groups[1].entries.keys()], ['SkillBindings', 'CapabilityBindings']);
});

test('inheritance switches cover all, one exception and re-enabling from a wildcard', () => {
  const names = ['a', 'b'];
  assert.deepEqual(exclusions(names, []), ['*']);
  assert.deepEqual(exclusions(names, ['*'], 'a'), ['b']);
  assert.deepEqual(exclusions(names, ['b'], 'b'), []);
  assert.deepEqual(exclusions(names, [], 'a'), ['a']);
  assert.deepEqual(exclusions(names, ['b']), []);
});

test('map and tab counts include inherited bindings without copying them into drafts', () => {
  const recipe = { Without: { Skills: ['a'] }, CapabilityBindings: { draw: { Id: 'Local' } } };
  const shown = boundRecipe(
    {
      GlobalSettings: [
        {
          Id: 'Global',
          SkillBindings: { a: { Id: 'A' }, b: { Id: 'B' } },
          CapabilityBindings: { draw: { Id: 'Cloud' }, speak: { Id: 'Voice' } },
        },
      ],
      UserSettings: [{ Id: 'me', SkillBindings: { b: { Id: 'Personal' } } }],
    },
    'me',
    recipe,
  );
  assert.deepEqual(shown.SkillBindings, { b: { Id: 'Personal' } });
  assert.deepEqual(shown.CapabilityBindings, { draw: { Id: 'Local' }, speak: { Id: 'Voice' } });
  assert.equal(recipe.SkillBindings, undefined);
  assert.deepEqual(Object.keys(recipe.CapabilityBindings), ['draw']);
});
