#!/usr/bin/env python3
"""Generate typed Telegram API bindings from the pinned normalized schema. No network."""
import argparse, hashlib, json, re, subprocess, tempfile
from pathlib import Path
SCHEMA=Path('schema/bot-api-10.4.json')
LAYOUT=Path('schema/java-layout.json')
PARITY_START='// BEGIN NYAGRAM JAVA PARITY (preserved by generate_api.py)'
PARITY_END='// END NYAGRAM JAVA PARITY'
def snake(s): return re.sub(r'([a-z0-9])([A-Z])',r'\1_\2',re.sub(r'([A-Z]+)([A-Z][a-z])',r'\1_\2',s)).lower()
def fieldname(s):return {'type':'kind','self':'self_value'}.get(s, 'r#'+s if s in {'ref','match','loop','move','async','await','fn','mod','struct','enum','use','where','in','box','pub'} else s)
def doc(s):return ''.join('///'+(' '+line if line else '')+'\n' for line in s.split('\n'))
def api_link(name):
 return f'<https://core.telegram.org/bots/api#{name.lower()}>'

def since():
 return '\n\n# Доступность\n\nНачиная с версии Nyagram 0.1.0.'

def function_doc(summary, arguments, returns, errors=None):
 parts=[summary]
 if arguments:
  parts.append('# Параметры\n\n'+'\n'.join(f'- `{name}` — {description}' for name,description in arguments))
 parts.append('# Возвращаемое значение\n\n'+returns)
 if errors:
  parts.append('# Errors\n\n'+errors)
 parts.append(since().strip())
 return doc('\n\n'.join(parts))

FIELD_DESCRIPTIONS = {
 'chat_id': 'Идентификатор или имя целевого чата, если метод принимает имя.',
 'from_chat_id': 'Идентификатор или имя исходного чата.',
 'user_id': 'Идентификатор пользователя Telegram.',
 'message_id': 'Идентификатор сообщения в чате.',
 'message_thread_id': 'Идентификатор темы, в которой выполняется запрос.',
 'inline_message_id': 'Идентификатор сообщения, отправленного через inline-режим.',
 'text': 'Текст сообщения или ответа.',
 'caption': 'Подпись к медиафайлу.',
 'parse_mode': 'Режим разметки текста, например `HTML` или `MarkdownV2`.',
 'reply_markup': 'Клавиатура или другое оформление ответа.',
 'latitude': 'Географическая широта в градусах.',
 'longitude': 'Географическая долгота в градусах.',
 'secret_token': 'Секрет для проверки заголовка входящих запросов webhook.',
 'offset': 'Позиция, с которой Telegram должен вернуть обновления или результаты.',
}

def argument_doc(field):
 key=field['name']
 return FIELD_DESCRIPTIONS.get(key,f'Значение поля Bot API `{key}` типа `{field["type"]}`.')

def field_doc(field, request=False):
 key=field['name']
 if 'literal' in field:
  return doc(f'В JSON поле `{key}` имеет фиксированное значение `{field["literal"]}`.')
 description=argument_doc(field)
 if field['required']:
  return doc(description+' Поле обязательно.'+(' Задайте его перед отправкой запроса.' if request else ''))
 return doc(description+' Поле можно опустить. При `None` ключ отсутствует в JSON.')

def setter_doc(field):
 return function_doc(f'Задаёт поле `{field["name"]}`.', [('value',argument_doc(field))],
                     'Обновлённый объект для дальнейшей настройки.')

def module_doc(group, category):
 label='Запросы' if group=='methods' else 'Объекты'
 return f'//! {label} Telegram Bot API'+(f' из категории `{category}`.' if category else '.')+'\n'

MESSAGE_EDIT_TARGETS = {
 'editMessageText', 'editMessageCaption', 'editMessageMedia', 'editMessageLiveLocation',
 'stopMessageLiveLocation', 'editMessageWidgetData', 'editMessageReplyMarkup',
}

REQUEST_DOCS = {
 'sendPoll': 'Отправляет опрос с 1–12 вариантами. Для викторины укажите индексы правильных ответов в порядке возрастания.',
 'sendLocation': 'Отправляет статическую, живую или эфемерную геопозицию. Для эфемерной геопозиции укажите нулевой период обновления.',
 'editMessageLiveLocation': 'Обновляет живую геопозицию по паре идентификаторов чата и сообщения или по идентификатору inline-сообщения.',
 'stopMessageLiveLocation': 'Останавливает обновление живой геопозиции. Укажите чат и сообщение либо идентификатор inline-сообщения.',
 'editMessageReplyMarkup': 'Заменяет или удаляет inline-клавиатуру. Укажите чат и сообщение либо идентификатор inline-сообщения.',
 'editMessageWidgetData': 'Обновляет данные виджета. Укажите чат и сообщение либо идентификатор inline-сообщения.',
 'createForumTopic': 'Создаёт тему с названием длиной от 1 до 128 кодовых единиц UTF-16.',
 'editForumTopic': 'Редактирует тему. Пустое или отсутствующее имя сохраняет прежнее название.',
 'editMessageMedia': 'Заменяет медиа сообщения. Для inline-сообщения укажите его идентификатор и передайте ID файла или URL.',
 'editMessageText': 'Редактирует текст или форматированное содержимое. Укажите чат и сообщение либо идентификатор inline-сообщения.',
 'editEphemeralMessageText': 'Редактирует эфемерное сообщение. Укажите текст или форматированное содержимое.',
 'answerInlineQuery': 'Отвечает на inline-запрос списком до 50 результатов.',
 'copyMessages': 'Копирует от 1 до 100 сообщений. Передайте идентификаторы в строго возрастающем порядке.',
 'deleteMessages': 'Удаляет от 1 до 100 сообщений за один запрос.',
 'forwardMessages': 'Пересылает от 1 до 100 сообщений. Передайте идентификаторы в строго возрастающем порядке.',
 'sendMediaGroup': 'Отправляет альбом из 2–10 элементов. Для аудио и документов используются отдельные альбомы.',
 'setWebhook': 'Регистрирует webhook. Публичный API требует HTTPS и принимает от 1 до 100 соединений. Локальный сервер Bot API допускает HTTP и до 100 000 соединений.',
 'answerCallbackQuery': 'Подтверждает нажатие кнопки. Идентификатор запроса должен быть непустым, необязательный текст может занимать до 200 кодовых единиц UTF-16.',
 'getUpdates': 'Получает ожидающие обновления. Лимит составляет от 1 до 100, время ожидания задаётся неотрицательным числом секунд.',
 'getUserPersonalChatMessages': 'Получает последние сообщения из личного чата в профиле пользователя. Укажите лимит от 1 до 20.',
 'sendMessage': 'Отправляет текст в чат или в ответ на эфемерный callback. Telegram проверяет длину после разбора разметки.',
 'sendPhoto': 'Отправляет фотографию в чат или в ответ на эфемерный callback. Используйте ID файла, URL или multipart-загрузку.',
 'sendMessageDraft': 'Обновляет временный черновик в личном чате. Укажите ненулевой ID черновика. Пустой текст показывает индикатор ожидания.',
 'setMessageReaction': 'Ставит одну обычную или пользовательскую реакцию. Пустой список снимает реакцию.',
 'sendRichMessage': 'Отправляет форматированное содержимое в чат или в ответ на эфемерный callback. Выберите блоки, HTML или Markdown.',
}

def generate():
 schema=json.loads(SCHEMA.read_text());types=schema['types'];methods=schema['methods'];unions={};literals={};files={}
 layout=json.loads(LAYOUT.read_text())
 def rust(kind,boxed=False):
  if kind.startswith('Array of '): return 'Vec<'+rust(kind[9:])+'>'
  if kind in ['InputFile','InputFile or String']:return 'crate::api::InputFile'
  if kind=='Integer or String':return 'crate::api::ChatId'
  primitive={'String':'String','Integer':'i64','Float':'f64','Boolean':'bool','True':'True'}
  if kind in primitive:return primitive[kind]
  if kind in types:return ('Box<'+kind+'>' if boxed else kind)
  if ' or ' in kind or ', ' in kind:
   variants=re.split(r', | and | or ',kind);variants=[v for v in variants if v]
   if any(v not in types and v not in primitive for v in variants):raise ValueError(kind)
   name='Or'.join(variants);unions[name]=variants
   return 'Box<'+name+'>' if boxed else name
  raise ValueError('Unresolved type: '+kind)
 for name,entry in types.items():
  if name=='InputFile':continue
  body='// @generated by tools/generate_api.py; do not edit.\nuse super::*;\n'
  if entry.get('variants'):
   variants=entry['variants']
   if name=='MaybeInaccessibleMessage':variants.sort(key=lambda v:v!='InaccessibleMessage')
   # Untagged venue contains all required location fields; deserialize the more specific variant first.
   if name=='InputMessageContent':variants.sort(key=lambda v:v!='InputVenueMessageContent')
   for v in variants:rust(v)
   primitive='/// Обычный текст.\nPlain(String),\n/// Последовательность элементов форматированного текста.\nSequence(Vec<RichText>),\n' if name=='RichText' else ''
   body+=doc(f'Варианты объекта Telegram `{name}`. См. {api_link(name)}.{since()}')
   body+='#[derive(Debug, Clone, Serialize, Deserialize)]\n#[serde(untagged)]\npub enum '+name+' {\n'+primitive+''.join(doc(f'Данные варианта `{v}`.')+f'    {v}(Box<{v}>),\n' for v in variants)+'}\n'
   for v in variants:body+=f'impl From<{v}> for {name} {{ fn from(value: {v}) -> Self {{ Self::{v}(Box::new(value)) }} }}\n'
  else:
   defaultable=all(not f['required'] or f.get('literal') or f['type'] in ('String','Integer','Float','Boolean','True') or f['type'].startswith('Array of ') for f in entry['fields'])
   body+=doc(f'Объект Telegram `{name}`. См. {api_link(name)}.{since()}')
   body+='#[derive(Debug, Clone, '+('Default, ' if defaultable else '')+'Serialize, Deserialize)]\npub struct '+name+' {\n'
   for field in entry['fields']:
    kind=rust(field['type'],True);key=field['name']
    if name=='InaccessibleMessage' and key=='date':kind='Zero'
    if field.get('literal'):
     literal=field['literal'];ln=name+''.join(p.capitalize() for p in key.split('_'));literals[ln]=literal;kind=ln
    if not field['required']:kind='Option<'+kind+'>'
    body+=field_doc(field)+f'    #[serde(rename = "{key}"'+(', default, skip_serializing_if = "Option::is_none"' if not field['required'] else '')+')]\n'+f'    pub {fieldname(key)}: {kind},\n'
   body+=doc('Дополнительные поля Telegram, которые сохраняются при чтении и повторной записи объекта.')
   body+='#[serde(flatten)] pub extra: std::collections::BTreeMap<String,serde_json::Value>,\n'
   body+='}\n'
   required=[f for f in entry['fields'] if f['required'] and not f.get('literal') and not (name=='InaccessibleMessage' and f['name']=='date')]
   body+='impl '+name+' {\n'+function_doc(
    f'Создаёт объект `{name}` с обязательными полями.',
    [(fieldname(f['name']),argument_doc(f)) for f in required],
    'Новый объект. Необязательные поля остаются пустыми.')
   body+='pub fn new('+', '.join(fieldname(f['name'])+': '+rust(f['type']) for f in required)+')->Self { Self {'
   for f in entry['fields']:
    key=f['name'];n=fieldname(key)
    if not f['required']:value='None'
    elif f.get('literal') or (name=='InaccessibleMessage' and key=='date'):value='Default::default()'
    else:value='Box::new('+n+')' if rust(f['type'],True).startswith('Box<') else n
    body+=(n if n==value else n+':'+value)+','
   body+='extra:Default::default(), '
   body+='} }\n'
   for f in entry['fields']:
    if f.get('literal') or (name=='InaccessibleMessage' and f['name']=='date'):continue
    n=fieldname(f['name']);kind=rust(f['type']);value='Box::new(value.into())' if rust(f['type'],True).startswith('Box<') else 'value.into()'
    if not f['required']:value='Some('+value+')'
    body+=setter_doc(f)+f'pub fn {n}(mut self,value:impl Into<{kind}>)->Self {{self.{n}={value};self}}\n'
   body+='}\n' 
  if entry.get('variants'):
   primitive='Self::Plain(_)=>{}, Self::Sequence(values)=>{for value in values{value.collect_files(files);}},' if name=='RichText' else ''
   body+='impl crate::api::CollectFiles for '+name+' { fn collect_files(&self, files: &mut Vec<crate::api::InputFile>) { match self {'+primitive+''.join(f'Self::{v}(v) => v.collect_files(files),' for v in entry['variants'])+'} } }\n'
  else:
   body+='impl crate::api::CollectFiles for '+name+' { fn collect_files(&self, _files: &mut Vec<crate::api::InputFile>) {'+''.join(f'self.{fieldname(f["name"])}.collect_files(_files);' for f in entry['fields'])+'} }\n'
  if name=='Update':
   fields=[f for f in entry['fields'] if f['name']!='update_id']
   impl='impl Update {\n'+function_doc('Определяет вид события в обновлении.', [],
    'Распознанный тип события или `None`, если подходящий тип не найден.')
   impl+='pub fn event_type(&self)->Option<crate::event::EventType>{'
   for f in fields:impl+=f'if self.{f["name"]}.is_some(){{return Some(crate::event::EventType::{"".join(p.capitalize() for p in f["name"].split("_"))});}}'
   impl+='crate::event::EventType::all().iter().copied().find(|kind|self.extra.get(kind.field()).is_some_and(|value|!value.is_null()))}\n'
   impl+=function_doc('Декодирует обновление в пользовательский тип.', [],
    'Всё обновление, десериализованное в пользовательский тип `T`.')
   impl+='pub fn decode<T:serde::de::DeserializeOwned>(&self)->crate::Result<T>{crate::api::meta::decode_dto(self)}\n'
   impl+=function_doc('Декодирует данные события.', [], 'Данные текущего события в типе `T`.',
    'Возвращает ошибку, если событие отсутствует или его данные несовместимы с типом `T`.')
   impl+='pub fn event_data<T:serde::de::DeserializeOwned>(&self)->crate::Result<T>{'
   for f in fields:impl+=f'if let Some(value)=&self.{f["name"]}{{return crate::api::meta::decode_dto(value);}}'
   impl+='let kind=self.event_type().ok_or(crate::Error::MissingContext("event"))?;T::deserialize(self.extra.get(kind.field()).ok_or(crate::Error::MissingContext("event payload"))?).map_err(|e|crate::Error::Argument(e.to_string()))}\n'
   impl+=function_doc('Находит пользователя события.', [],
    'Ссылка на пользователя события или `None`, если пользователя определить нельзя.')
   impl+='pub fn event_user(&self)->Option<&User>{'
   for f in fields:
    properties=types.get(f['type'],{}).get('fields',[])
    user=next((p for key in ('from','user','sender_user') for p in properties if p['name']==key and p['type']=='User'),None)
    if user:
     access=f'event.{fieldname(user["name"])}.as_deref()' if not user['required'] else f'Some(event.{fieldname(user["name"])}.as_ref())'
     inner=f'if let Some(user)={access}{{return Some(user);}}' if not user['required'] else f'return {access};'
     impl+=f'if let Some(event)=&self.{f["name"]}{{{inner}}}'
   impl+='None}\n'+function_doc('Находит чат события.', [],
    'Ссылка на чат события или `None`, если Telegram не передал чат.')
   impl+='pub fn event_chat(&self)->Option<&Chat>{'
   for f in fields:
    properties=types.get(f['type'],{}).get('fields',[])
    chat=next((p for key in ('chat','voter_chat') for p in properties if p['name']==key and p['type']=='Chat'),None)
    if chat:
     access=f'event.{fieldname(chat["name"])}.as_deref()' if not chat['required'] else f'Some(event.{fieldname(chat["name"])}.as_ref())'
     inner=f'if let Some(chat)={access}{{return Some(chat);}}' if not chat['required'] else f'return {access};'
     impl+=f'if let Some(event)=&self.{f["name"]}{{{inner}}}'
   impl+='if let Some(query)=&self.callback_query{if let Some(message)=query.message.as_deref(){return Some(message.chat());}}None}}'
   body+=impl
  files['objects/'+snake(name)+'.rs']=body
 for name,entry in methods.items():
  result=entry['returns']
  if not result:raise ValueError('Unresolved response: '+name)
  response=rust(result);class_name=name[0].upper()+name[1:]
  body='// @generated by tools/generate_api.py; do not edit.\nuse super::*;\n'
  body+=doc(REQUEST_DOCS.get(name,f'Типизированный запрос к методу Telegram `{name}`.'))
  body+=doc(f'Тип ответа — `{result}`. См. {api_link(name)}.{since()}')
  derives='Clone, Default, Serialize' if name=='setWebhook' else 'Debug, Clone, Default, Serialize'
  body+=f'#[derive({derives})]\npub struct {class_name} {{\n'
  for field in entry['fields']:
   key=field['name'];kind=rust(field['type'],True)
   body+=field_doc(field, request=True)+f'    #[serde(rename = "{key}", skip_serializing_if = "Option::is_none")]\n    pub {fieldname(key)}: Option<{kind}>,\n'
  body+='}\n'
  if name=='setWebhook':
   body+='impl std::fmt::Debug for SetWebhook { fn fmt(&self, f: &mut std::fmt::Formatter<\'_>) -> std::fmt::Result { f.debug_struct("SetWebhook").finish_non_exhaustive() } }\n'
  body+='impl '+class_name+' {\n'
  required=[f for f in entry['fields'] if f['required']]
  target_note=' Перед выполнением укажите `chat_id` или параметры эфемерного callback.' if name in ('sendMessage','sendRichMessage','sendPhoto') else ''
  body+=function_doc(f'Создаёт запрос `{class_name}`.'+target_note,
   [(fieldname(f['name']),argument_doc(f)) for f in required],
   'Новый запрос. Необязательные поля можно задать методами построителя.')
  body+='    pub fn new('+', '.join(fieldname(f['name'])+': '+rust(f['type']) for f in required)+') -> Self {\n        Self {\n'
  for f in required:
   n=fieldname(f['name']);value='Box::new('+n+')' if rust(f['type'],True).startswith('Box<') else n
   body+=f'            {n}: Some({value}),\n'
  if len(required)<len(entry['fields']):body+='            ..Self::default()\n'
  body+='        }\n    }\n'
  for f in entry['fields']:
   n=fieldname(f['name']);kind=rust(f['type']);value='Box::new(value.into())' if rust(f['type'],True).startswith('Box<') else 'value.into()'
   body+=setter_doc(f)+f'    pub fn {n}(mut self, value: impl Into<{kind}>) -> Self {{ self.{n} = Some({value}); self }}\n'
  body+='}\nimpl crate::api::CollectFiles for '+class_name+' { fn collect_files(&self, _files: &mut Vec<crate::api::InputFile>) {'+''.join(f'self.{fieldname(f["name"])}.collect_files(_files);' for f in entry['fields'])+'} }\nimpl crate::api::TelegramMethod for '+class_name+' {\n    fn attachments(&self) -> Vec<crate::api::InputFile> { let mut files=Vec::new(); self.collect_files(&mut files); files }\n'+f'    type Response = {response};\n    const NAME: &\'static str = "{name}";\n    fn validate(&self) -> crate::api::Result<()> {{\n'
  fields={f['name']:f for f in entry['fields']}
  has_ephemeral_target='chat_id' in fields and 'ephemeral_message_parameters' in fields
  for f in required:
   if f['name']=='chat_id' and has_ephemeral_target:continue
   body+=f'        if self.{fieldname(f["name"])}.is_none() {{ return Err(crate::api::Error::Configuration("missing required field {f["name"]}".into())); }}\n'
  if has_ephemeral_target:
   empty='crate::api::validation::java_blank(name)' if name in ('sendMessage','sendRichMessage') else 'name.is_empty()'
   chat=f'self.chat_id.as_ref().filter(|id| !matches!(id, crate::api::ChatId::Username(name) if {empty}))'
   body+=f'crate::api::validation::ephemeral_chat({chat},self.ephemeral_message_parameters.as_deref())?;'
  for field in entry['fields']:
   key=fieldname(field['name'])
   if field['type'] in ('InputRichMessage','BotCommand'):
    body+=f'if let Some(value)=&self.{key}{{value.validate()?;}}'
   if field['type']=='Array of BotCommand':
    body+=f'if let Some(values)=&self.{key}{{if values.len()>100{{return Err(crate::api::Error::Configuration("at most 100 commands are allowed".into()));}}for value in values{{value.validate()?;}}}}'
  if name=='answerInlineQuery':
   body+='if self.inline_query_id.as_deref()==Some("") {return Err(crate::api::Error::Configuration("inline_query_id cannot be empty".into()));}'
   body+='if self.results.as_ref().is_some_and(|results|results.len()>50) {return Err(crate::api::Error::Configuration("inline query accepts at most 50 results".into()));}'
   body+='if self.next_offset.as_ref().is_some_and(|offset|offset.len()>64) {return Err(crate::api::Error::Configuration("next_offset cannot exceed 64 UTF-8 bytes".into()));}'
  if name=='setWebhook':
   body+='if let Some(url)=self.url.as_deref() {crate::api::validation::webhook_registration(url,self.secret_token.as_deref(),self.max_connections,true)?;}'
   body+='if let Some(certificate)=self.certificate.as_ref() {crate::api::validation::nonempty_file_reference(certificate,"certificate")?;}'
  if name=='answerCallbackQuery':
   body+='if self.callback_query_id.as_deref()==Some("") {return Err(crate::api::Error::Configuration("callback_query_id cannot be empty".into()));}'
   body+='crate::api::validation::text(self.text.as_deref(),0,200,"text")?;'
  elif 'text' in fields and name!='sendMessageDraft':
   if 'parse_mode' in fields:body+='crate::api::validation::formatted_text(self.text.as_deref(),self.parse_mode.as_deref(),1,4096,"text")?;'
   else:body+='crate::api::validation::text(self.text.as_deref(),1,4096,"text")?;'
  if name=='sendMessageDraft':
   body+='if self.draft_id == Some(0) {return Err(crate::api::Error::Configuration("draft_id must be nonzero".into()));}'
   body+='if self.parse_mode.as_deref().is_none_or(str::is_empty) && self.text.as_ref().is_some_and(|text|text.chars().take(4097).count()>4096) {return Err(crate::api::Error::Configuration("draft text cannot exceed 4096 characters".into()));}'
  if name=='setMessageReaction':
   body+='if let Some(reactions)=self.reaction.as_deref() {crate::api::validation::message_reactions(reactions)?;}'
  if name=='getUpdates':body+='crate::api::validation::polling(self.limit,self.timeout)?;'
  if name=='sendPoll':body+='crate::api::validation::poll(self)?;'
  if name in ('sendLocation','sendVenue','editMessageLiveLocation'):
   body+='crate::api::validation::coordinates(self.latitude,self.longitude)?;'
  if name in ('sendLocation','editMessageLiveLocation'):
   body+='crate::api::validation::live_location_parameters(self.horizontal_accuracy,self.heading,self.proximity_alert_radius)?;'
  if name=='sendLocation':
   body+='if let Some(period)=self.live_period {crate::api::validation::send_location_period(period,self.ephemeral_message_parameters.is_some())?;}'
  if name=='sendVenue':
   body+='if self.title.as_deref()==Some("") || self.address.as_deref()==Some("") {return Err(crate::api::Error::Configuration("venue title and address cannot be empty".into()));}'
  if name=='sendChatAction':
   body+='if self.action.as_deref()==Some("") {return Err(crate::api::Error::Configuration("chat action cannot be empty".into()));}'
  if name in ('sendPhoto','sendDocument','sendAudio','sendVideo'):
   media_key=snake(name)[len('send_'):]
   body+=f'if let Some(file)=self.{media_key}.as_ref() {{crate::api::validation::nonempty_file_reference(file,"{media_key}")?;}}'
  if name=='getUserPersonalChatMessages':
   body+='if self.limit.is_some_and(|limit| !(1..=20).contains(&limit)) {return Err(crate::api::Error::Configuration("limit must be 1 to 20".into()));}'
  if 'caption' in fields:
   if 'parse_mode' in fields:body+='crate::api::validation::formatted_text(self.caption.as_deref(),self.parse_mode.as_deref(),0,1024,"caption")?;'
   else:body+='crate::api::validation::text(self.caption.as_deref(),0,1024,"caption")?;'
  if 'html' in fields:body+='if let Some(html)=&self.html {crate::api::validation::WidgetLimits::html(html)?;}'
  for key in ('public_data','chat_data'):
   if key in fields:body+=f'crate::api::validation::WidgetLimits::utf8(self.{key}.as_deref(),0,1024,"{key}")?;'
  if name=='answerWidgetQuery':body+='crate::api::validation::WidgetLimits::utf8(self.data.as_deref(),0,1024,"data")?;'
  if name in MESSAGE_EDIT_TARGETS:
   body+='crate::api::validation::edit_target(self.chat_id.as_ref(),self.message_id,self.inline_message_id.as_deref())?;'
  elif all(k in fields for k in ('inline_message_id','chat_id','message_id')):
   body+='if self.inline_message_id.as_ref().is_none_or(|id|id.is_empty()) && (self.chat_id.is_none()||self.message_id.is_none()) {return Err(crate::api::Error::Configuration("provide inline_message_id or chat_id and message_id".into()));}'
  if name in ('editMessageText','editEphemeralMessageText'):
   body+='crate::api::validation::edit_content(self.text.as_deref(),self.rich_message.is_some())?;'
  if name in ('editMessageMedia','editEphemeralMessageMedia'):
   inline='self.inline_message_id.as_ref().is_some_and(|id|!id.is_empty())' if name=='editMessageMedia' else 'false'
   body+=f'if let Some(media)=self.media.as_deref() {{crate::api::validation::edited_media(media,{inline})?;}}'
  if name in ('createForumTopic','editForumTopic','editGeneralForumTopic'):
   minimum=0 if name=='editForumTopic' else 1
   body+=f'crate::api::validation::text(self.name.as_deref(),{minimum},128,"name")?;'
  if name=='createForumTopic':
   body+='if let Some(color)=self.icon_color {crate::api::validation::forum_icon_color(color)?;}'
  if name in ('answerPreCheckoutQuery','answerShippingQuery'):
   key='pre_checkout_query_id' if name=='answerPreCheckoutQuery' else 'shipping_query_id'
   body+=f'if self.{key}.as_ref().is_some_and(|id|id.trim().is_empty()){{return Err(crate::api::Error::Configuration("query id cannot be empty".into()));}}'
   body+='if self.ok==Some(false)&&self.error_message.as_ref().is_none_or(|text|text.trim().is_empty()){return Err(crate::api::Error::Configuration("rejection requires an error message".into()));}'
   if name=='answerShippingQuery':body+='if self.ok==Some(true)&&self.shipping_options.as_ref().is_none_or(|options|options.is_empty()){return Err(crate::api::Error::Configuration("approval requires shipping options".into()));}'
  if name in ('deleteMessage','deleteMessages','setMessageReaction','sendChatAction','pinChatMessage','unpinChatMessage','sendMediaGroup','createForumTopic','editForumTopic','editGeneralForumTopic'):
   body+='if matches!(self.chat_id.as_ref(),Some(crate::api::ChatId::Username(name)) if name.is_empty()) {return Err(crate::api::Error::Configuration("chat_id cannot be empty".into()));}'
  if name in ('copyMessages','deleteMessages','forwardMessages','deleteBusinessMessages'):
   ordered='true' if name in ('copyMessages','forwardMessages') else 'false'
   body+=f'if let Some(ids)=self.message_ids.as_deref() {{crate::api::validation::message_batch(ids,{ordered})?;}}'
  if name=='sendMediaGroup':
   body+='if let Some(items)=self.media.as_deref() {crate::api::validation::media_album(items)?;}'
  body+='        Ok(())\n    }\n}\n'
  files['methods/'+snake(class_name)+'.rs']=body
 support='// @generated by tools/generate_api.py; do not edit.\n//! Общие объединения типов и фиксированные значения JSON Telegram.\nuse crate::api::objects::*;\nuse serde::{Serialize, Deserialize};\n'
 for name,variants in unions.items():
  support+=doc('Принимает любой из перечисленных типов Telegram.')
  support+='#[derive(Debug, Clone, Serialize, Deserialize)]\n#[serde(untagged)]\npub enum '+name+' {\n'
  for v in variants:support+=doc(f'Значение типа `{v}`.')+f'    {v}('+rust(v,True)+'),\n'
  support+='}\n'
  support+='impl crate::api::CollectFiles for '+name+' { fn collect_files(&self, files: &mut Vec<crate::api::InputFile>) { match self {'+''.join(f'Self::{v}(v) => v.collect_files(files),' for v in variants)+'} } }\n'
  for v in variants:
   val='Box::new(value)' if rust(v,True).startswith('Box<') else 'value'
   support+=f'impl From<{rust(v)}> for {name} {{ fn from(value: {rust(v)}) -> Self {{ Self::{v}({val}) }} }}\n'
 for name,literal in literals.items():
  support+=f'impl crate::api::CollectFiles for {name} {{ fn collect_files(&self, _: &mut Vec<crate::api::InputFile>) {{}} }}\n'
  support+=doc(f'Признак варианта со значением `{literal}` в JSON.')
  support+=f'#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]\npub enum {name} {{\n'
  support+=doc(f'Фиксированное значение `{literal}`.')+f'#[default] #[serde(rename = {json.dumps(literal)})] Value }}\n'
 support+='''/// Целое значение `0` для недоступных сообщений.
#[derive(Debug, Clone, Copy, Default)]
pub struct Zero;
impl crate::api::CollectFiles for Zero { fn collect_files(&self, _: &mut Vec<crate::api::InputFile>) {} }
impl serde::Serialize for Zero { fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok,S::Error> { s.serialize_i64(0) } }
impl<'de> serde::Deserialize<'de> for Zero { fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self,D::Error> { if i64::deserialize(d)? == 0 { Ok(Zero) } else { Err(serde::de::Error::custom("expected zero")) } } }
impl crate::api::CollectFiles for True { fn collect_files(&self, _: &mut Vec<crate::api::InputFile>) {} }
/// Логическое значение `true`.
#[derive(Debug, Clone, Copy, Default)]
pub struct True;
impl serde::Serialize for True { fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok,S::Error> { s.serialize_bool(true) } }
impl<'de> serde::Deserialize<'de> for True { fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self,D::Error> { if bool::deserialize(d)? { Ok(True) } else { Err(serde::de::Error::custom("expected true")) } } }
'''
 files['meta/support.rs']=support
 # Arrange generated declarations in the same categories as Java Nyagram.
 grouped={}
 for group in ('objects','methods'):
  existing=[key for key in files if key.startswith(group+'/') and key.endswith('.rs')]
  dirs={}
  for key in existing:
   basename=Path(key).stem
   category=layout.get(group,{}).get(basename,'')
   target=group+'/'+(category+'/' if category else '')+basename+'.rs'
   dirs.setdefault(category,[]).append(basename)
   grouped[target]=files.pop(key)
  categories=sorted({name.split('/')[0] for name in dirs if name})
  head=['// @generated by tools/generate_api.py; do not edit.',module_doc(group,'').rstrip(),
        '#![cfg_attr(doc, deny(missing_docs))]','use crate::api::meta::support::*;']
  if group=='methods':head.append('use crate::api::objects::*;')
  else:
   head.insert(3,'#![allow(clippy::too_many_arguments, clippy::module_inception)]')
   head.append('pub use crate::api::meta::{ApiResponse,ChatAction,ChatId,ForumIconColor,InputFile};')
  head+=['use serde::Serialize;','use crate::api::CollectFiles;'] if group=='methods' else ['use serde::{Serialize, Deserialize};']
  for category in categories:head.extend([f'pub mod {category};',f'pub use {category}::*;'])
  for name in sorted(dirs.get('',[])):head.extend([f'mod {name};',f'pub use {name}::*;'])
  grouped[group+'/mod.rs']='\n'.join(head)+'\n'
  for category,names in dirs.items():
   if not category:continue
   parent=group+'/'+category
   if parent+'/mod.rs' not in grouped:grouped[parent+'/mod.rs']='// @generated by tools/generate_api.py; do not edit.\n'+module_doc(group,category)+'use super::*;\n'
   grouped[parent+'/mod.rs']+=''.join(f'mod {name};\npub use {name}::*;\n' for name in sorted(names))
   parts=category.split('/')
   for i in range(1,len(parts)):
    base=group+'/'+('/'.join(parts[:i]))+'/mod.rs'
    child=parts[i]
    if base not in grouped:grouped[base]='// @generated by tools/generate_api.py; do not edit.\n'+module_doc(group,'/'.join(parts[:i]))+'use super::*;\n'
    declaration=f'pub mod {child};\npub use {child}::*;\n'
    if declaration not in grouped[base]:grouped[base]+=declaration
 files.update(grouped)
 fields=schema['types']['Update']['fields']
 events=[(''.join(part.capitalize() for part in f['name'].split('_')),f['name']) for f in fields if f['name']!='update_id']
 event='// @generated by tools/generate_api.py; do not edit.\nuse serde::{Serialize,Deserialize};\n'
 event+=doc('Поддерживаемые типы событий в обновлениях Telegram.')
 event+='#[derive(Debug,Clone,Copy,Hash,PartialEq,Eq,Serialize,Deserialize)]\npub enum EventType {\n'
 event+=''.join(doc(f'Обновление с полем `{key}`.')+f'#[serde(rename="{key}")] {name},\n' for name,key in events)
 event+='}\nimpl EventType {\n'+function_doc('Определяет ключ события в объекте обновления.', [],
  'Имя поля JSON Telegram, соответствующее событию.')
 event+='pub const fn field(self)->&\'static str {match self {'+''.join(f'Self::{name}=>"{key}",' for name,key in events)+'}}\n'
 event+=function_doc('Перечисляет события в порядке схемы Bot API.', [],
  'Статический срез всех поддерживаемых типов событий.')
 event+='pub fn all()->&\'static [Self] {&['+''.join(f'Self::{name},' for name,key in events)+']} }'
 files={'src/api/'+name:contents for name,contents in files.items() if name != 'mod.rs'}
 files['src/event/event_type.rs']=event
 files.update({'reference/generated/'+name[len('src/api/'):]:contents for name,contents in list(files.items()) if name.startswith('src/api/')})
 for path,contents in list(files.items()):
  if not path.startswith('src/api/objects/') or not path.endswith('.rs'):continue
  existing=Path(path)
  if existing.exists():
   source=existing.read_text()
   if PARITY_START in source:
    block=source[source.index(PARITY_START):source.index(PARITY_END)+len(PARITY_END)]
    files[path]=contents+'\n'+block+'\n'
 return files
if __name__=='__main__':
 parser=argparse.ArgumentParser();parser.add_argument('--check',action='store_true');args=parser.parse_args();out=Path('.');files=generate()
 with tempfile.TemporaryDirectory() as temporary:
  stage=Path(temporary)
  for name,contents in files.items():
   p=stage/name;p.parent.mkdir(parents=True,exist_ok=True);p.write_text(contents)
  subprocess.run(['rustfmt','--edition','2021','--config','skip_children=true',*[str(stage/name) for name in files]],check=True,capture_output=True)
  managed_roots=(Path('src/api/methods'),Path('src/api/objects'),Path('reference/generated/methods'),Path('reference/generated/objects'))
  expected={Path(name) for name in files}
  for base in managed_roots:
   for old_file in base.rglob('*.rs'):
    if old_file in expected:continue
    if '// @generated by tools/generate_api.py' not in old_file.read_text()[:200]:
     raise SystemExit('unexpected handwritten file in generated tree: '+str(old_file))
    if args.check:raise SystemExit('obsolete generated module: '+str(old_file))
    old_file.unlink()
  for name in files:
   contents=(stage/name).read_text();p=out/name
   if args.check:
    if not p.exists() or p.read_text()!=contents:raise SystemExit('out of date: '+str(p))
   else:p.parent.mkdir(parents=True,exist_ok=True);p.write_text(contents)
 print(f'{len(files)} generated files')
