'use strict';
const {randomUUID}=require('node:crypto');
const {spawn}=require('node:child_process');
const path=require('node:path');
const fs=require('node:fs/promises');
const {previewMime,record}=require('./policy.cjs');

const SIZES=new Set([128,256,512]);
const THUMB_URL=/^rs-media:\/\/local\/thumb\/([\da-f]{8}-(?:[\da-f]{4}-){3}[\da-f]{12})$/u;
const PNG_SIGNATURE=Buffer.from('89504e470d0a1a0a','hex');
const MAX_PNG=Math.ceil(1.1*1024*1024);

function validPng(b,size){
 if(!Buffer.isBuffer(b)||b.length<33||b.length>MAX_PNG||
    !b.subarray(0,8).equals(PNG_SIGNATURE)||b.readUInt32BE(8)!==13||b.toString('ascii',12,16)!=='IHDR')return false;
 const width=b.readUInt32BE(16),height=b.readUInt32BE(20);
 return width>0&&height>0&&width<=size&&height<=size;
}
function statKey(stat){
 if(!stat.isFile()||stat.isSymbolicLink()||stat.size<1n)return null;
 return [stat.dev,stat.ino,stat.size,stat.mtimeNs,stat.ctimeNs].join(':');
}
async function approvedSource({client,id},signal){
 const {path:file,media_type,format}=await client.request('item.preview',{id});
 if(signal.aborted||typeof file!=='string'||!path.isAbsolute(file)||!['image','gif','video'].includes(media_type))return null;
 const version=statKey(await fs.lstat(file,{bigint:true}));
 if(!version||signal.aborted)return null;
 const handle=await fs.open(file,'r');
 try{
  if(version!==statKey(await handle.stat({bigint:true})))return null;
  const header=Buffer.alloc(16),{bytesRead}=await handle.read(header,0,header.length,0);
  if(!previewMime(file,header.subarray(0,bytesRead),format))return null;
 }finally{await handle.close();}
 return {path:file,version,unchanged:async()=>version===statKey(await fs.lstat(file,{bigint:true}))};
}
const MAX_WORKER_INPUT=64*1024;
class ThumbnailWorkerPool {
 constructor(exe,{spawnWorker=spawn,timeout=8000,idle=30000,recycle=128}={}){
  Object.assign(this,{exe,spawnWorker,timeout,idle,recycle});
  this.slots=Array.from({length:2},()=>({busy:false,state:null}));
 }
 stop(state){
  if(!state||state.stopping)return;
  state.stopping=true;clearTimeout(state.idle);
  try{state.child.kill();}catch{}
 }
 reset(){for(const slot of this.slots)this.stop(slot.state);}
 start(slot){
  const child=this.spawnWorker(this.exe,['exchange-native','thumbnail-worker'],{shell:false,windowsHide:true,stdio:['pipe','pipe','ignore']});
  let closed;
  const state={child,completed:0,stopping:false,job:null,idle:null,closed:new Promise(resolve=>{closed=resolve;})};
  slot.state=state;
  child.stdout.on('data',data=>{
   const job=state.job;
   if(state.stopping)return;
   if(!job){this.stop(state);return;}
   if(job.offset<4){
    const read=Math.min(4-job.offset,data.length);
    data.copy(job.header,job.offset,0,read);job.offset+=read;data=data.subarray(read);
    if(job.offset<4)return;
    job.size=job.header.readUInt32BE();
    if(job.size>MAX_PNG){this.stop(state);return;}
   }
   job.received+=data.length;
   if(job.received>job.size){this.stop(state);return;}
   if(data.length)job.chunks.push(data);
   if(job.received===job.size){
    const value=job.size?Buffer.concat(job.chunks,job.size):null;
    state.completed++;
    this.finish(state,value);
    if(state.completed>=this.recycle)this.stop(state);
    else {state.idle=setTimeout(()=>this.stop(state),this.idle);state.idle.unref();}
   }
  });
  const errored=()=>this.stop(state);
  child.on('error',errored);child.stdin.on('error',errored);child.stdout.on('error',errored);
  child.on('close',()=>{
   clearTimeout(state.idle);this.finish(state,null);
   if(slot.state===state)slot.state=null;
   closed();
  });
  return state;
 }
 finish(state,value){
  const job=state.job;if(!job)return;
  state.job=null;clearTimeout(job.timer);job.signal.removeEventListener('abort',job.abort);job.resolve(value);
 }
 async decode(file,size,signal){
  if(signal.aborted||typeof file!=='string'||!path.isAbsolute(file)||!SIZES.has(size))return null;
  const frame=JSON.stringify({path:file,size})+'\n';
  if(Buffer.byteLength(frame)>MAX_WORKER_INPUT)return null;
  const slot=this.slots.find(item=>!item.busy);
  if(!slot)return null;
  slot.busy=true;
  try{
   if(slot.state?.stopping)await slot.state.closed;
   if(signal.aborted)return null;
   const state=slot.state??this.start(slot);
   clearTimeout(state.idle);
   return await new Promise(resolve=>{
    const abort=()=>this.stop(state);
    const timer=setTimeout(abort,this.timeout);timer.unref();
    state.job={resolve,signal,abort,timer,header:Buffer.alloc(4),offset:0,size:0,received:0,chunks:[]};
    signal.addEventListener('abort',abort,{once:true});
    try{state.child.stdin.write(frame,error=>{if(error)this.stop(state);});}catch{this.stop(state);}
   });
  }catch{return null;}
  finally{slot.busy=false;}
 }
}

class Thumbnails {
 constructor({current,read=approvedSource,decode,concurrency=2,maxQueued=64,maxEntries=256,maxBytes=24*1024*1024,maxGrants=2048}){
  Object.assign(this,{current,read,decode,concurrency,maxQueued,maxEntries,maxBytes,maxGrants});
  this.grants=new Map();this.byItem=new Map();this.jobs=new Map();this.waiting=[];
  this.cache=new Map();this.bytes=0;this.running=0;
 }
 grant(client,input){
  if(!record(input)||Object.keys(input).some(k=>k!=='id'&&k!=='size'&&k!=='priority')||
     typeof input.id!=='string'||!input.id||input.id.length>128||!SIZES.has(input.size)||!this.current(client)||
     Object.hasOwn(input,'priority')&&input.priority!==1&&input.priority!==2)
   throw Error('Invalid thumbnail request');
  const {id,size,priority}=input,key=priority===undefined?JSON.stringify([id,size]):null;
  let value=key===null?null:this.byItem.get(key);
  if(value?.client!==client){
   if(value)this.revoke(value);
   value={key,client,id,size,token:randomUUID(),priority:priority??2,sequence:0,managed:key===null};
   if(key!==null)this.byItem.set(key,value);
  }
  this.grants.delete(value.token);this.grants.set(value.token,value);
  while(this.grants.size>this.maxGrants)this.revoke(this.grants.values().next().value);
  return {url:'rs-media://local/thumb/'+value.token,media_type:'image'};
 }
 live(value){return this.grants.get(value.token)===value&&this.current(value.client);}
 has(token){const value=this.grants.get(token);return !!value&&this.live(value);}
 updateDemand(client,input){
  if(!record(input)||Object.keys(input).length!==3||
     Object.keys(input).some(k=>k!=='url'&&k!=='priority'&&k!=='sequence')||
     typeof input.url!=='string'||input.url.length>80||
     (input.priority!==0&&input.priority!==1&&input.priority!==2)||
     !Number.isSafeInteger(input.sequence)||input.sequence<=0)return false;
  const token=THUMB_URL.exec(input.url)?.[1],value=token&&this.grants.get(token);
  if(!value?.managed||value.client!==client||!this.live(value)||value.sequence>=input.sequence)return false;
  value.sequence=input.sequence;
  if(input.priority===0)this.revoke(value,true);
  else {value.priority=input.priority;this.pump();}
  return true;
 }
 managed(token){return this.grants.get(token)?.managed===true;}
 retire(token){
  const value=this.grants.get(token);
  if(value?.managed)this.revoke(value,true);
 }
 revoke(value,soft=false){
  this.grants.delete(value.token);
  if(this.byItem.get(value.key)===value)this.byItem.delete(value.key);
  const job=this.jobs.get(value.token);
  if(job){
   if(!soft)job.controller.abort();
   for(const finish of job.waiters)finish(null);
  }
 }
 invalidate(){for(const value of this.grants.values())this.revoke(value);}
 reset(){this.invalidate();this.cache.clear();this.bytes=0;}
 get(token,signal){
  const value=this.grants.get(token);
  if(!value||!this.live(value)||signal?.aborted)return Promise.resolve(null);
  let job=this.jobs.get(token);
  if(!job||job.done||job.controller.signal.aborted){
   if(this.waiting.length>=this.maxQueued)return Promise.resolve(null);
   job={value,controller:new AbortController(),waiters:new Set(),started:false};
   this.jobs.set(token,job);this.waiting.push(job);
  }
  return new Promise(resolve=>{
   const abort=()=>finish(null);
   const finish=buffer=>{
    if(!job.waiters.delete(finish))return;
    signal?.removeEventListener('abort',abort);resolve(buffer);
    if(!job.waiters.size)this.abandon(job);
   };
   job.waiters.add(finish);signal?.addEventListener('abort',abort,{once:true});
   this.pump();
  });
 }
 abandon(job){
  if(!job.started){
   const index=this.waiting.indexOf(job);if(index>=0)this.waiting.splice(index,1);
   if(this.jobs.get(job.value.token)===job)this.jobs.delete(job.value.token);
  }
  // Scrolled-past managed work can finish its current tiny decode, without
  // recycling an isolated worker or ever delivering an obsolete response.
  if(!job.done&&(!job.started||!job.value.managed))job.controller.abort();
 }
 pump(){
  while(this.running<this.concurrency&&this.waiting.length){
   const visible=this.waiting.findIndex(candidate=>candidate.value.priority===2);
   const [job]=this.waiting.splice(Math.max(0,visible),1);
   if(!job.waiters.size||job.controller.signal.aborted)continue;
   job.started=true;this.running++;
   void this.run(job).catch(()=>null).then(buffer=>{
    job.done=true;
    for(const finish of job.waiters)finish(buffer);
   }).finally(()=>{
    if(this.jobs.get(job.value.token)===job)this.jobs.delete(job.value.token);
    this.running--;this.pump();
   });
  }
 }
 async run({value,controller:{signal}}){
  const usable=()=>!signal.aborted&&this.live(value);
  if(!usable())return null;
  const source=await this.read(value,signal);
  if(!source||!usable())return null;
  const key=JSON.stringify([source.path,source.version,value.size]);
  const hit=this.cache.get(key);
  if(hit){
   if(!await source.unchanged()||!usable())return null;
   // Re-check the entry after yielding: a different job may have evicted it.
   if(this.cache.get(key)===hit){this.cache.delete(key);this.cache.set(key,hit);}
   return hit;
  }
  const bytes=await this.decode(source.path,value.size,signal);
  if(!usable()||!validPng(bytes,value.size)||!await source.unchanged()||!usable())return null;
  if(bytes.length<=this.maxBytes){
   const old=this.cache.get(key);if(old)this.bytes-=old.length;
   this.cache.delete(key);this.cache.set(key,bytes);this.bytes+=bytes.length;
   while(this.bytes>this.maxBytes||this.cache.size>this.maxEntries){
    const [oldKey,oldBytes]=this.cache.entries().next().value;
    this.cache.delete(oldKey);this.bytes-=oldBytes.length;
   }
  }
  return bytes;
 }
}
module.exports={Thumbnails,ThumbnailWorkerPool,validPng};
