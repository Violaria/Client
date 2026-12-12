// Records the hash of every packaged file of the web release next to the Protocol version it was built against.
import { CurrentProtocolVersion } from '../vendor/armillaryProtocolTypescript/index.js';
import { readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { resolve, relative } from 'node:path';
import { createHash } from 'node:crypto';

const MANIFEST = 'manifest.json';
const root = resolve('dist/web');
const files = {};

function walk(path) {
  for (const entry of readdirSync(path, { withFileTypes: true })) {
    const full = resolve(path, entry.name);
    if (entry.isDirectory()) {
      walk(full);
    } else if (entry.name !== MANIFEST) {
      files[relative(root, full)] = createHash('sha256').update(readFileSync(full)).digest('hex');
    }
  }
}

writeFileSync(
  resolve(root, 'THIRD-PARTY-NOTICES.md'),
  [
    readFileSync('cli/THIRD_PARTY.md', 'utf8'),
    '## Stellar catalogue',
    readFileSync('assets/sky/LICENSE', 'utf8'),
    '## Alcarin Tengwar font',
    readFileSync('web/src/fonts/AlcarinTengwar-OFL.txt', 'utf8'),
  ].join('\n\n'),
);
walk(root);
const provenance = JSON.parse(readFileSync('vendor/armillaryProtocolTypescript/provenance.json', 'utf8'));
const manifest = { ProtocolVersion: CurrentProtocolVersion, ProtocolRevision: provenance.revision, Files: files };
writeFileSync(resolve(root, MANIFEST), `${JSON.stringify(manifest, null, 2)}\n`);
