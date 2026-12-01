#!/usr/bin/env python3
"""Normalize official Telegram HTML into a reviewed, versioned offline schema."""
import argparse, hashlib, json, re
from pathlib import Path
from lxml import html

def text(node): return ' '.join(node.text_content().split())
def extract(source):
 root=html.fromstring(source); types={}; methods={}
 version=re.search(r'Bot API (\d+\.\d+)',text(root))
 if not version or version.group(1)!='10.4':raise ValueError('Expected the reviewed Bot API 10.4 HTML snapshot')
 for heading in root.xpath('//h4'):
  name=text(heading)
  if not re.fullmatch(r'[A-Za-z][A-Za-z0-9]+',name): continue
  siblings=[]
  for item in heading.itersiblings():
   if item.tag in ('h3','h4'):break
   siblings.append(item)
  tables=[n for n in siblings if n.tag=='table']; description=' '.join(text(n) for n in siblings if n.tag=='p')
  entry={'description':description,'fields':[]}
  if tables:
   for row in tables[0].xpath('.//tr')[1:]:
    cells=row.xpath('./td')
    if len(cells)<3:continue
    field,kind=text(cells[0]),text(cells[1]); required=text(cells[2])=='Yes' if name[0].islower() else not text(cells[2]).startswith('Optional.')
    entry['fields'].append({'name':field,'type':kind,'required':required,'description':text(cells[-1])})
  if name[0].isupper():
   variants=[]
   for ul in siblings:
    if ul.tag=='ul': variants += [text(li) for li in ul.xpath('./li') if re.fullmatch(r'[A-Z][A-Za-z0-9]+', text(li))]
   if variants:entry['variants']=variants
   if description or tables or variants:types[name]=entry
  else:
   # Return types are documented in prose, often with a hyperlink.
   normalized=description.replace('True','Boolean').replace('True','Boolean')
   patterns=[r'[Rr]eturns (?:an? )?(Array of [A-Z][A-Za-z0-9]+)', r'(?:[Rr]eturns |(?:the |an? )?)([A-Z][A-Za-z0-9]+)(?: objects?| object| is returned)',r'[Rr]eturns (Boolean|String|Integer)']
   result=None
   # Preserve heterogeneous edit-message responses.
   if 'otherwise' in description and ('True' in description or 'True' in text(heading)) and 'Message' in description:result='Message or Boolean'
   if result is None:
    for pattern in patterns:
     match=re.search(pattern,normalized)
     if match: result=match.group(1);break
   entry['returns']=result
   if tables or 'Requires no parameters' in description or name in ['getMe','getWebhookInfo','logOut','close','getMyCommands','getMyName','getMyDescription','getMyShortDescription']:methods[name]=entry
 overrides=json.loads((Path(__file__).parent.parent/'schema/return-types-10.4.json').read_text())
 for name,result in overrides.items():
  if name not in methods:raise ValueError('Return override references missing method '+name)
  methods[name]['returns']=result
 if any(not method['returns'] for method in methods.values()):raise ValueError('Unresolved method result')
 # Preserve schema facts, without redistributing the reference's prose.
 for name,entry in list(types.items())+list(methods.items()):
  for field in entry['fields']:
   description=field.pop('description')
   if field['type']=='String' and 'attach://' in description:field['type']='InputFile or String'
   if field['name'] in ('type','status','source') and field['type']=='String':
    match=re.search(r'(?:always [“\"\']([^”\"\']+)|must be [“\"\']?([a-z][a-z0-9_]+))',description)
    if match:field['literal']=match.group(1) or match.group(2)
  entry.pop('description',None)
 return {'source':'https://core.telegram.org/bots/api','version':'10.4','sha256':hashlib.sha256(source).hexdigest(),'types':types,'methods':methods}
if __name__=='__main__':
 parser=argparse.ArgumentParser(); parser.add_argument('html');parser.add_argument('output'); args=parser.parse_args()
 schema=extract(Path(args.html).read_bytes());Path(args.output).write_text(json.dumps(schema,ensure_ascii=False,indent=2)+'\n')
 print(f"{len(schema['types'])} types, {len(schema['methods'])} methods")
 print('Unresolved results:', ', '.join(k for k,v in schema['methods'].items() if not v['returns']))
