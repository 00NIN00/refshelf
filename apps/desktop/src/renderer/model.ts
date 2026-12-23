import {useEffect,useState} from 'react';
export type Tag = {id:string;name:string};
export type Smart = Tag & {query:Query};
export type Query = {version:1;text:string;include:string[];exclude:string[];match:'AND'|'OR';tag_logic?:'signed'|'global_exclude';types:string[];favorite:boolean;untagged:boolean;collection:string|null};
export type Card = {id:string;name:string;note:string;favorite:boolean;media_type:string|null;byte_size:number|null;state:string;own_path?:string|null;external_path?:string|null;fingerprint?:string|null;tags:string[];collections:string[]};
export type Page = {limit:number;cursor:unknown};
export type Search = {items:Card[];total:number;next_page:Page|null;previous_page?:Page|null;catalog_revision:number};
export type Lib = {id:string;catalog_revision:number;root?:string};
export type LibraryMode = 'open'|'new'|'reopen';
export type ConnectionProblem = {code:string;message:string};
export function connectionProblem(value:unknown):ConnectionProblem {
 const message=value&&typeof value==='object'&&'message' in value&&typeof value.message==='string'?value.message:String(value);
 const match=/^([a-z][a-z0-9_]*): ([\s\S]*)$/.exec(message);
 return match?{code:match[1],message:match[2]}:{code:'unknown',message};
}
const problemText:Record<string,string>={
 dependency_conflict:'Связанные правила коллекций изменились или требуют подтверждения. Ничего не удалено. Закройте окно и повторите действие.',
 recovery_required:'Предыдущее изменение прервалось. Закройте другие окна RefShelf для этой библиотеки и снова откройте её. Если сообщение повторится, восстановите библиотеку в отдельную папку командой refshelf library recover.',
 integrity_failed:'Проверка целостности каталога не прошла. Не изменяйте исходную папку; восстановите каталог из резервной копии в отдельную папку.',
 invalid_catalog:'Каталог не распознан или повреждён. Проверьте, что выбрана папка библиотеки RefShelf. Если папка верна, не изменяйте её и восстановите каталог в отдельную папку.',
 library_not_found: 'Библиотека не найдена. Проверьте, что диск подключён, или выберите её папку заново.',
 library_changed:'На прежнем месте теперь другая библиотека. Чтобы открыть её, выберите папку вручную.',
 newer_schema:'Эта библиотека создана более новой версией RefShelf. Откройте её в новой версии приложения.',
 busy:'Библиотека занята другой операцией. Дождитесь её завершения и повторите действие вручную.',
 core_disconnected:'Связь с библиотекой потеряна. Откройте её заново и проверьте, какие изменения успели сохраниться.',
 core_timeout:'Библиотека не ответила вовремя. Откройте её заново и проверьте, какие изменения успели сохраниться.',
 core_protocol:'Ответ библиотеки не удалось прочитать. Откройте её заново; если ошибка повторится, проверьте установку приложения.',
};
export const describeProblem=(problem:ConnectionProblem)=>Object.hasOwn(problemText,problem.code)?problemText[problem.code]:problem.message;
export const endsConnection=(code:string)=>['core_disconnected','core_timeout','core_protocol','recovery_required','integrity_failed','invalid_catalog','newer_schema'].includes(code);
export type Pick = {handle:string;name:string;previewUrl:string|null;media_type:string|null;origin?:'file'|'virtual'|'pixels'};
export type ExchangeFailure={id?:string;name?:string;code:string;message:string};
export type StagedExchange={picks:Pick[];failed:ExchangeFailure[];warning?:string};
export type CopyExchange={copied:unknown[];failed:ExchangeFailure[]};
export type PreparedDrag={token:string|null;failed:ExchangeFailure[];busy?:boolean};
export type StartedDrag={started:boolean;failed:ExchangeFailure[];cancelled?:boolean};
export type Sort = 'newest'|'oldest'|'name'|'name-desc'|'size'|'type';
export type SelectionCard=PickFields;
type PickFields={id:string;tags:string[];collections:string[]};
export type SelectionPage={items:SelectionCard[];total:number;next_page:Page|null;previous_page?:Page|null;catalog_revision:number};
export type CatalogNotice={id:string;card_id:string|null;kind:string;path:string;unread:boolean;created_at:string};
export type Patch = {add_tags?:string[];remove_tags?:string[];add_collections?:string[];remove_collections?:string[]};
export type ImportProgress={
 phase:'starting'|'hashing'|'copying'|'verifying'|'validating'|'saving'|'finished';
 file_index:number;total_files:number;completed_files:number;
 bytes_done?:number;bytes_total?:number;
};
export type ConnectedSource={
 id:string;path:string;enabled:boolean;generation:number;
 availability:'online'|'root_offline'|'permission_denied'|'unverified';
};
export type SourceProgress={
 phase:'discovering'|'indexing';attempted:number;
 source_count?:number;source_index?:number;source_attempted?:number;source_total?:number;
};
export type SourceScanIssue={source_id:string;path:string;code:string;message:string};
export type SourceScanReport={scanned:number;added:number;updated:number;failures:SourceScanIssue[];warnings:SourceScanIssue[]};
type RefShelf = {
 platform?:'win32'|'linux'|string;
 updateThumbnailDemand?(input:{url:string;priority:0|1|2;sequence:number}):void;
 listSources():Promise<ConnectedSource[]>;
 connectSource():Promise<ConnectedSource|null>;
 scanSources(input?:{id?:string}):Promise<SourceScanReport>;
 disconnectSource(input:{id:string}):Promise<{cancelled:boolean}>;
 onSourceProgress(cb:(progress:SourceProgress)=>void):()=>void;
 onImportProgress(cb:(progress:ImportProgress)=>void):()=>void;
  request<T=unknown>(method:string,params?:Record<string,unknown>):Promise<T>;
  pickLibrary(input:{mode:LibraryMode}):Promise<Lib|null>;
  restoreLastLibrary():Promise<Lib|null>;
  leaveLibrary():Promise<{canReturn:boolean}>;
  onConnectionLost(cb:(problem:ConnectionProblem)=>void):()=>void;
  openOriginal(input:{id:string;action:'reveal'|'default'|'custom'}):Promise<{cancelled:boolean}>;
  pickImportFiles():Promise<Pick[]>;
  releaseImportFiles(handles:string[]):Promise<void>;
  stageDroppedFiles(files:File[]):Promise<StagedExchange>;
  pasteMedia():Promise<StagedExchange>;
  copyMedia(input:{ids:string[];mode:'files'|'active-pixels'}):Promise<CopyExchange>;
  prepareMediaDrag(input:{ids:string[]}):Promise<PreparedDrag>;
  startMediaDrag(input:{token:string}):Promise<StartedDrag>;
  onCatalogChanged(cb:(event:{catalog_revision:number})=>void):()=>void;
};
declare global { interface Window { refshelf?:RefShelf } }
export const api=window.refshelf;
export function call<T>(method:string,params:Record<string,unknown> = {}){
 if(!api)return Promise.reject(new Error('Мост RefShelf недоступен. Запустите настольное приложение.'));
 return api.request<T>(method,params);
}
export const emptyQuery:Query={version:1,text:'',include:[],exclude:[],match:'AND',tag_logic:'signed',types:[],favorite:false,untagged:false,collection:null};
export const domainKind=(v:string|null)=>v==='mp4'||v==='webm'||v==='video'?'video':v==='gif'?'gif':v===null?null:'image';
export const formatKind=(v:string|null)=>domainKind(v)==='video'?'Видео':domainKind(v)==='gif'?'GIF':domainKind(v)==='image'?'Изображение':'Файл';
export function size(bytes:number|null){if(bytes===null)return '';if(bytes<1024)return bytes+' Б'; if(bytes<1024**2)return (bytes/1024).toFixed(1)+' КБ';return (bytes/(1024**2)).toFixed(1)+' МБ'}
export function usePreview(item:Card|undefined,revision:number) {
 const [reply,setReply]=useState<{id:string;data:{url:string;media_type:string}|null}|null>(null);
 const id=item?.state==='available'?item.id:undefined;
 useEffect(()=>{
  if(!id)return;
  let done=false;
  call<{url:string;media_type:string}>('item.preview',{id}).then(data=>{if(!done)setReply({id,data})},()=>{if(!done)setReply({id,data:null})});
  return()=>{done=true};
 },[id,revision]);
 return id&&reply?.id===id?reply.data:null;
}
