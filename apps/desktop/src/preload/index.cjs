'use strict';
const {contextBridge,ipcRenderer}=require('electron');
contextBridge.exposeInMainWorld('refshelf',Object.freeze({
 request:(method,params={})=>ipcRenderer.invoke('rs:request',method,params),
 pickLibrary:(options)=>ipcRenderer.invoke('rs:library',options),
 pickImportFiles:()=>ipcRenderer.invoke('rs:imports'),
 releaseImportFiles:(handles)=>ipcRenderer.invoke('rs:release-imports',handles),
 onCatalogChanged:(fn)=>{if(typeof fn!=='function')throw Error('Callback required');const listener=(_event,data)=>fn(data);ipcRenderer.on('rs:changed',listener);return ()=>ipcRenderer.removeListener('rs:changed',listener);}
}));
