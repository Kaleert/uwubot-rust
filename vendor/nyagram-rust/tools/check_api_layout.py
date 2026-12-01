#!/usr/bin/env python3
"""Verify Java-style categories, reference snapshots, and preserved DTO helpers."""
from pathlib import Path
import json
root = Path(__file__).resolve().parents[1]
api = root / 'src/api'
reference = root / 'reference/generated'
assert not (api / 'runtime').exists()
assert not (api / 'generated').exists() and not (api / 'full').exists()
assert not (api/'java_parity.rs').exists()
assert reference.is_dir()
layout=json.loads((root/'schema/java-layout.json').read_text())
start='// BEGIN NYAGRAM JAVA PARITY (preserved by generate_api.py)'
end='// END NYAGRAM JAVA PARITY'
for module in ['methods','objects']:
    generated={p.relative_to(api):p for p in (api/module).rglob('*.rs')}
    refs={p.relative_to(reference):p for p in (reference/module).rglob('*.rs')}
    assert generated.keys()==refs.keys(), (set(generated)-set(refs),set(refs)-set(generated))
    for path in generated:
        compiled=generated[path].read_text()
        if start in compiled:
            assert module=='objects' and end in compiled, path
            compiled=compiled[:compiled.index(start)].rstrip()+'\n'
        assert compiled == refs[path].read_text(), path
    for name,group in layout[module].items():
        expected=api/module/group/(name+'.rs') if group else api/module/(name+'.rs')
        assert expected.is_file(), expected
    mod=(api/module/'mod.rs').read_text()
    assert 'pub use ' in mod
    for file in (api/module).rglob('*.rs'):
        if file.name == 'mod.rs': continue
        assert file.parent != api/module, f'Uncategorized Telegram API file: {file}'
assert (api/'meta/support.rs').read_bytes()==(reference/'meta/support.rs').read_bytes()
for type_name in ('user','chat','message','message_entity'):
    category=layout['objects'][type_name]
    p=api/'objects'/category/(type_name+'.rs')
    assert start in p.read_text() and end in p.read_text(),p
schema=json.loads((root/'schema/bot-api-10.4.json').read_text())
assert len(schema['methods'])==193 and len(schema['types'])==425
mod=(api/'mod.rs').read_text()
assert 'pub mod methods;' in mod and 'pub mod objects;' in mod
assert 'pub mod full;' not in mod and 'java_parity' not in mod
assert 'reference/generated/**' in (root/'Cargo.toml').read_text()
for d in ['src','tests','examples']:
    for f in (root/d).rglob('*.rs'):
        content=f.read_text()
        assert 'api::full' not in content and 'api::generated' not in content,f
print('OK: Java-style categories and public flat exports; pure reference; DTO parity helpers preserved')
