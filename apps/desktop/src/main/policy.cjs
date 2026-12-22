'use strict';
const path=require('node:path');
const allowed=new Set(('protocol.info library.info catalog.search item.info item.assign item.edit item.metadata item.edit_many item.rename item.import item.preview item.thumbnail item.trash tag.list tag.create tag.rename tag.delete collection.list collection.create collection.rename collection.delete smart.list smart.create smart.update smart.delete smart.search catalog.selection smart.selection notification.list notification.read notification.read_all').split(' '));
function record(x){return x!==null && typeof x==='object' && !Array.isArray(x)}
function validItemMetadataRequest(method,p){
 if(!record(p)||!Object.hasOwn(p,'ids')||!Array.isArray(p.ids)||p.ids.length===0)return false;
 const keys=Object.keys(p);
 if(method==='item.metadata'){
  if(keys.length!==1)return false;
 }else if(method==='item.edit_many'){
  if(keys.some(key=>!['ids','favorite','note','expected_revision'].includes(key)))return false;
  const favorite=Object.hasOwn(p,'favorite'),note=Object.hasOwn(p,'note');
  if(favorite===note)return false;
  if(favorite?typeof p.favorite!=='boolean':typeof p.note!=='string'||p.note.includes('\0'))return false;
  if(Object.hasOwn(p,'expected_revision')&&(!Number.isSafeInteger(p.expected_revision)||p.expected_revision<0))return false;
 }else return false;
 // The core bridge independently bounds the serialized request to 1 MiB.
 for(const id of p.ids){
  if(typeof id!=='string'||!id||id.length>128||Buffer.byteLength(id,'utf8')>128||id.includes('\0'))return false;
 }
 return true;
}
function translateImport(p,grants){
  if(!record(p)||Object.keys(p).some(k=>!['sources','tags','collections','video_validation'].includes(k))||!Array.isArray(p.sources)||p.sources.length<1||p.sources.length>512) throw Error('Invalid import request');
  if(p.video_validation!==undefined && !['quick','full'].includes(p.video_validation))throw Error('Invalid video validation mode');
  return {...p,sources:p.sources.map(s=>{
    if(!record(s)||Object.keys(s).some(k=>!['handle','name'].includes(k))||typeof s.handle!=='string'||!grants.has(s.handle))throw Error('Choose the files again in the import dialog');
    if(s.name!==undefined && (typeof s.name!=='string'||!s.name||s.name.length>240||/[<>:"/\\|?*\x00-\x1f]/u.test(s.name)||['.','..'].includes(s.name)))throw Error('Invalid import name');
    return s.name===undefined?{path:grants.get(s.handle)}:{path:grants.get(s.handle),name:s.name};
  })};
}
const STILL_FORMATS=new Set(['jpeg','png','gif','webp']);
function previewMime(name,b,format){
 const extension=path.extname(name).slice(1).toLowerCase();
 const named=['jpg','jpeg','jfif'].includes(extension)?'jpeg':extension;
 // An available catalog card can carry a verified image format different from
 // its name. No other suffix family or unindexed local import is relaxed.
 if(format!==undefined&&format!==named&&!(STILL_FORMATS.has(format)&&STILL_FORMATS.has(named)))return null;
 const kind=format??named;
 if(kind==='jpeg'&&b[0]===255&&b[1]===216&&b[2]===255)return 'image/jpeg';
 if(kind==='png'&&b.subarray(0,8).equals(Buffer.from('89504e470d0a1a0a','hex')))return 'image/png';
 if(kind==='gif'&&['GIF87a','GIF89a'].includes(b.toString('ascii',0,6)))return 'image/gif';
 if(kind==='webp'&&b.toString('ascii',0,4)==='RIFF'&&b.toString('ascii',8,12)==='WEBP')return 'image/webp';
 if(kind==='mp4'&&b.toString('ascii',4,8)==='ftyp')return 'video/mp4';
 if(kind==='webm'&&b.subarray(0,4).equals(Buffer.from('1a45dfa3','hex')))return 'video/webm';
 return null;
}
function range(header,size){
 if(!header)return null;
 const m=/^bytes=(\d*)-(\d*)$/.exec(header);if(!m||(!m[1]&&!m[2])||size<1)return false;
 const a=m[1]?Number(m[1]):Math.max(0,size-Number(m[2]));
 const b=m[1]&&m[2]?Math.min(Number(m[2]),size-1):size-1;
 return Number.isSafeInteger(a)&&Number.isSafeInteger(b)&&a<=b&&a<size?[a,b]:false;
}
module.exports={allowed,record,validItemMetadataRequest,translateImport,previewMime,range};
