'use strict';
const {randomUUID}=require('node:crypto');
const {spawn}=require('node:child_process');
const path=require('node:path');
const fs=require('node:fs/promises');
const {previewMime,record}=require('./policy.cjs');

const SIZES=new Set([128,256,512]);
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
 const {path:file,media_type}=await client.request('item.preview',{id});
 if(signal.aborted||typeof file!=='string'||!path.isAbsolute(file)||!['image','gif','video'].includes(media_type))return null;
 const version=statKey(await fs.lstat(file,{bigint:true}));
 if(!version||signal.aborted)return null;
 const handle=await fs.open(file,'r');
 try{
  if(version!==statKey(await handle.stat({bigint:true})))return null;
  const header=Buffer.alloc(16),{bytesRead}=await handle.read(header,0,header.length,0);
  if(!previewMime(file,header.subarray(0,bytesRead)))return null;
 }finally{await handle.close();}
 return {path:file,version,unchanged:async()=>version===statKey(await fs.lstat(file,{bigint:true}))};
}
function decodeByHelper(exe,file,size,signal){
 if(signal.aborted)return Promise.resolve(null);
 return new Promise(resolve=>{
  const child=spawn(exe,['exchange-native','thumbnail'],{shell:false,windowsHide:true,stdio:['pipe','pipe','ignore']});
  let chunks=[],length=0,stopped=false,settled=false;
  const stop=()=>{if(!stopped){stopped=true;chunks=[];child.kill();}};
  const finish=value=>{
   if(settled)return;settled=true;clearTimeout(timer);signal.removeEventListener('abort',stop);resolve(value);
  };
  const timer=setTimeout(stop,8000);timer.unref();
  signal.addEventListener('abort',stop,{once:true});
  child.stdout.on('data',chunk=>{
   if(stopped)return;
   length+=chunk.length;if(length>MAX_PNG){stop();return;}
   chunks.push(chunk);
  });
  child.on('error',()=>{stopped=true;chunks=[];});
  child.stdin.on('error',stop);child.stdout.on('error',stop);
  // Release the execution slot only after this owned worker has actually closed.
  child.on('close',code=>finish(!stopped&&code===0?Buffer.concat(chunks,length):null));
  child.stdin.end(JSON.stringify({path:file,size})+'\n');
 });
}

class Thumbnails {
 constructor({current,read=approvedSource,decode,concurrency=2,maxQueued=64,maxEntries=256,maxBytes=24*1024*1024,maxGrants=2048}){
  Object.assign(this,{current,read,decode,concurrency,maxQueued,maxEntries,maxBytes,maxGrants});
  this.grants=new Map();this.byItem=new Map();this.jobs=new Map();this.waiting=[];
  this.cache=new Map();this.bytes=0;this.running=0;
 }
 grant(client,input){
  if(!record(input)||Object.keys(input).some(k=>k!=='id'&&k!=='size')||
     typeof input.id!=='string'||!input.id||input.id.length>128||!SIZES.has(input.size)||!this.current(client))
   throw Error('Invalid thumbnail request');
  const {id,size}=input,key=JSON.stringify([id,size]);
  let value=this.byItem.get(key);
  if(value?.client!==client){
   if(value)this.revoke(value);
   value={key,client,id,size,token:randomUUID()};
   this.byItem.set(key,value);
  }
  this.grants.delete(value.token);this.grants.set(value.token,value);
  while(this.grants.size>this.maxGrants)this.revoke(this.grants.values().next().value);
  return {url:'rs-media://local/thumb/'+value.token,media_type:'image'};
 }
 live(value){return this.grants.get(value.token)===value&&this.current(value.client);}
 has(token){const value=this.grants.get(token);return !!value&&this.live(value);}
 revoke(value){
  this.grants.delete(value.token);
  if(this.byItem.get(value.key)===value)this.byItem.delete(value.key);
  const job=this.jobs.get(value.token);
  if(job)for(const finish of job.waiters)finish(null);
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
  if(!job.done)job.controller.abort();
 }
 pump(){
  while(this.running<this.concurrency&&this.waiting.length){
   const job=this.waiting.shift();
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
module.exports={Thumbnails,decodeByHelper,validPng};
