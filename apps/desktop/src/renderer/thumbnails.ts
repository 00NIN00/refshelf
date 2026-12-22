import {createContext,useContext,useEffect,useRef,useState} from 'react';
import {call,type Card} from './model';

export type ThumbnailSize=128|256|512;
type Thumb={url:string;media_type:'image'};
type Watch=(thumb:Thumb|null)=>void;
type Reply={asset:string;request:string;size:ThumbnailSize;data:Thumb|null};
type Task={key:string;id:string;size:ThumbnailSize;watchers:Set<Watch>};
const MAX_REQUESTS=4,MAX_CACHE=192;
export function thumbnailSize(width:number):ThumbnailSize {
 const pixels=width*Math.max(1,window.devicePixelRatio||1);
 return pixels<=128?128:pixels<=256?256:512;
}

/** One bounded request queue per connected library. The main process separately bounds actual decodes. */
export class ThumbnailQueue {
 private active=0;
 private readonly tasks=new Map<string,Task>();
 private readonly waiting=new Map<string,Task>();
 private readonly cache=new Map<string,{value:Thumb|null;expires:number}>();
 private closed=false;

 watch(key:string,id:string,size:ThumbnailSize,watcher:Watch){
  if(this.closed)return ()=>{};
  const cached=this.cache.get(key);
  if(cached){
   this.cache.delete(key);
   if(cached.expires>Date.now()){this.cache.set(key,cached);watcher(cached.value);return ()=>{}}
  }
  let task=this.tasks.get(key);
  if(!task){task={key,id,size,watchers:new Set()};this.tasks.set(key,task);this.waiting.set(key,task)}
  task.watchers.add(watcher);this.pump();
  return ()=>{
   task.watchers.delete(watcher);
   if(!task.watchers.size&&this.waiting.delete(key))this.tasks.delete(key);
  };
 }

 forget(key:string){this.cache.delete(key)}
 resume(){this.closed=false}

 close(){
  this.closed=true;
  this.waiting.clear();this.tasks.clear();this.cache.clear();
 }

 private pump(){
  while(!this.closed&&this.active<MAX_REQUESTS&&this.waiting.size){
   const work=this.waiting.values().next().value!;
   this.waiting.delete(work.key);this.active++;
   void call<Thumb>('item.thumbnail',{id:work.id,size:work.size}).then(value=>this.finish(work,value),()=>this.finish(work,null));
  }
 }

 private finish(work:Task,value:Thumb|null){
  this.active--;
  if(this.closed||this.tasks.get(work.key)!==work){this.pump();return}
  this.tasks.delete(work.key);
  if(work.watchers.size){
   this.cache.set(work.key,{value,expires:value?Infinity:Date.now()+5_000});
   while(this.cache.size>MAX_CACHE)this.cache.delete(this.cache.keys().next().value!);
   work.watchers.forEach(watcher=>watcher(value));
  }
  this.pump();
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

export function useThumbnail(item:Card|undefined,revision:number,size:ThumbnailSize) {
 const queue=useContext(ThumbnailContext),marker=useRef<HTMLSpanElement>(null),painted=useRef<Reply|null>(null);
 const [near,setNear]=useState(false),[reply,setReply]=useState<Reply|null>(null),[retry,retryOnce]=useState(0);
 const available=item?.state==='available'?item:undefined,id=available?.id;
 const stable=!!available?.fingerprint;
 // This key remains in the renderer; no path or fingerprint is sent to the bridge.
 const asset=available?JSON.stringify([id,available.fingerprint??null,available.media_type,available.byte_size,available.own_path??available.external_path??null]):'';
 const key=asset?JSON.stringify([revision,asset,size]):'';
 useEffect(()=>{
  if(!id)return;
  const parent=marker.current?.parentElement;
  return parent?observe(parent,setNear):undefined;
 },[!!id]);
 useEffect(()=>{
  if(!near||!id){painted.current=null;setReply(null);return}
  // Already decoded pixels are safe to keep displaying. New GETs still require a
  // current opaque grant, and a changed/unknown source follows normal revalidation.
  if(stable&&painted.current?.asset===asset&&painted.current.size===size)return;
  painted.current=null;
  if(queue)return queue.watch(key,id,size,data=>setReply({asset,request:key,size,data}));
 },[queue,key,id,near,asset,size,stable,retry]);
 const data=near&&asset&&reply?.asset===asset?reply.data:null;
 return {marker,data,
  loaded:(url:string)=>{if(data?.url===url&&reply)painted.current=reply;},
  failed:(url:string)=>{
   if(data?.url!==url||!reply)return;
   if(painted.current===reply)painted.current=null;
   queue?.forget(reply.request);
   setReply(old=>old===reply?null:old);
   // A retained grant may have been revoked since painting. Recover with the
   // current revision once, not an automatic loop for a broken source.
   if(reply.request!==key)retryOnce(n=>n+1);
  },
 };
}
