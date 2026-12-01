#!/usr/bin/env python3
"""Pin Java DTO helper names to handwritten Rust methods, independently of field setters.

This audits method presence, not behavioral equivalence. Regression and comparison
fixtures provide behavioral evidence. No source or dependency downloads are made.
"""
import argparse
import hashlib
import json
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
OUTPUT = ROOT / 'schema/java-dto-helpers.json'
START = '// BEGIN NYAGRAM JAVA PARITY (preserved by generate_api.py)'
END = '// END NYAGRAM JAVA PARITY'


def snake(name):
    return re.sub(r'([a-z0-9])([A-Z])', r'\1_\2', re.sub(r'([A-Z]+)([A-Z][a-z])', r'\1_\2', name)).lower()


def inventory(java_root):
    layout = json.loads((ROOT / 'schema/java-layout.json').read_text())['objects']
    source_root = java_root / 'src/main/java/pro/kaleert/nyagram/api/objects'
    entries = []
    for file in sorted(source_root.rglob('*.java')):
        key = snake(file.stem)
        if key not in layout:
            continue
        source = file.read_text()
        names = set(re.findall(r'@JsonIgnore\s+public\s+(?:static\s+)?[\w<>?, .]+\s+(\w+)\s*\(', source))
        # These helper groups are not annotated with JsonIgnore in the Java source.
        names.update({
            'User': ['getFullName', 'getMention', 'getHtmlLink', 'getDeepLink', 'checkIsBot', 'checkIsPremium'],
            'ChatPermissions': ['muteAll', 'full', 'textOnly', 'canSendMediaMessages'],
            'Update': ['getType', 'getChatId', 'getFromId', 'getPayload', 'isCommand', 'hasMessage', 'hasCallbackQuery', 'hasInlineQuery', 'hasEditedMessage', 'hasChannelPost', 'hasBusinessMessage', 'hasMyChatMember', 'hasChatMember', 'hasMessageReaction', 'hasManagedBot', 'hasSubscription'],
            'ResponseParameters': ['isMigration', 'isRateLimit'],
            'File': ['getDownloadUrl'],
            'WebhookInfo': ['isSet'],
        }.get(file.stem, []))
        for name in sorted(names):
            target = key
            method = snake(re.sub(r'^get(?=[A-Z])', '', name))
            if file.stem == 'Update' and name == 'getType': method = 'update_type'
            if file.stem == 'BusinessOpeningHours' and name == 'getDurationMinutes': target = 'business_opening_hours_interval'
            if file.stem == 'MessageEntity' and name == 'getText': method = 'extract_text'
            path = Path('src/api/objects') / layout[target] / (target + '.rs')
            body = (ROOT / path).read_text().split(START)[-1].split(END)[0]
            if not re.search(r'pub fn ' + re.escape(method) + r'\b', body):
                method = 'check_' + method
            if not re.search(r'pub fn ' + re.escape(method) + r'\b', body):
                raise ValueError(f'Missing handwritten helper: {file.name}#{name}')
            entries.append({'java': file.relative_to(source_root).as_posix(), 'java_method': name,
                            'java_sha256': hashlib.sha256(file.read_bytes()).hexdigest(),
                            'rust': path.as_posix(), 'rust_method': method})
    return entries


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--java-root', type=Path)
    parser.add_argument('--write', action='store_true')
    args = parser.parse_args()
    if args.write and not args.java_root:
        parser.error('--write requires --java-root')
    if args.java_root:
        entries = inventory(args.java_root)
        if args.write:
            OUTPUT.write_text(json.dumps(entries, ensure_ascii=False, indent=2) + '\n')
        elif entries != json.loads(OUTPUT.read_text()):
            raise SystemExit('Java DTO helper inventory changed; review before regenerating')
    else:
        entries = json.loads(OUTPUT.read_text())
    for entry in entries:
        source = (ROOT / entry['rust']).read_text()
        if START not in source or END not in source:
            raise SystemExit(f'Missing protected helper block: {entry["rust"]}')
        source = source.split(START, 1)[1].split(END, 1)[0]
        if not re.search(r'pub fn ' + re.escape(entry['rust_method']) + r'\b', source):
            raise SystemExit(f'Missing helper: {entry["rust"]}::{entry["rust_method"]}')
    print(f'{len(entries)} Java DTO helper mappings verified (presence, not full behavioral parity)')


if __name__ == '__main__':
    main()
