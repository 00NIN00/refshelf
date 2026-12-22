'use strict';
const fs=require('node:fs/promises');
const path=require('node:path');
const {randomUUID}=require('node:crypto');
const {translateImport}=require('./policy.cjs');
const kinds=new Map(Object.entries({jpg:'image',jpeg:'image',jfif:'image',png:'image',webp:'image',gif:'gif',webm:'video',mp4:'video'}));
class ImportGrants {
 constructor(){this.paths=new Map();this.identities=new Map();this.busy=new Set();this.cleanups=new Map();this.names=new Map();}
 get size(){return this.paths.size;}
 has(handle){return this.paths.has(handle);}
 get(handle){return this.paths.get(handle);}
 clear(){for(const handle of this.paths.keys())this.drop(handle);this.busy.clear();}
 drop(handle){this.paths.delete(handle);this.identities.delete(handle);this.names.delete(handle);const cleanup=this.cleanups.get(handle);this.cleanups.delete(handle);cleanup?.();}
 release(handles){if(!Array.isArray(handles)||handles.length>8192||handles.some(h=>typeof h!=='string'))throw Error('Invalid handles');for(const h of handles)if(!this.busy.has(h))this.drop(h);}
 async pick(paths,options={}){
  if(paths.length>512||this.size+paths.length>8192)throw Error('Too many files');
  const staged=[];
  for(const [i,p] of paths.entries()){
   if(!path.isAbsolute(p))throw Error('File picker returned a relative path');
   const handle=randomUUID();let identity=null;let kind=kinds.get(path.extname(p).slice(1).toLowerCase())||null;
   if(kind){try{const st=await fs.lstat(p,{bigint:true});if(st.isFile()&&!st.isSymbolicLink()&&st.ino!==0n)identity={dev:st.dev,ino:st.ino};}catch{}}
   if(!identity)kind=null;
   const metadata=options.metadata?.[i]??options;
   staged.push({p,identity,cleanup:metadata.cleanup,preferredName:metadata.name,pick:{handle,name:metadata.name??path.basename(p),previewUrl:kind?'rs-media://local/'+handle:null,media_type:kind,...(metadata.origin?{origin:metadata.origin}:{})}});
  }
  if(options.valid&&!options.valid())throw Error('Library changed');
  if(this.size+staged.length>8192)throw Error('Too many files');
  for(const {p,identity,pick,cleanup,preferredName} of staged){this.paths.set(pick.handle,p);if(identity)this.identities.set(pick.handle,identity);if(cleanup)this.cleanups.set(pick.handle,cleanup);if(preferredName)this.names.set(pick.handle,preferredName);}
  return staged.map(s=>s.pick);
 }
 async openPreview(handle){
  const p=this.get(handle),id=this.identities.get(handle);if(!p||!id)throw Error('Preview unavailable');
  const f=await fs.open(p,'r');try{const st=await f.stat({bigint:true});if(!st.isFile()||st.dev!==id.dev||st.ino!==id.ino||this.get(handle)!==p)throw Error('Selection changed');return f;}catch(e){await f.close();throw e;}
 }
 begin(input){
  const params=translateImport(input,this.paths),handles=input.sources.map(s=>s.handle);
  if(new Set(handles).size!==handles.length||handles.some(h=>this.busy.has(h)))throw Error('Selection already in use');
  for(const [i,h] of handles.entries()){this.busy.add(h);const preferred=this.names.get(h);if(preferred&&params.sources[i].name===undefined)params.sources[i].name=preferred;}return {params,handles};
 }
 unlock(req){for(const h of req.handles)this.busy.delete(h);}
 finish(req,report){
  const result={};for(const group of ['added','promoted','duplicate','failed']){
   if(!Array.isArray(report[group]))throw Error('Invalid import report');result[group]=report[group].map(row=>{
    if(!Number.isInteger(row.index)||!req.handles[row.index])throw Error('Invalid import result index');
    const handle=req.handles[row.index],source=req.params.sources[row.index].path,name=this.names.get(handle)??path.basename(source);
    if(group==='failed')return {index:row.index,handle,source:name,code:row.code,message:String(row.message).split(source).join(name)};
    this.drop(handle);return {index:row.index,id:row.id,source:name,restored:row.restored};
   });
  }
  this.unlock(req);return result;
 }
}
module.exports={ImportGrants};
