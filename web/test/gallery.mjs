import test from 'node:test';
import assert from 'node:assert/strict';
import { galleryProfiles, extraCards } from '../src/features/devices/gallery.ts';

test('an absent or malformed gallery never replaces registered devices', () => {
  for (const value of [undefined, 'bad', '{"Items":[{}]}', '{"Items":[]}'])
    assert.deepEqual(galleryProfiles(value), []);
});
test('gallery cards cannot take a member name, ID or number and never modify the inventory', () => {
  const at = new Date(0).toISOString();
  const member = Object.freeze({
    Id: 'b113fe77-e02e-4398-b03c-05d3776ef861',
    Name: 'Alpha',
    Number: 8,
    Platform: 'Linux',
    Online: false,
    Membership: 'Active',
    SeenAt: at,
    LeaseExpiresAt: at,
    Folders: [],
    Programs: [],
    Jobs: 0,
  });
  const members = Object.freeze([member]);
  const beta = { ...member, Name: 'Beta', Id: 'b113fe77-e02e-4398-b03c-05d3776ef862' };
  const profiles = galleryProfiles(
    JSON.stringify({ Items: [{ ...beta, Name: member.Name }, { ...beta, Id: member.Id }, beta, beta] }),
  );
  assert.equal(profiles.length, 4);
  const cards = extraCards(members, profiles, 1000);
  assert.deepEqual(
    cards.map((x) => [x.Name, x.Number]),
    [['Beta', 9]],
  );
  assert.equal(members.length, 1);
  assert.equal(profiles[2].Number, 8);
  assert.equal(profiles[2].SeenAt, at);
});
