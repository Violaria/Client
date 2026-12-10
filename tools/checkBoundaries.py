#!/usr/bin/env python3
from pathlib import Path
import hashlib
import json
import tomllib

root = Path(__file__).resolve().parents[1]
manifest = tomllib.loads((root / 'cli/Cargo.toml').read_text())
for name, spec in manifest['dependencies'].items():
    if name in {'armillaryCore', 'armillaryStore', 'armillaryTools', 'armillaryDrivers', 'armillarium'}:
        raise SystemExit(f'Forbidden runtime dependency: {name}')
    if isinstance(spec, dict) and 'path' in spec and not (root / 'cli' / spec['path']).resolve().is_relative_to(root):
        raise SystemExit(f'External source path: {name}')
for directory in ['cli/src', 'web/src']:
    for path in (root / directory).rglob('*'):
        if path.is_file() and path.suffix in {'.rs', '.ts', '.tsx', '.js'}:
            text = path.read_text()
            if '../Server' in text or '/crates/core' in text:
                raise SystemExit(f'Server source dependency: {path}')
for package in (root / 'vendor').iterdir():
    provenance = json.loads((package / 'provenance.json').read_text())
    actual = {
        str(p.relative_to(package)) for p in package.rglob('*') if p.is_file() and p != package / 'provenance.json'
    }
    expected = set(provenance['files'])
    if actual != expected:
        raise SystemExit(f'Unexpected artifact files: {package.name}')
    for name, expected in provenance['files'].items():
        if hashlib.sha256((package / name).read_bytes()).hexdigest() != expected:
            raise SystemExit(f'Protocol artifact drift: {package.name}/{name}')
revisions = {
    json.loads(p.read_text())['revision'] for p in (root / 'vendor').glob('armillaryProtocol*/provenance.json')
}
if len(revisions) != 1:
    raise SystemExit('Rust and JavaScript Protocol revisions disagree')
runtime = json.loads((root / 'vendor/armillaryRuntime/provenance.json').read_text())
if runtime['protocolRevision'] not in revisions:
    raise SystemExit('Runtime and Client Protocol revisions differ')
for path in (root / 'cli/src').rglob('*.rs'):
    if 'ports' not in path.parts and any(
        term in path.read_text()
        for term in ['armillaryHost::', 'armillaryStore::', 'armillaryDrivers::', 'armillaryCore::']
    ):
        raise SystemExit(f'UI bypasses the application port: {path}')
print('Client boundaries and Protocol/Runtime provenance passed.')

for path in [root / 'web/src/app/App.tsx', *(root / 'web/src/features').rglob('*.tsx')]:
    if '.request(' in path.read_text() or 'fetch(' in path.read_text():
        raise SystemExit(f'View bypasses its controller: {path}')
for path in [root / 'cli/src/main.rs', root / 'web/src/main.tsx']:
    if len(path.read_text().splitlines()) > 25:
        raise SystemExit(f'Entrypoint contains application behavior: {path}')
for name in ['editor.rs', 'keys.rs', 'store.rs', 'view.rs']:
    path = root / 'cli/src/terminal' / name
    product = path.read_text().split('#[cfg(test)]')[0]
    if '.request(' in product or 'ports::' in product:
        raise SystemExit(f'Terminal view/input bypasses its controller: {path}')
