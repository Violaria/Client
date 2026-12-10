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
  id: 'DeepSeek',
  revision: 1,
  root: {
    budget: { maxTurns: 6, timeoutSeconds: 240 },
    permissions: { allowedTools: ['Read'], requireApproval: [] },
    note: 'x',
  },
  branches: { Coding: { permissions: { allowedTools: ['Read', 'Edit'] } } },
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
  assert.deepEqual(effective(family(), 'Coding').permissions, { allowedTools: ['Read', 'Edit'], requireApproval: [] });
  assert.deepEqual(mergePatch({ a: 1, b: { c: 2 } }, { b: null }), { a: 1 });
});

test('a branch edit writes only the difference, and lists are replaced whole', () => {
  const w = writer(family());
  memberEdits(w.doc, 'Coding', w).set(['budget', 'maxTurns'], 9);
  assert.deepEqual(w.doc.branches.Coding.budget, { maxTurns: 9 });
  assert.equal(w.doc.root.budget.maxTurns, 6);
  memberEdits(w.doc, 'Coding', w).set(['permissions', 'requireApproval', 0], 'Edit');
  memberEdits(w.doc, 'Coding', w).append(['permissions', 'requireApproval'], 'Exec');
  assert.deepEqual(w.doc.branches.Coding.permissions.requireApproval, ['Exec']);
  memberEdits(w.doc, 'Coding', w).set(['permissions', 'allowedTools', 1], 'Write');
  assert.deepEqual(w.doc.branches.Coding.permissions.allowedTools, ['Read', 'Write']);
  memberEdits(w.doc, 'Coding', w).remove(['permissions', 'allowedTools', 0]);
  assert.deepEqual(w.doc.branches.Coding.permissions.allowedTools, ['Write']);
  // Removing a field the root sets records its removal; the root keeps it.
  memberEdits(w.doc, 'Coding', w).remove(['note']);
  assert.equal(w.doc.branches.Coding.note, null);
  assert.equal(effective(w.doc, 'Coding').note, undefined);
  assert.equal(w.doc.root.note, 'x');
  assert.deepEqual(
    overrides(w.doc, 'Coding').map((o) => o.path.join('.')),
    ['permissions.allowedTools', 'permissions.requireApproval', 'budget.maxTurns', 'note'],
  );
});

test('a root edit changes the root and every branch that does not override it', () => {
  const w = writer(family());
  memberEdits(w.doc, 'root', w).set(['budget', 'timeoutSeconds'], 60);
  assert.equal(effective(w.doc, 'Coding').budget.timeoutSeconds, 60);
  assert.deepEqual(overrides(w.doc, 'root'), []);
});

test('buffers, errors and branch names are seen from the member', () => {
  const view = memberView(
    'Coding',
    {
      a: { path: ['branches', 'Coding', 'budget'], text: '{', type: 'object' },
      b: { path: ['root', 'x'], text: '', type: 'string' },
    },
    [
      ['branches', 'Coding', 'budget'],
      ['root', 'note'],
    ],
  );
  assert.deepEqual(Object.keys(view.buffers), ['["budget"]']);
  assert.deepEqual(view.errors, [['budget']]);
  assert.equal(branchNameProblem(family(), 'Coding'), 'recipeBranchNameTaken');
  assert.equal(branchNameProblem(family(), 'root'), 'recipeBranchNameInvalid');
  assert.equal(branchNameProblem(family(), '编码'), undefined);
  assert.equal(branchNameProblem(family(), 'a b'), 'recipeBranchNameInvalid');
  assert.equal(branchNameProblem(family(), 'a@b'), 'recipeBranchNameInvalid');
  assert.equal(branchNameProblem(family(), 'Review'), undefined);
});
