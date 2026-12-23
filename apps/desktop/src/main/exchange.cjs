'use strict';
const fs=require('node:fs/promises');
const os=require('node:os');
const path=require('node:path');
const {randomUUID}=require('node:crypto');
const {spawn}=require('node:child_process');
const {record}=require('./policy.cjs');
const {safeOriginalPath}=require('./open-original.cjs');
const MAX_FILE=512*1024*1024, MAX_STAGE=1024*1024*1024, MAX_CHUNK=1024*1024;
const supported=/\.(?:jpe?g|jfif|png|gif|webp|hei[cf]|mp4|webm)$/iu;
function safeName(name) {
 return typeof name==='string' && name.length>0 && name.length<=240 && supported.test(name) &&
 !/[<>:"/\\|?*\x00-\x1f]/u.test(name) && !/^(?:con|prn|aux|nul|com[1-9¹²³]|lpt[1-9¹²³])(?:\s*\.|$)/iu.test(name);
}
function idsOf(input,activeOnly=false){
 if(!record(input)||!Array.isArray(input.ids)||!input.ids.length||input.ids.length>(activeOnly?1:512)||
    input.ids.some(x=>typeof x!=='string'||!x||x.length>128))throw Error('Invalid selection');
 return [...new Set(input.ids)];
}
function failed(code,message,name){return {code,message,...(name?{name:path.basename(name).slice(0,240)}:{})};}
function native(exe,mode,input,signal){
 return new Promise((resolve,reject)=>{
  if(signal?.aborted)return reject(Error('Native exchange cancelled'));
  const data=JSON.stringify(input);if(Buffer.byteLength(data)>1024*1024)return reject(Error('Native request too large'));
  const child=spawn(exe,['exchange-native',mode],{shell:false,windowsHide:true,stdio:['pipe','pipe','ignore']});
  let chunks=[],size=0,settled=false,stopReason;
  const done=(e,result)=>{if(settled)return;settled=true;clearTimeout(timer);signal?.removeEventListener('abort',cancel);e?reject(e):resolve(result);};
  const stop=(message)=>{stopReason??=Error(message);child.kill();};
  const cancel=()=>stop('Native exchange cancelled');
  const timer=setTimeout(()=>stop('Native exchange timed out'),60000);
  signal?.addEventListener('abort',cancel,{once:true});
  child.stdout.on('data',b=>{if(stopReason)return;size+=b.length;if(size>1024*1024){stop('Native response too large');return;}chunks.push(b);});
  child.on('error',()=>done(Error('Native exchange unavailable')));
  child.stdin.on('error',()=>{});child.stdin.end(data+'\n');
  child.on('close',code=>{if(stopReason)return done(stopReason);if(code!==0)return done(Error('Native exchange failed'));try{done(null,JSON.parse(Buffer.concat(chunks).toString('utf8')));}catch{done(Error('Invalid native exchange response'));}});
 });
}
async function cleanDir(dir){
 // This directory is uniquely created here. Never recurse into an unexpected entry.
 const entries=await fs.readdir(dir,{withFileTypes:true}).catch(()=>[]);
 await Promise.all(entries.filter(e=>!e.isDirectory()||e.isSymbolicLink()).map(e=>fs.unlink(path.join(dir,e.name)).catch(()=>{})));
 await fs.rmdir(dir).catch(()=>{});
}
class Exchange {
 constructor(exe,files,active,invoke=native,makeIcon=()=>null){this.exe=exe;this.files=files;this.active=active;this.invoke=invoke;this.makeIcon=makeIcon;this.operations=new Set();this.blobs=new Map();this.bytes=0;this.prepared=null;this.dragging=false;this.sequence=0;this.preparations=new Set();this.openingOriginal=false;}
 async runNative(mode,params) {
  const operation=new AbortController();this.operations.add(operation);
  try{return await this.invoke(this.exe,mode,params,operation.signal);}
  finally{this.operations.delete(operation);}
 }
 async dropPaths(client,paths) {
  if(!Array.isArray(paths)||paths.length>512||paths.some(p=>typeof p!=='string'||!path.isAbsolute(p)))throw Error('Invalid drop');
  const valid=[],errors=[];
  for(const p of paths){
   const st=await fs.lstat(p).catch(()=>null);
   if(!safeName(path.basename(p))||!st?.isFile()||st.isSymbolicLink()){errors.push(failed('unsupported_drop','Unsupported or unavailable file',p));continue;}
   valid.push(p);
  }
  if(client!==this.active())throw Error('Library changed');
  return {picks:(await this.files.pick(valid,{origin:'file',valid:()=>client===this.active()})),failed:errors};
 }
 async begin(client,name,size){
  if(!safeName(name)||!Number.isSafeInteger(size)||size<=0||size>MAX_FILE||this.bytes+size>MAX_STAGE||this.blobs.size>=16)throw Error('Unsupported or too large virtual file');
  this.bytes+=size;let dir,file;
  try{
   dir=await fs.mkdtemp(path.join(os.tmpdir(),'refshelf-drop-'));
   const target=path.join(dir,name);file=await fs.open(target,'wx',0o600);
   if(client!==this.active())throw Error('Library changed');
   const token=randomUUID();
   const b={client,dir,target,file,size,position:0,busy:false};
   this.blobs.set(token,b);
   b.timer=setTimeout(()=>this.abort(token),120000);b.timer.unref();
   return token;
  }catch(e){this.bytes-=size;await file?.close().catch(()=>{});if(dir)await cleanDir(dir);throw e;}
 }
 async append(client,token,position,data){
  const b=this.blobs.get(token);
  if(!b||b.client!==client||b.busy||position!==b.position||!(data instanceof Uint8Array)||!data.byteLength||data.byteLength>MAX_CHUNK||b.position+data.byteLength>b.size)throw Error('Invalid virtual file chunk');
  b.busy=true;
  try{
   let written=0;while(written<data.byteLength){
    const result=await b.file.write(data,written,data.byteLength-written,b.position+written);
    if(!result.bytesWritten)throw Error('Cannot stage virtual file');written+=result.bytesWritten;
   }
   b.position+=written;
  }finally{b.busy=false;}
 }
 async abort(token){
  const b=this.blobs.get(token);if(!b)return;
  this.blobs.delete(token);clearTimeout(b.timer);this.bytes-=b.size;
  await b.file?.close().catch(()=>{});await cleanDir(b.dir);
 }
 async finish(client,token){
  const b=this.blobs.get(token);
  if(!b||b.client!==client||b.busy||b.position!==b.size)throw Error('Incomplete virtual file');
  this.blobs.delete(token);clearTimeout(b.timer);
  const cleanup=()=>{this.bytes-=b.size;void cleanDir(b.dir);};
  try{
   await b.file.close();
   return (await this.files.pick([b.target],{origin:'virtual',cleanup,valid:()=>client===this.active()}))[0];
  }catch(e){cleanup();throw e;}
 }
 async paste(client) {
  const dir=await fs.mkdtemp(path.join(os.tmpdir(),'refshelf-paste-'));
  let count=0,kept=false,heldBytes=0,cleaned=false,charged=false;
  const clean=()=>{if(cleaned)return;cleaned=true;if(charged)this.bytes-=heldBytes;void cleanDir(dir);};
  const cleanup=()=>{if(--count===0)clean();};
  try{
   const result=await this.runNative('paste',{directory:dir});
   if(!Array.isArray(result.picks)||result.picks.length>512||!Array.isArray(result.failed))throw Error('Invalid native paste report');
   if(client!==this.active()||this.files.size+result.picks.length>8192)throw Error('Library changed or too many files');
   const paths=[],metadata=[],errors=result.failed.slice(0,512).map(f=>failed('unsupported_paste','Clipboard media could not be staged',f?.name));
   const seen=new Set();
   for(const row of result.picks){
    const p=row?.path,kind=row?.kind;
    if(typeof p!=='string'||!path.isAbsolute(p)||!safeName(path.basename(p))||!['file','virtual','pixels'].includes(kind)) {errors.push(failed('unsupported_paste','Unsupported clipboard item'));continue;}
    const resolved=path.resolve(p),key=process.platform==='win32'?resolved.toLowerCase():resolved;
    if(seen.has(key))continue;seen.add(key);
    const st=await fs.lstat(resolved).catch(()=>null);
    if(!st?.isFile()||st.isSymbolicLink()||(kind!=='file'&&((process.platform==='win32'?path.dirname(resolved).toLowerCase()!==dir.toLowerCase():path.dirname(resolved)!==dir)||st.size>MAX_FILE||this.bytes+heldBytes+st.size>MAX_STAGE))){
     errors.push(failed('unsupported_paste','Clipboard item is unavailable or too large',p));continue;
    }
    if(kind!=='file'){count++;heldBytes+=st.size;}
    const name=kind!=='file'&&safeName(row.name)&&path.extname(row.name).toLowerCase()===path.extname(resolved).toLowerCase()?row.name:undefined;
    paths.push(resolved);metadata.push({origin:kind,name,cleanup:kind==='file'?undefined:cleanup});
   }
   this.bytes+=heldBytes;charged=true;
   const picks=await this.files.pick(paths,{metadata,valid:()=>client===this.active()});
   kept=count>0;
   return {picks,failed:errors,...(picks.some(p=>p.origin==='pixels')?{warning:'Clipboard provided image pixels only, not the original file.'}:{})};
  }finally{if(!kept)clean();}
 }
 async copy(client,input){
  if(!record(input)||!['files','active-pixels'].includes(input.mode))throw Error('Invalid copy mode');
  return client.request('clipboard.copy',{ids:idsOf(input,input.mode==='active-pixels'),mode:input.mode});
 }
 async release(p){if(!p)return;clearTimeout(p.timer);if(p.lease)await p.client.request('exchange.release',{lease:p.lease}).catch(()=>{});}
 async clear(){
  for(const operation of this.operations)operation.abort();
  this.sequence++;const p=this.prepared;this.prepared=null;
  await Promise.all([...this.blobs.keys()].map(token=>this.abort(token)));
  await this.release(p);
 }

 async withOriginal(client,id,actionFn){
  if(typeof id!=='string'||!id||id.length>128||id.includes('\0')||typeof actionFn!=='function')throw Error('Invalid selection');
  if(this.dragging||this.openingOriginal)throw Error('Original operation busy');
  if(!client||client!==this.active())throw Error('Library changed');
  const generation=++this.sequence,previous=this.prepared;
  this.prepared=null;this.openingOriginal=true;
  const assertCurrent=()=>{
   if(generation!==this.sequence||client!==this.active())throw Error('Library changed');
  };
  let held;
  try{
   await this.release(previous);
   // The core can hold only one lease. Let any canceled preparation finish releasing it.
   await Promise.allSettled([...this.preparations]);
   assertCurrent();
   const result=await client.request('exchange.resolve',{ids:[id]});
   if(typeof result?.lease==='string'&&result.lease)held={client,lease:result.lease};
   assertCurrent();
   const row=Array.isArray(result?.files)&&result.files.length===1?result.files[0]:null;
   const original=row?.id===id?safeOriginalPath(row.path):null;
   if(!held||!original||!Array.isArray(result.failed)||result.failed.length)throw Error('Original file is unavailable');
   return await actionFn(original,assertCurrent);
  }finally{
   try{await this.release(held);}finally{this.openingOriginal=false;}
  }
 }
 async prepare(client,input){
  if(this.dragging||this.openingOriginal)return {token:null,failed:[],busy:true};
  const pending=this.prepareDrag(client,input);
  this.preparations.add(pending);
  try{return await pending;}finally{this.preparations.delete(pending);}
 }
 async prepareDrag(client,input){
  const ids=idsOf(input),generation=++this.sequence,previous=this.prepared;this.prepared=null;
  await this.release(previous);
  const result=await client.request('exchange.resolve',{ids});
  const p={client,lease:result.lease,paths:result.files?.map(x=>x.path)??[],token:randomUUID()};
  let current;try{current=this.active();}catch{}
  if(generation!==this.sequence||client!==current||!p.lease||!p.paths.length||p.paths.length!==ids.length||result.files.some((file,index)=>file.id!==ids[index])||p.paths.some(x=>typeof x!=='string'||!path.isAbsolute(x))||result.failed?.length){
   await this.release(p);return {token:null,failed:result.failed?.length?result.failed:[failed('drag_unavailable','Selected files could not be prepared')]};
  }
  try{p.icon=await this.makeIcon(p.paths[0]);}catch{await this.release(p);return {token:null,failed:[failed('drag_icon_failed','The drag preview could not be prepared')]};}
  try{current=this.active();}catch{current=null;}
  if(generation!==this.sequence||client!==current||this.dragging){await this.release(p);return {token:null,failed:[failed('drag_unavailable','Selected files could not be prepared')]};}
  this.prepared=p;
  p.timer=setTimeout(()=>{if(this.prepared===p){this.prepared=null;void this.release(p);}},10000);p.timer.unref();
  return {token:p.token,failed:[]};
 }
 async drag(client,input,startDrag){
  const p=this.prepared;
  if(this.dragging||!p||p.client!==client||p.token!==input?.token)return {started:false,failed:[failed('drag_not_prepared','Drag not prepared; try again')]};
  this.prepared=null;clearTimeout(p.timer);this.dragging=true;
  // On Windows startDrag enters the native OLE drag loop synchronously.
  // Retain original-file leases until it unwinds, without interpreting a drop result.
  // Linux exports live paths; descriptor leases do not make those paths immutable.
  try{startDrag({files:p.paths,icon:p.icon});return {started:true,failed:[]};}
  catch{return {started:false,failed:[failed('drag_failed','Native file drag could not start')]};}
  finally{this.dragging=false;await this.release(p);}
 }
}
module.exports={Exchange,idsOf,safeName,MAX_FILE,MAX_STAGE,MAX_CHUNK};
