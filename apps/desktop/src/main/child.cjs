'use strict';
const {spawn}=require('node:child_process');
const readline=require('node:readline');

const MAX_REQUEST=1024*1024, MAX_STARTUP_STDERR=16*1024;
const IMPORT_PHASES=new Set(['starting','hashing','copying','verifying','validating','saving','finished']);
const IMPORT_BYTE_PHASES=new Set(['hashing','copying','verifying']);
function publicImportProgress(value,total){
 if(!value||typeof value!=='object'||Array.isArray(value))return null;
 const {phase,file_index,total_files,completed_files,bytes_done,bytes_total}=value;
 if(!IMPORT_PHASES.has(phase)||total_files!==total||!Number.isSafeInteger(file_index)||file_index<0||file_index>=total||
    completed_files!==file_index+(phase==='finished'?1:0))return null;
 const data={phase,file_index,total_files,completed_files};
 if(bytes_done!==undefined||bytes_total!==undefined){
  if(!IMPORT_BYTE_PHASES.has(phase)||!Number.isSafeInteger(bytes_done)||!Number.isSafeInteger(bytes_total)||
     bytes_done<0||bytes_total<0||bytes_done>bytes_total)return null;
  Object.assign(data,{bytes_done,bytes_total});
 }
 // Never forward arbitrary properties from a child frame (paths, names, etc.).
 return data;
}
function publicSourceProgress(value,lastAttempted){
 if(!value||typeof value!=='object'||Array.isArray(value))return null;
 const {phase,attempted,source_count,source_index,source_attempted,source_total}=value;
 if((phase!=='discovering'&&phase!=='indexing')||!Number.isSafeInteger(attempted)||attempted<lastAttempted)return null;
 const data={phase,attempted};
 if(source_count===undefined)
  return [source_index,source_attempted,source_total].every(part=>part===undefined)?data:null;
 if(!Number.isSafeInteger(source_count)||source_count<0)return null;
 data.source_count=source_count;
 if(source_count===0)
  return phase==='discovering'&&[source_index,source_attempted,source_total].every(part=>part===undefined)?data:null;
 if(!Number.isSafeInteger(source_index)||source_index<1||source_index>source_count)return null;
 data.source_index=source_index;
 if(phase==='discovering')return source_attempted===undefined&&source_total===undefined?data:null;
 if(!Number.isSafeInteger(source_attempted)||!Number.isSafeInteger(source_total)||
    source_attempted<0||source_attempted>source_total||source_attempted>attempted)return null;
 return {...data,source_attempted,source_total};
}
const startupMessages=Object.freeze({
 library_not_found:'Библиотека не найдена. Проверьте, что её папка доступна.',
 incompatible_format:'Эта папка не содержит совместимую библиотеку RefShelf.',
 newer_schema:'Для этой библиотеки нужна более новая версия RefShelf.',
 unsupported_schema:'Эта версия RefShelf не поддерживает формат каталога.',
 invalid_catalog:'Каталог не удаётся прочитать. Не меняйте файлы библиотеки.',
 integrity_failed:'Проверка каталога не прошла. Не меняйте файлы библиотеки.',
 recovery_required:'Каталогу требуется восстановление. Сохраните базу и журнал вместе; восстановление выполняется в новую папку.',
 access_denied:'Не удалось получить доступ к библиотеке.',
 busy:'Библиотека занята. Попробуйте открыть её снова.',
 storage_error:'Устройство с библиотекой не отвечает или возникла ошибка чтения.',
 no_space:'На диске недостаточно места.',
});
const reconnectMessage='Откройте библиотеку заново и проверьте результат прерванной операции. Она не будет повторена автоматически.';
const disconnected=()=>new CoreError('core_disconnected','Связь с библиотекой потеряна. '+reconnectMessage);
class CoreError extends Error {
 constructor(code,message){super(message);this.code=code;}
}
function safeCatalogError(code){
 return typeof code==='string'&&Object.hasOwn(startupMessages,code)?new CoreError(code,startupMessages[code]):null;
}
function safeStartupError(buffer){
 if(buffer.length>MAX_STARTUP_STDERR)return disconnected();
 try{
  const {error}=JSON.parse(buffer.toString('utf8'));
  return safeCatalogError(error?.code)??disconnected();
 }catch{return disconnected();}
}
function publicIssue(error){
 const code=typeof error?.code==='string'&&/^[a-z][a-z0-9_]{0,62}$/.test(error.code)?error.code:'desktop_error';
 return {code,message:typeof error?.message==='string'?error.message.slice(0,2000):'Не удалось выполнить операцию.'};
}
class Core {
 constructor(exe,folder,notify,lost=()=>{},{spawn:spawnCore=spawn}={}){
  this.seq=0;this.pending=new Map();this.closed=false;this.ready=false;this.lost=lost;
  const child=this.child=spawnCore(exe,['serve',folder],{shell:false,windowsHide:true,stdio:['pipe','pipe','pipe']});
  let stderr=Buffer.alloc(0),overflow=false;
  child.stderr.on('data',chunk=>{
   if(this.ready||overflow)return;
   if(stderr.length+chunk.length>MAX_STARTUP_STDERR){stderr=Buffer.alloc(0);overflow=true;return;}
   stderr=Buffer.concat([stderr,chunk]);
  });
  this.lines=readline.createInterface({input:child.stdout,crlfDelay:Infinity});
  this.lines.on('line',line=>{
   if(this.closed)return;
   let m;try{m=JSON.parse(line)}catch{}
   if(!m||typeof m!=='object')return this.fail(new CoreError('core_protocol','Ответ RefShelf повреждён. '+reconnectMessage));
   if(m.event==='catalog.changed'){
    if(Number.isSafeInteger(m.data?.catalog_revision)&&m.data.catalog_revision>=0)notify(m.data);
    return;
   }
   const p=this.pending.get(m.id);if(!p)return;
   if(m.event==='source.progress'){
    if(p.sourceProgress){
     const data=publicSourceProgress(m.data,p.lastAttempted);
     if(data){p.lastAttempted=data.attempted;p.sourceProgress(data);}
    }
    return;
   }
   if(m.event==='import.progress'){
    if(p.importProgress){
     const data=publicImportProgress(m.data,p.importTotal);
     if(data)p.importProgress(data);
    }
    return;
   }
   if(m.error&&typeof m.error.code==='string'&&typeof m.error.message==='string'){
    this.pending.delete(m.id);clearTimeout(p.timer);p.reject(new CoreError(m.error.code,m.error.message));
   }else if(Object.hasOwn(m,'result')){
    this.pending.delete(m.id);clearTimeout(p.timer);p.resolve(m.result);
   }else this.fail(new CoreError('core_protocol','Ответ RefShelf неполный. '+reconnectMessage));
  });
  child.on('error',()=>this.fail(disconnected()));
  child.on('close',()=>this.fail(!this.ready&&!overflow?safeStartupError(stderr):disconnected()));
  const pipeError=()=>{if(this.ready)this.fail(disconnected());};
  // At startup wait for close/stderr (or the bounded handshake), not an early EPIPE.
  child.stdin.on('error',pipeError);
  child.stdout.on('error',pipeError);
  child.stderr.on('error',pipeError);
 }
 request(method,params={},options={}){
  if(this.closed)return Promise.reject(this.reason);
  if(this.pending.size>=512)return Promise.reject(new CoreError('busy','Слишком много запросов к библиотеке.'));
  const id=String(++this.seq),frame=JSON.stringify({id,method,params})+'\n';
  if(Buffer.byteLength(frame)>MAX_REQUEST)return Promise.reject(new CoreError('request_too_large','Запрос превышает 1 МиБ.'));
  return new Promise((resolve,reject)=>{
   const p={resolve,reject};this.pending.set(id,p);
   if(method==='item.import'&&params.progress===true&&typeof options.importProgress==='function'&&
      Number.isSafeInteger(options.importTotal)&&options.importTotal>0&&options.importTotal<=512){
    p.importProgress=options.importProgress;p.importTotal=options.importTotal;
   }
   if(method==='source.scan'&&params.progress===true&&typeof options.sourceProgress==='function'){
    p.sourceProgress=options.sourceProgress;p.lastAttempted=0;
   }
   // Only the handshake and an idle-only health check use this bound.
   // In particular, a full-video import must not be killed by a short generic timeout.
   if(options.timeoutMs>0){
    p.timer=setTimeout(()=>this.fail(new CoreError('core_timeout','Библиотека не ответила вовремя. '+reconnectMessage)),options.timeoutMs);
    p.timer.unref();
   }
   this.child.stdin.write(frame,'utf8',e=>{if(e&&this.ready)this.fail(disconnected());});
  });
 }
 fail(reason){
  if(this.closed)return;
  this.stop(reason);
  this.lost(reason);
 }
 stop(reason=disconnected()){
  if(this.closed)return;this.closed=true;this.reason=reason;
  this.lines.close();this.child.stdin.destroy();this.child.kill();
  for(const p of this.pending.values()){clearTimeout(p.timer);p.reject(reason);}
  this.pending.clear();
 }
}
module.exports={Core,CoreError,publicIssue,safeStartupError,safeCatalogError};
