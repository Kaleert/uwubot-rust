#!/usr/bin/env python3
"""Inventory the original Java source and pin traceable Rust counterparts.
A mapped file means API surface/concept coverage, not proof of identical behavior.
"""
import argparse,hashlib,json,re
from pathlib import Path
parser=argparse.ArgumentParser();parser.add_argument('--java-root',type=Path);parser.add_argument('--check',action='store_true');args=parser.parse_args();output=Path('schema/java-parity.json')
layout=json.loads(Path('schema/java-layout.json').read_text())
def category_path(kind, filename):
    category=layout[kind].get(filename,'')
    return 'src/api/'+kind+'/'+(category+'/' if category else '')+filename+'.rs'
def snake(name):return re.sub(r'([a-z0-9])([A-Z])',r'\1_\2',re.sub(r'([A-Z]+)([A-Z][a-z])',r'\1_\2',name)).lower()
helpers={'InputRichBlockHeading':category_path('objects','input_rich_block_section_heading'),'ApiResponse':'src/api/meta/api_response.rs','ChatAction':'src/api/meta/chat_action.rs','InputFileSerializer':'src/api/meta/input_file.rs','ForumIconColor':'src/api/meta/forum_icon_color.rs','InputPaidMediaImpl':category_path('objects','input_paid_media'),'PaidMediaImpl':category_path('objects','paid_media'),'ReplyKeyboard':'src/api/meta/support.rs','InlineKeyboardRow':category_path('objects','inline_keyboard_markup'),'KeyboardRow':category_path('objects','reply_keyboard_markup'),'RichTextValue':category_path('objects','rich_text'),'SystemMessages':'src/util/message_utils.rs','WidgetLimits':'src/api/validation/mod.rs','ParseMode':category_path('methods','send_message'),'CommandProcessor':'src/bot/processor/mod.rs'}
conflicts={'StarBalance':'Legacy balance field conflicts with current StarAmount amount/nanostar_amount.','KeyboardButtonRequestUser':'Legacy singular request_user differs from official request_users.'}
subsystems={'api':'src/api','bot':'src/bot','callback':'src/callback','client':'src/client','command':'src/command','config':'src/config','context':'src/command/command_context.rs','core':'src/core','dispatcher':'src/dispatcher','event':'src/event','exception':'src/exception','exceptions':'src/exception','feature':'src/feature','fsm':'src/fsm','i18n':'src/i18n','meta':'src/meta','middleware':'src/middleware','pipeline':'src/pipeline','repository':'src/repository','security':'src/security','ui':'src/ui','util':'src/util','validation':'src/validation','webhook':'src/webhook'}
if args.java_root:
 root=args.java_root/'src/main/java/pro/kaleert/nyagram';schema=json.loads(Path('schema/bot-api-10.4.json').read_text());files=[]
 for file in sorted(root.rglob('*.java')):
  relative=file.relative_to(root).as_posix();source=file.read_bytes();text=source.decode();entry={'java':relative,'sha256':hashlib.sha256(source).hexdigest()};endpoint=re.search(r'(?:PATH|METHOD)\s*=\s*"([A-Za-z0-9]+)"',text) if relative.startswith('api/methods/') else None
  if endpoint:
   name=endpoint[1]
   if name not in schema['methods']:raise ValueError('Missing Telegram method: '+name)
   entry.update(coverage='typed-endpoint',endpoint=name,rust=category_path('methods',snake(name[0].upper()+name[1:])))
  elif file.stem in conflicts and relative.startswith('api/objects/'):
   entry.update(coverage='deferred-schema-conflict',reason=conflicts[file.stem])
  elif relative.startswith('api/objects/') and file.stem in schema['types']:
   entry.update(coverage='typed-object',rust='src/api/meta/input_file.rs' if file.stem=='InputFile' else category_path('objects',snake(file.stem)))
  elif file.stem in helpers:entry.update(coverage='rust-equivalent',rust=helpers[file.stem])
  elif file.stem=='NyagramUpdateChecker':entry.update(coverage='rust-equivalent',rust='src/core/update_checker.rs')
  else:entry.update(coverage='subsystem-equivalent',rust=subsystems[relative.split('/')[0]])
  files.append(entry)
 snapshot={'java_version':json.loads((args.java_root/'package.json').read_text())['version'],'scope':'File/API surface inventory. Behavioral evidence is recorded in docs/parity.md and internal tests.','files':files}
 if args.check:
  if json.loads(output.read_text())!=snapshot:raise SystemExit('Java source inventory changed; review and regenerate')
 else:output.write_text(json.dumps(snapshot,ensure_ascii=False,indent=2)+'\n')
else:snapshot=json.loads(output.read_text())
for entry in snapshot['files']:
 if 'rust' in entry and not Path(entry['rust']).exists():raise SystemExit('Missing Rust counterpart: '+entry['rust'])
counts={}
for entry in snapshot['files']:counts[entry['coverage']]=counts.get(entry['coverage'],0)+1
print(json.dumps(counts,sort_keys=True));print(f"{len(snapshot['files'])} original Java files inventoried")
