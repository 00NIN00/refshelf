'use strict';
const {contextBridge,ipcRenderer,webUtils}=require('electron');
let pendingDrop,pasteUntil=0,copyUntil=0,dragPointer,preparedToken;
const clock=()=>performance.now();
window.addEventListener('drop',ev=>{
 if(ev.isTrusted)pendingDrop={files:Array.from(ev.dataTransfer?.files??[]),until:clock()+1000};
},true);
function editableEvent(ev){
 return (ev.composedPath?.()??[ev.target]).some(node=>node?.isContentEditable||
  node?.matches?.('input,textarea,select,[role="textbox"]'));
}
function grip(ev){return ev.composedPath?.().find(node=>node?.hasAttribute?.('data-rs-export-grip'));}
window.addEventListener('paste',ev=>{if(ev.isTrusted&&!editableEvent(ev))pasteUntil=clock()+1000;},true);
window.addEventListener('pointerdown',ev=>{
 const target=grip(ev);
 if(ev.isTrusted&&ev.pointerType==='mouse'&&ev.button===0&&target)
  dragPointer={target,id:ev.pointerId,x:ev.clientX,y:ev.clientY,until:0,used:false};
},true);
window.addEventListener('pointermove',ev=>{
 const p=dragPointer;
 if(ev.isTrusted&&p&&!p.used&&ev.pointerType==='mouse'&&ev.pointerId===p.id&&(ev.buttons&1)&&grip(ev)===p.target&&
    Math.hypot(ev.clientX-p.x,ev.clientY-p.y)>=4)p.until=clock()+1000;
},true);
for(const event of ['pointerup','pointercancel'])
 window.addEventListener(event,ev=>{if(ev.isTrusted&&ev.pointerId===dragPointer?.id)dragPointer=null;},true);
// Moving focus onto a grip blurs the previously focused element during
// pointerdown; only loss of window focus should cancel the pending drag.
window.addEventListener('blur',ev=>{if(ev.isTrusted&&ev.target===window)dragPointer=null;});
window.addEventListener('keydown',ev=>{
 if(!ev.isTrusted||!(ev.ctrlKey||ev.metaKey)||ev.altKey||ev.repeat)return;
 const target=ev.target;
 if(target?.isContentEditable||target?.closest?.('input,textarea,select,[role="textbox"]'))return;
 const key=ev.key.toLowerCase();
 if((key==='v'||ev.code==='KeyV')&&!ev.shiftKey)pasteUntil=clock()+1000;
 if((key==='c'||ev.code==='KeyC')&&!window.getSelection()?.toString())copyUntil=clock()+1000;
},true);
async function stageDroppedFiles(){
 const drop=pendingDrop;pendingDrop=null;
 if(!drop||clock()>drop.until||!drop.files.length||drop.files.length>512)return {picks:[],failed:[{code:'unsupported_drop',message:'Drop supported files from another application.'}]};
 const paths=[],virtual=[],failed=[];
 for(const file of drop.files){
  try{const source=webUtils.getPathForFile(file);if(source)paths.push(source);else virtual.push(file);}
  catch{failed.push({code:'unsupported_drop',message:'Dropped item has no file bytes.'});}
 }
 const physical=paths.length?await ipcRenderer.invoke('rs:drop-paths',paths):{picks:[],failed:[]};
 const picks=physical.picks;failed.push(...physical.failed);
 for(const file of virtual){
  let token;
  try{
   token=await ipcRenderer.invoke('rs:drop-begin',file.name,file.size);
   for(let pos=0;pos<file.size;pos+=1024*1024){
    const data=new Uint8Array(await file.slice(pos,pos+1024*1024).arrayBuffer());
    await ipcRenderer.invoke('rs:drop-append',token,pos,data);
   }
   picks.push(await ipcRenderer.invoke('rs:drop-finish',token));token=null;
  }catch{failed.push({name:file.name,code:'unsupported_drop',message:'Dropped file could not be staged or exceeded the size limit.'});}
  finally{if(token)await ipcRenderer.invoke('rs:drop-abort',token).catch(()=>{});}
 }
 return {picks,failed};
}
contextBridge.exposeInMainWorld('refshelf',Object.freeze({
 request:(method,params={})=>ipcRenderer.invoke('rs:request',method,params),
 pickLibrary:(options)=>ipcRenderer.invoke('rs:library',options),
 pickImportFiles:()=>ipcRenderer.invoke('rs:imports'),
 releaseImportFiles:(handles)=>ipcRenderer.invoke('rs:release-imports',handles),
 stageDroppedFiles,
 pasteMedia:()=>{
  if(pasteUntil<=clock())return Promise.reject(Error('Paste requires a keyboard gesture'));
  pasteUntil=0;return ipcRenderer.invoke('rs:paste-media');
 },
 copyMedia:(params)=>{
  if(copyUntil<=clock())return Promise.reject(Error('Copy requires a keyboard gesture'));
  copyUntil=0;return ipcRenderer.invoke('rs:copy-media',params);
 },
 prepareMediaDrag:async params=>{const result=await ipcRenderer.invoke('rs:prepare-media-drag',params);preparedToken=result.token??undefined;return result;},
 startMediaDrag:(params)=>{
  const p=dragPointer;
  if(!p||p.used||p.until<=clock()||typeof params?.token!=='string'||params.token!==preparedToken)
   return Promise.reject(Error('Drag requires a held left pointer on the prepared grip'));
  p.used=true;preparedToken=undefined;return ipcRenderer.invoke('rs:start-media-drag',{token:params.token});
 },
 onCatalogChanged:(fn)=>{if(typeof fn!=='function')throw Error('Callback required');const listener=(_event,data)=>fn(data);ipcRenderer.on('rs:changed',listener);return ()=>ipcRenderer.removeListener('rs:changed',listener);}
}));
