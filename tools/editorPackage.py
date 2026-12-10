#!/usr/bin/env python3
"""Packs the editor extension as a .vsix file."""

import argparse
import json
import zipfile
from pathlib import Path

root = Path(__file__).resolve().parents[1]
source = root / 'editors/vscode'
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('output', type=Path)
output = parser.parse_args().output
about = json.loads((source / 'package.json').read_text())
MANIFEST = f"""<?xml version="1.0" encoding="utf-8"?>
<PackageManifest Version="2.0.0" xmlns="http://schemas.microsoft.com/developer/vsx-schema/2011">
  <Metadata>
    <Identity Language="en-US" Id="{about['name']}" Version="{about['version']}" Publisher="{about['publisher']}"/>
    <DisplayName>{about['displayName']}</DisplayName>
    <Description xml:space="preserve">{about['description']}</Description>
    <Properties>
      <Property Id="Microsoft.VisualStudio.Code.Engine" Value="{about['engines']['vscode']}"/>
      <Property Id="Microsoft.VisualStudio.Code.ExtensionKind" Value="{','.join(about['extensionKind'])}"/>
    </Properties>
  </Metadata>
  <Installation><InstallationTarget Id="Microsoft.VisualStudio.Code"/></Installation>
  <Dependencies/>
  <Assets>
    <Asset Type="Microsoft.VisualStudio.Code.Manifest" Path="extension/package.json" Addressable="true"/>
  </Assets>
</PackageManifest>
"""
TYPES = """<?xml version="1.0" encoding="utf-8"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension=".json" ContentType="application/json"/><Default Extension=".js" ContentType="application/javascript"/><Default Extension=".md" ContentType="text/markdown"/><Default Extension=".vsixmanifest" ContentType="text/xml"/></Types>
"""
entries = {
    'extension.vsixmanifest': MANIFEST.encode(),
    '[Content_Types].xml': TYPES.encode(),
    'extension/LICENSE.md': (root / 'LICENSE.md').read_bytes(),
    **{f'extension/{path.name}': path.read_bytes() for path in sorted(source.iterdir())},
}
with zipfile.ZipFile(output, 'w', zipfile.ZIP_DEFLATED) as package:
    for name, content in entries.items():
        # A fixed time makes the package depend on its content alone.
        package.writestr(zipfile.ZipInfo(name, (2026, 1, 1, 0, 0, 0)), content, zipfile.ZIP_DEFLATED)
