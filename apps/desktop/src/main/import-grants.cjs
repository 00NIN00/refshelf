'use strict';
const fs=require('node:fs/promises');
const path=require('node:path');
const {randomUUID}=require('node:crypto');
const {translateImport}=require('./policy.cjs');
const kinds=new Map(Object.entries({jpg:'image',jpeg:'image',jfif:'image',png:'image',webp:'image',gif:'gif',webm:'video',mp4:'video'}));
class ImportGrants {
 constructor(){this.paths=new Map();this.identities=new Map();this.busy=new Set();}
 get size(){return this.paths.size;}
 has(handle){return this.paths.has(handle);}
 get(handle){return this.paths.get(handle);}
 clear(){this.paths.clear();this.identities.clear();this.busy.clear();}
 drop(handle){this.paths.delete(handle);this.identities.delete(handle);}
 release(handles){if(!Array.isArray(handles)||handles.length>8192||handles.some(h=>typeof h!=='string'))throw Error('Invalid handles');for(const h of handles)this.drop(h);}
 async pick(paths){
  if(paths.length>512||this.size+paths.length>8192)throw Error('Too many files');
  const staged=[];
  for(const p of paths){
   if(!path.isAbsolute(p))throw Error('File picker returned a relative path');
   const handle=randomUUID();let identity=null;let kind=kinds.get(path.extname(p).slice(1).toLowerCase())||null;
   if(kind){try{const st=await fs.lstat(p,{bigint:true});if(st.isFile()&&!st.isSymbolicLink()&&st.ino!==0n)identity={dev:st.dev,ino:st.ino};}catch{}}
   if(!identity)kind=null;
   staged.push({p,identity,pick:{handle,name:path.basename(p),previewUrl:kind?'rs-media://local/'+handle:null,media_type:kind}});
  }
  for(const {p,identity,pick} of staged){this.paths.set(pick.handle,p);if(identity)this.identities.set(pick.handle,identity);}
  return staged.map(s=>s.pick);
 }
 async openPreview(handle){
  const p=this.get(handle),id=this.identities.get(handle);if(!p||!id)throw Error('Preview unavailable');
  const f=await fs.open(p,'r');try{const st=await f.stat({bigint:true});if(!st.isFile()||st.dev!==id.dev||st.ino!==id.ino||this.get(handle)!==p)throw Error('Selection changed');return f;}catch(e){await f.close();throw e;}
 }
 begin(input){
  const params=translateImport(input,this.paths),handles=input.sources.map(s=>s.handle);
  if(new Set(handles).size!==handles.length||handles.some(h=>this.busy.has(h)))throw Error('Selection already in use');
  for(const h of handles)this.busy.add(h);return {params,handles};
 }
 unlock(req){for(const h of req.handles)this.busy.delete(h);}
 finish(req,report){
  const result={};for(const group of ['added','promoted','duplicate','failed']){
   if(!Array.isArray(report[group]))throw Error('Invalid import report');result[group]=report[group].map(row=>{
    if(!Number.isInteger(row.index)||!req.handles[row.index])throw Error('Invalid import result index');
    const handle=req.handles[row.index],source=req.params.sources[row.index].path,name=path.basename(source);
    if(group==='failed')return {index:row.index,handle,source:name,code:row.code,message:String(row.message).split(source).join(name)};
    this.drop(handle);return {index:row.index,id:row.id,source:name,restored:row.restored};
   });
  }
  this.unlock(req);return result;
 }
}
module.exports={ImportGrants};
