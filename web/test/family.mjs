import test from 'node:test';
import assert from 'node:assert/strict';
import {
  effective,
  memberEdits,
  members,
  overrides,
  memberView,
  branchNameProblem,
  mergePatch,
} from '../src/features/configuration/family.ts';
import { put, at } from '../src/features/configuration/editor.ts';

const family = () => ({
  Id: 'DeepSeek',
  Revision: 1,
  Root: {
    Budget: { MaxTurns: 6, TimeoutSeconds: 240 },
    Permissions: { AllowedTools: ['Read'], RequireApproval: [] },
    Note: 'x',
  },
  Branches: { Coding: { Permissions: { AllowedTools: ['Read', 'Edit'] } } },
});
// Applies the family writes the way the draft store does.
function writer(doc) {
  return {
    doc,
    set(path, value) {
      this.doc = put(this.doc, path, value);
    },
    remove(path) {
      const parent = at(this.doc, path.slice(0, -1));
      this.doc = put(
        this.doc,
        path.slice(0, -1),
        Object.fromEntries(Object.entries(parent).filter(([k]) => k !== path.at(-1))),
      );
    },
  };
}

test('members are the root and the branches, named as sessions choose them', () => {
  assert.deepEqual(
    members(family()).map((m) => m.label),
    ['DeepSeek@root', 'DeepSeek@Coding'],
  );
  assert.deepEqual(effective(family(), 'Coding').Permissions, { AllowedTools: ['Read', 'Edit'], RequireApproval: [] });
  assert.deepEqual(mergePatch({ a: 1, b: { c: 2 } }, { b: null }), { a: 1 });
});

test('a branch edit writes only the difference, and lists are replaced whole', () => {
  const w = writer(family());
  memberEdits(w.doc, 'Coding', w).set(['Budget', 'MaxTurns'], 9);
  assert.deepEqual(w.doc.Branches.Coding.Budget, { MaxTurns: 9 });
  assert.equal(w.doc.Root.Budget.MaxTurns, 6);
  memberEdits(w.doc, 'Coding', w).set(['Permissions', 'RequireApproval', 0], 'Edit');
  memberEdits(w.doc, 'Coding', w).append(['Permissions', 'RequireApproval'], 'Exec');
  assert.deepEqual(w.doc.Branches.Coding.Permissions.RequireApproval, ['Exec']);
  memberEdits(w.doc, 'Coding', w).set(['Permissions', 'AllowedTools', 1], 'Write');
  assert.deepEqual(w.doc.Branches.Coding.Permissions.AllowedTools, ['Read', 'Write']);
  memberEdits(w.doc, 'Coding', w).remove(['Permissions', 'AllowedTools', 0]);
  assert.deepEqual(w.doc.Branches.Coding.Permissions.AllowedTools, ['Write']);
  // Removing a field the root sets records its removal; the root keeps it.
  memberEdits(w.doc, 'Coding', w).remove(['Note']);
  assert.equal(w.doc.Branches.Coding.Note, null);
  assert.equal(effective(w.doc, 'Coding').Note, undefined);
  assert.equal(w.doc.Root.Note, 'x');
  assert.deepEqual(
    overrides(w.doc, 'Coding').map((o) => o.path.join('.')),
    ['Permissions.AllowedTools', 'Permissions.RequireApproval', 'Budget.MaxTurns', 'Note'],
  );
});

test('a root edit changes the root and every branch that does not override it', () => {
  const w = writer(family());
  memberEdits(w.doc, 'Root', w).set(['Budget', 'TimeoutSeconds'], 60);
  assert.equal(effective(w.doc, 'Coding').Budget.TimeoutSeconds, 60);
  assert.deepEqual(overrides(w.doc, 'Root'), []);
});

test('buffers, errors and branch names are seen from the member', () => {
  const view = memberView(
    'Coding',
    {
      a: { path: ['Branches', 'Coding', 'Budget'], text: '{', type: 'object' },
      b: { path: ['Root', 'x'], text: '', type: 'string' },
    },
    [
      ['Branches', 'Coding', 'Budget'],
      ['Root', 'Note'],
    ],
  );
  assert.deepEqual(Object.keys(view.buffers), ['["Budget"]']);
  assert.deepEqual(view.errors, [['Budget']]);
  assert.equal(branchNameProblem(family(), 'Coding'), 'recipeBranchNameTaken');
  assert.equal(branchNameProblem(family(), 'root'), 'recipeBranchNameInvalid');
  assert.equal(branchNameProblem(family(), '编码'), undefined);
  assert.equal(branchNameProblem(family(), 'a b'), 'recipeBranchNameInvalid');
  assert.equal(branchNameProblem(family(), 'a@b'), 'recipeBranchNameInvalid');
  assert.equal(branchNameProblem(family(), 'Review'), undefined);
});
