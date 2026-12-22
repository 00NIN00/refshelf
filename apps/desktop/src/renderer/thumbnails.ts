import {createContext,useContext,useEffect,useRef,useState} from 'react';
import {api,call,type Card} from './model';

export type ThumbnailSize=128|256|512;
/** 0=outside the prefetch band, 1=lookahead, 2=visible. */
export type ThumbnailDemand=0|1|2;
type Priority=1|2;
type Thumb={url:string;media_type:'image'};
type Cached={data:Thumb|null;owned:boolean;bytes:number;expires:number};
type Watch=(thumb:Thumb|null)=>void;
type Reply={asset:string;request:string;revision:number;size:ThumbnailSize;data:Thumb|null};
type Task={key:string;id:string;size:ThumbnailSize;watchers:Map<Watch,Priority>;request?:AbortController;url?:string;sent?:Priority;sequence:number};
const MAX_REQUESTS=3,MAX_CACHE=896,MAX_BYTES=32*1024*1024,MAX_THUMB=Math.ceil(1.1*1024*1024);
const isBrowserFixture=()=>window.location.protocol==='http:'&&['127.0.0.1','localhost'].includes(window.location.hostname);
export function thumbnailSize(width:number):ThumbnailSize {
 const pixels=width*Math.max(1,window.devicePixelRatio||1);
 return pixels<=128?128:pixels<=256?256:512;
}

async function thumbnailBytes(raw:string,signal:AbortSignal):Promise<Cached|null>{
 const url=new URL(raw,window.location.href);
 const issued=url.protocol==='rs-media:'&&url.host==='local'&&!url.username&&!url.password&&!url.search&&!url.hash&&
  /^\/thumb\/[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}$/iu.test(url.pathname);
 // Code in the portable app is served only by refshelf://. The separately hosted
 // local test fixture can stub a tiny image without the Windows protocol.
 if(isBrowserFixture()&&url.protocol==='data:'&&raw.startsWith('data:image/'))
  return {data:{url:raw,media_type:'image'},bytes:raw.length,owned:false,expires:Infinity};
 if(!issued&&!(isBrowserFixture()&&url.origin===window.location.origin&&url.pathname.startsWith('/thumb/')))return null;
 const response=await fetch(url,{signal,cache:'no-store',redirect:'error',credentials:'omit'});
 if(!response.ok||response.headers.get('Content-Type')!=='image/png'||!response.body){
  void response.body?.cancel().catch(()=>{});return null;
 }
 const advertised=Number(response.headers.get('Content-Length')??0);
 if(!Number.isSafeInteger(advertised)||advertised<0||advertised>MAX_THUMB){void response.body.cancel().catch(()=>{});return null}
 const reader=response.body.getReader(),chunks:BlobPart[]=[];
 let bytes=0;
 try{
  for(;;){
   const {done,value}=await reader.read();
   if(done)break;
   bytes+=value.byteLength;
   if(bytes>MAX_THUMB){void reader.cancel().catch(()=>{});return null}
   chunks.push(value);
  }
 }finally{reader.releaseLock()}
 if(!bytes||signal.aborted||advertised>0&&advertised!==bytes)return null;
 const data={url:URL.createObjectURL(new Blob(chunks,{type:'image/png'})),media_type:'image'} as const;
 return {data,owned:true,bytes,expires:Infinity};
}

/** Bounded compressed thumbnail cache and actual transfer queue, scoped to a single library. */
export class ThumbnailQueue {
 private active=0;
 private flushQueued=false;
 private revision=-1;
 private bytes=0;
 private readonly tasks=new Map<string,Task>();
 private readonly waiting=new Map<string,Task>();
 private readonly cache=new Map<string,Cached>();
 private closed=false;

 watch(revision:number,key:string,id:string,size:ThumbnailSize,priority:Priority,watcher:Watch){
  if(this.closed||revision<this.revision)return;
  this.advance(revision);
  const cached=this.cache.get(key);
  if(cached){
   if(cached.expires>Date.now()){this.cache.delete(key);this.cache.set(key,cached);watcher(cached.data);return}
   this.forget(key);
  }
  let task=this.tasks.get(key);
  if(!task){task={key,id,size,watchers:new Map(),sequence:0};this.tasks.set(key,task);this.waiting.set(key,task)}
  const work=task;
  work.watchers.set(watcher,priority);this.schedule();
  return {
   priority:(p:Priority)=>{if(this.tasks.get(key)===work&&work.watchers.get(watcher)!==p&&work.watchers.has(watcher)){work.watchers.set(watcher,p);this.schedule()}},
   dispose:()=>{
    work.watchers.delete(watcher);
    if(this.tasks.get(key)!==work)return;
    if(!work.watchers.size){this.tasks.delete(key);this.waiting.delete(key);this.cancel(work)}
    this.schedule();
   },
  };
 }

 private revoke(value:Cached){if(value.owned&&value.data)URL.revokeObjectURL(value.data.url)}
 forget(key:string){
  const value=this.cache.get(key);if(!value)return;
  this.cache.delete(key);this.bytes-=value.bytes;this.revoke(value);
 }
 private clear(){
  this.tasks.forEach(task=>this.cancel(task));this.waiting.clear();this.tasks.clear();
  this.cache.forEach(value=>this.revoke(value));this.cache.clear();this.bytes=0;
 }
 advance(revision:number){if(revision>this.revision){this.clear();this.revision=revision}}
 resume(){this.closed=false}
 close(){this.closed=true;this.clear()}

 private priority(work:Task):Priority {
  for(const p of work.watchers.values())if(p===2)return 2;
  return 1;
 }
 private sendDemand(work:Task,url:string,priority:ThumbnailDemand){
  // Only a token obtained for this specific item.thumbnail call is ever sent.
  api?.updateThumbnailDemand?.({url,priority,sequence:++work.sequence});
 }
 private cancel(work:Task){
  if(work.url){this.sendDemand(work,work.url,0);work.url=undefined}
  work.request?.abort();
 }
 private schedule(){
  if(this.flushQueued)return;
  this.flushQueued=true;
  // A scroll frame commits many subscriptions together. Use the final demand
  // snapshot, not an intermediate combination of old and new viewport cards.
  queueMicrotask(()=>{
   this.flushQueued=false;if(this.closed)return;
   for(const work of this.tasks.values()){
    const priority=this.priority(work);
    if(work.url&&work.sent!==priority){work.sent=priority;this.sendDemand(work,work.url,priority)}
   }
   this.pump();
  });
 }
 private pump(){
  while(!this.closed&&this.active<MAX_REQUESTS&&this.waiting.size){
   let visible:Task|undefined,ahead:Task|undefined;
   for(const work of this.waiting.values()){
    if(this.priority(work)===2){visible=work;break}
    ahead??=work;
   }
   // Only one speculative transfer in absence of visible work. Leave capacity
   // for the next viewport and don't flood the two native decoder slots.
   const work=visible??(!this.active?ahead:undefined);if(!work)return;
   this.waiting.delete(work.key);this.active++;
   const request=new AbortController();work.request=request;
   const priority=this.priority(work);work.sent=priority;
   void call<Thumb>('item.thumbnail',{id:work.id,size:work.size,priority})
    .then(grant=>{
     if(request.signal.aborted||this.closed||this.tasks.get(work.key)!==work){this.sendDemand(work,grant.url,0);return null}
     work.url=grant.url;
     const latest=this.priority(work);
     if(latest!==work.sent){work.sent=latest;this.sendDemand(work,grant.url,latest)}
     return thumbnailBytes(grant.url,request.signal);
    })
    .then(value=>this.finish(work,value),()=>this.finish(work,null));
  }
 }

 private finish(work:Task,value:Cached|null){
  this.active--;
  if(this.closed||this.tasks.get(work.key)!==work){if(value)this.revoke(value);this.schedule();return}
  // A failed/invalid response may not have reached the main protocol handler.
  if(!value&&work.url)this.sendDemand(work,work.url,0);
  this.tasks.delete(work.key);
  if(work.watchers.size){
   const entry=value??{data:null,bytes:0,owned:false,expires:Date.now()+5_000};
   this.cache.set(work.key,entry);this.bytes+=entry.bytes;
   while(this.cache.size>MAX_CACHE||this.bytes>MAX_BYTES)this.forget(this.cache.keys().next().value!);
   work.watchers.forEach((_,watcher)=>watcher(entry.data));
  }else if(value)this.revoke(value);
  this.schedule();
 }
}
export const ThumbnailContext=createContext<ThumbnailQueue|null>(null);

const measured=new Map<Element,(near:boolean)=>void>();
let observer:IntersectionObserver|undefined;
function observe(element:Element,watch:(near:boolean)=>void){
 if(typeof IntersectionObserver==='undefined'){watch(true);return ()=>{}}
 observer??=new IntersectionObserver(entries=>{
  for(const entry of entries)measured.get(entry.target)?.(entry.isIntersecting);
 },{rootMargin:'200px'});
 measured.set(element,watch);observer.observe(element);
 return ()=>{measured.delete(element);observer!.unobserve(element)};
}

export function useThumbnail(item:Card|undefined,revision:number,size:ThumbnailSize,demand?:ThumbnailDemand) {
 const queue=useContext(ThumbnailContext),marker=useRef<HTMLSpanElement>(null),painted=useRef<Reply|null>(null);
 const subscription=useRef<ReturnType<ThumbnailQueue['watch']>>(undefined);
 const [near,setNear]=useState(false),[reply,setReply]=useState<Reply|null>(null),[retry,retryOnce]=useState(0);
 const priority=demand??(near?2:0),requested=priority>0;
 const available=item?.state==='available'?item:undefined,id=available?.id;
 const stable=!!available?.fingerprint;
 // Asset identity never leaves the renderer. Same-ID replacement must not reuse bytes.
 const asset=available?JSON.stringify([id,available.fingerprint??null,available.media_type,available.byte_size,available.own_path??available.external_path??null]):'';
 const key=asset?JSON.stringify([revision,asset,size]):'';
 const latestPriority=useRef(priority);
 latestPriority.current=priority;
 useEffect(()=>{
  if(!id||demand!==undefined)return;
  const parent=marker.current?.parentElement;
  return parent?observe(parent,setNear):undefined;
 },[!!id,demand===undefined]);
 useEffect(()=>{
  if(!requested||!id){painted.current=null;setReply(null);return}
  // A mounted element may retain already-painted pixels through metadata-only
  // revisions. Any newly mounted image needs current approved bytes.
  if(stable&&painted.current?.asset===asset&&painted.current.size===size)return;
  painted.current=null;
  subscription.current=queue?.watch(revision,key,id,size,latestPriority.current===1?1:2,data=>setReply({asset,request:key,revision,size,data}));
  return ()=>{subscription.current?.dispose();subscription.current=undefined};
 },[queue,key,id,requested,asset,size,stable,revision,retry]);
 useEffect(()=>{if(priority)subscription.current?.priority(priority)},[priority]);
 // Keep the existing img mounted while the current revision is revalidated.
 // An unknown fingerprint still requests fresh bytes; its result (even null)
 // replaces this display-only fallback. No retired URL returns from the cache.
 const data=requested&&asset&&reply?.asset===asset&&reply.size===size?reply.data:null;
 return {marker,data,pending:requested&&!!id&&(!reply||reply.asset!==asset||reply.revision!==revision&&!data),
  loaded:(url:string)=>{if(data?.url===url&&reply)painted.current=reply;},
  failed:(url:string)=>{
   if(data?.url!==url||!reply)return;
   if(painted.current===reply)painted.current=null;
   queue?.forget(reply.request);
   setReply(old=>old===reply?null:old);
   if(reply.request!==key)retryOnce(n=>n+1);
  },
 };
}
