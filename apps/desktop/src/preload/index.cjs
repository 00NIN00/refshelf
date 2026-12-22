'use strict';
const {contextBridge,ipcRenderer,webUtils}=require('electron');
let pendingDrop,pasteUntil=0,copyUntil=0,dragPermit,preparedToken,ctrlHeld=false;
const dragResults=new Map(),connectionListeners=new Set();
let connectionEpoch=0,connectionLoss=null;
function resetConnectionState(problem){
 connectionEpoch++;
 pendingDrop=undefined;pasteUntil=0;copyUntil=0;dragPermit=undefined;preparedToken=undefined;ctrlHeld=false;
 for(const pending of dragResults.values())pending({started:false,failed:[problem]});
 dragResults.clear();
}
ipcRenderer.on('rs:connection-lost',(_event,data)=>{
 const {code,message,generation}=data;
 const problem={code,message};
 connectionLoss={problem,generation};resetConnectionState(problem);
 for(const listener of connectionListeners)listener(problem);
});
function bridgeError({code,message}){return Error(code+': '+message);}
async function outcome(channel,...args){
 const result=await ipcRenderer.invoke(channel,...args);
 if(result?.ok===true)return result.value;
 if(result?.ok===false)throw bridgeError(result.error);
 throw Error('core_protocol: Invalid response from the RefShelf desktop bridge.');
}
async function pickLibrary(options){
 const info=await outcome('rs:library',options);if(!info)return null;
 // A child can stop between a successful handshake and delivery of its reply.
 if(connectionLoss&&connectionLoss.generation>=info.connection_generation)throw bridgeError(connectionLoss.problem);
 connectionLoss=null;resetConnectionState({code:'library_changed',message:'Библиотека изменена.'});
 return info;
}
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
window.addEventListener('pointerdown',ev=>{if(ev.isTrusted)ctrlHeld=ev.ctrlKey===true;},true);
window.addEventListener('keyup',ev=>{if(ev.isTrusted)ctrlHeld=ev.ctrlKey===true;},true);
window.addEventListener('dragstart',ev=>{
 // A trusted HTML drag gesture on a card or grip, without Ctrl, is the only route
 // to the already prepared, one-use native drag ticket.
 if(ev.isTrusted)dragPermit=!ev.ctrlKey&&!ctrlHeld&&nativeDragSource(ev)&&preparedToken?{token:preparedToken,until:clock()+250}:undefined;
},true);
window.addEventListener('blur',ev=>{if(ev.isTrusted&&ev.target===window){dragPermit=undefined;ctrlHeld=false;}});
ipcRenderer.on('rs:drag-result',(_event,token,result)=>{
 const pending=dragResults.get(token);if(!pending)return;
 dragResults.delete(token);pending(result);
});
window.addEventListener('keydown',ev=>{
 if(!ev.isTrusted)return;
 ctrlHeld=ev.ctrlKey===true||ev.key==='Control'||ev.code==='ControlLeft'||ev.code==='ControlRight';
 if(!(ev.ctrlKey||ev.metaKey)||ev.altKey||ev.repeat)return;
 const target=ev.target;
 if(target?.isContentEditable||target?.closest?.('input,textarea,select,[role="textbox"]'))return;
 const key=ev.key.toLowerCase();
 if((key==='v'||ev.code==='KeyV')&&!ev.shiftKey)pasteUntil=clock()+1000;
 if((key==='c'||ev.code==='KeyC')&&!window.getSelection()?.toString())copyUntil=clock()+1000;
},true);
async function stageDroppedFiles(){
 const drop=pendingDrop,epoch=connectionEpoch;pendingDrop=null;
 if(!drop||clock()>drop.until||!drop.files.length||drop.files.length>512)return {picks:[],failed:[{code:'unsupported_drop',message:'Drop supported files from another application.'}]};
 const paths=[],virtual=[],failed=[];
 for(const file of drop.files){
  try{const source=webUtils.getPathForFile(file);if(source)paths.push(source);else virtual.push(file);}
  catch{failed.push({code:'unsupported_drop',message:'Dropped item has no file bytes.'});}
 }
 const physical=paths.length?await ipcRenderer.invoke('rs:drop-paths',paths):{picks:[],failed:[]};
 const picks=physical.picks;failed.push(...physical.failed);
 const sameConnection=()=>{if(epoch!==connectionEpoch)throw Error('Library changed');};
 sameConnection();
 for(const file of virtual){
  let token;
  try{
   sameConnection();
   token=await ipcRenderer.invoke('rs:drop-begin',file.name,file.size);
   for(let pos=0;pos<file.size;pos+=1024*1024){
    const data=new Uint8Array(await file.slice(pos,pos+1024*1024).arrayBuffer());
    sameConnection();
    await ipcRenderer.invoke('rs:drop-append',token,pos,data);
   }
   sameConnection();
   picks.push(await ipcRenderer.invoke('rs:drop-finish',token));token=null;
  }catch{failed.push({name:file.name,code:'unsupported_drop',message:'Dropped file could not be staged or exceeded the size limit.'});}
  finally{if(token)await ipcRenderer.invoke('rs:drop-abort',token).catch(()=>{});}
 }
 sameConnection();return {picks,failed};
}
contextBridge.exposeInMainWorld('refshelf',Object.freeze({
 request:(method,params={})=>outcome('rs:request',method,params),
 pickLibrary,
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
 prepareMediaDrag:async params=>{
  const epoch=connectionEpoch,result=await ipcRenderer.invoke('rs:prepare-media-drag',params);
  if(epoch!==connectionEpoch)throw Error('Library changed');
  preparedToken=result.token??undefined;return result;
 },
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
 onConnectionLost:(fn)=>{
  if(typeof fn!=='function')throw Error('Callback required');
  connectionListeners.add(fn);if(connectionLoss)fn(connectionLoss.problem);
  return ()=>connectionListeners.delete(fn);
 },
 onCatalogChanged:(fn)=>{if(typeof fn!=='function')throw Error('Callback required');const listener=(_event,data)=>fn(data);ipcRenderer.on('rs:changed',listener);return ()=>ipcRenderer.removeListener('rs:changed',listener);}
}));
