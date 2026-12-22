import {useEffect,useState} from 'react';
export type Tag = {id:string;name:string};
export type Smart = Tag & {query:Query};
export type Query = {version:1;text:string;include:string[];exclude:string[];match:'AND'|'OR';tag_logic?:'signed'|'global_exclude';types:string[];favorite:boolean;untagged:boolean;collection:string|null};
export type Card = {id:string;name:string;note:string;favorite:boolean;media_type:string|null;byte_size:number|null;state:string;own_path?:string|null;external_path?:string|null;tags:string[];collections:string[]};
export type Page = {limit:number;cursor:unknown};
export type Search = {items:Card[];total:number;next_page:Page|null;catalog_revision:number};
export type Lib = {id:string;catalog_revision:number;root?:string};
export type Pick = {handle:string;name:string;previewUrl:string|null;media_type:string|null;origin?:'file'|'virtual'|'pixels'};
export type ExchangeFailure={id?:string;name?:string;code:string;message:string};
export type StagedExchange={picks:Pick[];failed:ExchangeFailure[];warning?:string};
export type CopyExchange={copied:unknown[];failed:ExchangeFailure[]};
export type PreparedDrag={token:string|null;failed:ExchangeFailure[];busy?:boolean};
export type StartedDrag={started:boolean;failed:ExchangeFailure[];cancelled?:boolean};
export type Sort = 'newest'|'oldest'|'name'|'name-desc'|'size'|'type';
export type SelectionCard=PickFields;
type PickFields={id:string;tags:string[];collections:string[]};
export type SelectionPage={items:SelectionCard[];total:number;next_page:Page|null;catalog_revision:number};
export type CatalogNotice={id:string;card_id:string|null;kind:string;path:string;unread:boolean;created_at:string};
export type Patch = {add_tags?:string[];remove_tags?:string[];add_collections?:string[];remove_collections?:string[]};
type RefShelf = {
  request<T=unknown>(method:string,params?:Record<string,unknown>):Promise<T>;
  pickLibrary(input:{mode:'open'|'new'}):Promise<Lib|null>;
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
 const [data,setData]=useState<{url:string;media_type:string}|null>(null);
 useEffect(()=>{
  let done=false;setData(null);
  if(item?.state==='available')call<{url:string;media_type:string}>('item.preview',{id:item.id}).then(p=>{if(!done)setData(p)}).catch(()=>{});
  return()=>{done=true};
 },[item?.id,item?.state,revision]);
 return data;
}
