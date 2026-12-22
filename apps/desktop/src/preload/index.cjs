'use strict';
const {contextBridge,ipcRenderer,webUtils}=require('electron');
let pendingDrop,pasteUntil=0,copyUntil=0,dragPermit,preparedToken,shiftHeld=false;
const dragResults=new Map();
const clock=()=>performance.now();
window.addEventListener('drop',ev=>{
 if(ev.isTrusted)pendingDrop={files:Array.from(ev.dataTransfer?.files??[]),until:clock()+1000};
},true);
function editableEvent(ev){
 return (ev.composedPath?.()??[ev.target]).some(node=>node?.isContentEditable||
  node?.matches?.('input,textarea,select,[role="textbox"]'));
}
function nativeDragSource(ev){return ev.composedPath?.().some(node=>node?.hasAttribute?.('data-rs-export-grip')||node?.hasAttribute?.('data-rs-export-card'));}
window.addEventListener('paste',ev=>{if(ev.isTrusted&&!editableEvent(ev))pasteUntil=clock()+1000;},true);
window.addEventListener('pointerdown',ev=>{if(ev.isTrusted)shiftHeld=ev.shiftKey===true;},true);
window.addEventListener('keyup',ev=>{if(ev.isTrusted)shiftHeld=ev.shiftKey===true;},true);
window.addEventListener('dragstart',ev=>{
 // A trusted HTML drag gesture on a card or grip, without Shift, is the only route
 // to the already prepared, one-use native drag ticket.
 if(ev.isTrusted)dragPermit=!ev.shiftKey&&!shiftHeld&&nativeDragSource(ev)&&preparedToken?{token:preparedToken,until:clock()+250}:undefined;
},true);
window.addEventListener('blur',ev=>{if(ev.isTrusted&&ev.target===window){dragPermit=undefined;shiftHeld=false;}});
ipcRenderer.on('rs:drag-result',(_event,token,result)=>{
 const pending=dragResults.get(token);if(!pending)return;
 dragResults.delete(token);pending(result);
});
window.addEventListener('keydown',ev=>{
 if(!ev.isTrusted)return;
 shiftHeld=ev.shiftKey===true||ev.key==='Shift'||ev.code==='ShiftLeft'||ev.code==='ShiftRight';
 if(!(ev.ctrlKey||ev.metaKey)||ev.altKey||ev.repeat)return;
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
  const p=dragPermit,token=params?.token;
  if(!p||p.until<=clock()||typeof token!=='string'||token!==p.token||token!==preparedToken)
   return Promise.reject(Error('Drag requires a trusted gesture on the prepared media'));
  dragPermit=undefined;preparedToken=undefined;
  return new Promise((resolve,reject)=>{
   dragResults.set(token,resolve);
   try{ipcRenderer.send('rs:start-media-drag',token);}
   catch(error){dragResults.delete(token);reject(error);}
  });
 },
 onCatalogChanged:(fn)=>{if(typeof fn!=='function')throw Error('Callback required');const listener=(_event,data)=>fn(data);ipcRenderer.on('rs:changed',listener);return ()=>ipcRenderer.removeListener('rs:changed',listener);}
}));
