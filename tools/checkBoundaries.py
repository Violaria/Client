#!/usr/bin/env python3
from pathlib import Path
import hashlib
import json
import tomllib

root = Path(__file__).resolve().parents[1]
for Member in ['cli', 'core']:
    Manifest = tomllib.loads((root / Member / 'Cargo.toml').read_text())
    Forbidden = {'ArmillaryCore', 'ArmillaryStore', 'ArmillaryTools', 'ArmillaryDrivers', 'Armillarium'}
    if Member == 'core':
        Forbidden.update({'ArmillaryCli', 'ratatui', 'crossterm', 'clap', 'qmetaobject', 'cxx-qt'})
    for Table in [Manifest, *Manifest.get('target', {}).values()]:
        for Kind in ['dependencies', 'build-dependencies', 'dev-dependencies']:
            for Key, Spec in Table.get(Kind, {}).items():
                Name = Spec.get('package', Key) if isinstance(Spec, dict) else Key
                if Name in Forbidden:
                    raise SystemExit(f'Forbidden dependency: {Member} -> {Name}')
                if Name == 'ArmillaryHost' and Kind == 'dependencies':
                    if (
                        Member != 'core'
                        or not Spec.get('optional')
                        or 'dep:ArmillaryHost' not in Manifest['features']['embedded']
                    ):
                        raise SystemExit('Only the embedded adapter in ArmillaryClient may link the Host')
                if isinstance(Spec, dict) and 'path' in Spec:
                    if not (root / Member / Spec['path']).resolve().is_relative_to(root):
                        raise SystemExit(f'External source path: {Name}')
for directory in ['cli/src', 'core/src', 'web/src']:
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
for Directory in ['cli/src', 'core/src']:
    for PathName in (root / Directory).rglob('*.rs'):
        if 'Ports' not in PathName.parts and any(
            Name in PathName.read_text()
            for Name in ['ArmillaryHost::', 'ArmillaryStore::', 'ArmillaryDrivers::', 'ArmillaryCore::']
        ):
            raise SystemExit(f'Client bypasses the application port: {PathName}')
print('Client boundaries and Protocol/Runtime provenance passed.')

for path in [root / 'web/src/app/App.tsx', *(root / 'web/src/features').rglob('*.tsx')]:
    if '.request(' in path.read_text() or 'fetch(' in path.read_text():
        raise SystemExit(f'View bypasses its controller: {path}')
for path in [root / 'cli/src/main.rs', root / 'web/src/main.tsx']:
    if len(path.read_text().splitlines()) > 25:
        raise SystemExit(f'Entrypoint contains application behavior: {path}')
for name in ['Editor.rs', 'Keys.rs', 'Store.rs', 'View.rs']:
    path = root / 'cli/src/Terminal' / name
    product = path.read_text().split('#[cfg(test)]')[0]
    if '.request(' in product or 'Ports::' in product:
        raise SystemExit(f'Terminal view/input bypasses its controller: {path}')
