'use strict';
const {app,BrowserWindow,dialog,ipcMain,nativeImage,protocol,session,shell}=require('electron');
const {randomUUID}=require('node:crypto');
const path=require('node:path');
const fs=require('node:fs/promises');
const {Readable}=require('node:stream');
const {execFile}=require('node:child_process');
const {promisify}=require('node:util');
const exec=promisify(execFile);
const {allowed,record,validItemMetadataRequest,previewMime,range}=require('./policy.cjs');
const {ImportGrants}=require('./import-grants.cjs');
const {Core,CoreError,publicIssue,safeStartupError,safeCatalogError}=require('./child.cjs');
const {Exchange}=require('./exchange.cjs');
const {openOriginal}=require('./open-original.cjs');
const {Thumbnails,ThumbnailWorkerPool}=require('./thumbnails.cjs');
const {readLastLibrary,rememberLastLibrary}=require('./last-library.cjs');
const APP_ORIGIN='refshelf://app',THUMB_CONNECT='rs-media://local/thumb/';
protocol.registerSchemesAsPrivileged(['refshelf','rs-media'].map(scheme=>({scheme,privileges:{
 standard:true,secure:true,stream:true,supportFetchAPI:true,...(scheme==='rs-media'?{corsEnabled:true}:{}),
}})));
if(process.platform==='win32'){
 app.setAppUserModelId('org.refshelf.RefShelf');
 // Keep profiles created under the old package name; honor explicit test/portable profiles.
 if(!app.commandLine.hasSwitch('user-data-dir')){
  const legacy=path.join(app.getPath('appData'),'refshelf-desktop');
  if(require('node:fs').existsSync(legacy))app.setPath('userData',legacy);
 }
}
if(process.platform==='linux'&&app.commandLine.hasSwitch('user-data-dir')){
 const custom=app.commandLine.getSwitchValue('user-data-dir');
 if(path.isAbsolute(custom))app.setPath('userData',custom);
}
const entry=APP_ORIGIN+'/index.html';
const dist=path.resolve(__dirname,'../../dist');
const preload=path.resolve(__dirname,'../preload/index.cjs');
const cliName=process.platform==='win32'?'refshelf.exe':'refshelf';
const exe=app.isPackaged?path.join(process.resourcesPath,cliName):path.resolve(__dirname,'../../../..','target','debug',cliName);
const CSP=`default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' rs-media: data: blob:; media-src rs-media:; font-src 'self'; connect-src 'self' ${THUMB_CONNECT}; object-src 'none'; base-uri 'none'; frame-src 'none'; form-action 'none'`;
const types={'.html':'text/html; charset=utf-8','.css':'text/css','.js':'text/javascript','.svg':'image/svg+xml','.woff2':'font/woff2','.png':'image/png'};
const HANDSHAKE_TIMEOUT=12000, HEALTH_TIMEOUT=12000;
let win,core,openingCore,approvedLibrary,connectionProblem,connectionGeneration=0,selecting=false,mutating=0,dialogOpen=false,timer,polling=false,shuttingDown=false,restoreAttempted=false;
const startupMessages=Object.freeze({
 incomplete:'В папке RefShelf не хватает файлов приложения. Распакуйте весь архив в новую папку и запустите RefShelf оттуда.',
 startup:'Не удалось запустить окно RefShelf. Попробуйте заново распаковать весь архив в отдельную папку.',
 renderer:'Окно RefShelf неожиданно остановилось. Откройте приложение снова и проверьте результат незавершённых операций: они не повторятся автоматически.',
});
const files=new ImportGrants(),previews=new Map(),byItem=new Map(),streams=new Set(),reviewStreams=new Set();
let fallbackDragIcon,runningImport,sourceJob;
function dragFileIcon(){
 if(fallbackDragIcon)return fallbackDragIcon;
 const width=32,height=32,bitmap=Buffer.alloc(width*height*4);
 for(let y=4;y<28;y++)for(let x=6;x<26;x++){
  if(y<10&&x>19+y-4)continue;
  const i=(y*width+x)*4,edge=x===6||x===25||y===4||y===27,mark=y>=15&&y<=22&&x>=10&&x<22&&(y-15)%3===0;
  bitmap[i]=edge?175:mark?130:239;bitmap[i+1]=edge?134:mark?109:243;
  bitmap[i+2]=edge?92:mark?89:249;bitmap[i+3]=255;
 }
 fallbackDragIcon=nativeImage.createFromBitmap(bitmap,{width,height});return fallbackDragIcon;
}
async function dragIcon(file){
 const fallback=dragFileIcon();
 if(!/\.(?:jpe?g|jfif|png|gif|webp|hei[cf])$/iu.test(file))return fallback;
 let timer;
 try{
  const conventional=file.replace(/^\\\\\?\\/u,'');
  const image=await Promise.race([
   nativeImage.createThumbnailFromPath(conventional,{width:64,height:64}),
   new Promise(resolve=>{timer=setTimeout(()=>resolve(null),300);})
  ]);
  if(!image||image.isEmpty())return fallback;
  const {width,height}=image.getSize(),scale=Math.min(1,64/width,64/height);
  return scale<1?image.resize({width:Math.max(1,Math.round(width*scale)),height:Math.max(1,Math.round(height*scale))}):image;
 }catch{return fallback;}finally{clearTimeout(timer);}
}
const exchange=new Exchange(exe,files,active,undefined,dragIcon);
const thumbnailWorkers=new ThumbnailWorkerPool(exe);
const thumbnails=new Thumbnails({
 current:client=>client===core&&!client.closed,
 decode:(file,size,signal)=>thumbnailWorkers.decode(file,size,signal),
});
function assertFrame(ev){if(shuttingDown||!win||win.isDestroyed()||ev.sender!==win.webContents||!ev.senderFrame||ev.senderFrame!==win.webContents.mainFrame||ev.senderFrame.url!==entry)throw Error('Untrusted window');}
function clipboardClient(){if(!win?.isFocused())throw Error('Clipboard requires the active window');return active();}
function active(){
 if(selecting)throw new CoreError('busy','Дождитесь открытия библиотеки.');
 if(!core||core.closed)throw connectionProblem??new CoreError('library_not_open','Сначала откройте библиотеку.');
 return core;
}
async function clearSession(){
 runningImport=null;sourceJob=null;
 thumbnails.reset();thumbnailWorkers.reset();files.clear();previews.clear();byItem.clear();
 for(const stream of streams)stream.destroy();
 streams.clear();reviewStreams.clear();
 await exchange.clear();
}
async function closeLibrary(keepApproval=false){
 const previous=core,candidate=openingCore;
 core=null;openingCore=null;if(!keepApproval)approvedLibrary=null;connectionProblem=null;
 previous?.stop();if(candidate&&candidate!==previous)candidate.stop();
 await clearSession();
}
async function hasPackageLayout(){
 try{
  const required=[path.join(dist,'index.html'),preload,exe];
  const found=await Promise.all(required.map(file=>fs.lstat(file)));
  return found.every(file=>file.isFile()&&!file.isSymbolicLink()&&file.size>0);
 }catch{return false;}
}
async function closeWithError(kind){
 if(shuttingDown)return;
 shuttingDown=true;clearInterval(timer);
 let deadline;
 try{
  await Promise.race([closeLibrary().catch(()=>{}),new Promise(resolve=>{deadline=setTimeout(resolve,1200);})]);
 }finally{clearTimeout(deadline);}
 // Diagnostics are constant product instructions, never an exception path or stderr.
 try{dialog.showErrorBox('RefShelf',startupMessages[kind]);}catch{}finally{app.quit();}
}
function disconnected(client,reason){
 if(core!==client)return; // An old process cannot invalidate a new generation.
 core=null;connectionProblem=reason;
 void clearSession().catch(()=>{});
 if(win&&!win.isDestroyed()&&!win.webContents.isDestroyed())win.webContents.send('rs:connection-lost',{...publicIssue(reason),generation:connectionGeneration});
}
function libraryChanged(){
 return new CoreError('library_changed','По прежнему пути находится другая библиотека. Выберите её папку вручную.');
}
async function outcome(action){
 try{return {ok:true,value:await action()};}
 catch(error){return {ok:false,error:publicIssue(error)};}
}
async function asset(req){
 try{const u=new URL(req.url);if(req.method!=='GET'||u.host!=='app')return new Response(null,{status:404});
 const rel=decodeURIComponent(u.pathname).slice(1);
 if(rel!=='index.html'&&!/^assets\/[A-Za-z0-9._-]+$/.test(rel))return new Response(null,{status:404});
 const mime=types[path.extname(rel)];if(!mime)return new Response(null,{status:404});
 const body=await fs.readFile(path.join(dist,rel));
 return new Response(body,{headers:{'Content-Type':mime,'Content-Security-Policy':CSP,'X-Content-Type-Options':'nosniff'}});
 }catch{return new Response(null,{status:404});}
}
async function preview(req){
 let file;
 try{
  const u=new URL(req.url),token=u.pathname.slice(1),id=previews.get(token),client=core;
  if(u.host!=='local'||!['GET','HEAD'].includes(req.method)||!client||client.closed)return new Response(null,{status:404});
  if(token.startsWith('thumb/')){
   const origin=req.headers.get('origin');
   if(u.protocol!=='rs-media:'||u.username||u.password||u.search||u.hash||
      !/^thumb\/[\da-f]{8}-(?:[\da-f]{4}-){3}[\da-f]{12}$/u.test(token)||
      (origin!==null&&origin!==APP_ORIGIN))return new Response(null,{status:404});
   const ticket=token.slice(6);
   if(!thumbnails.has(ticket)||req.method==='HEAD'&&thumbnails.managed(ticket))return new Response(null,{status:404});
   const bytes=await thumbnails.get(ticket,req.signal);
   const current=client===core&&thumbnails.has(ticket);
   if(req.method==='GET')thumbnails.retire(ticket);
   if(!bytes||!current)return new Response(null,{status:404});
   return new Response(req.method==='HEAD'?null:bytes,{headers:{
    'Content-Type':'image/png','Content-Length':String(bytes.length),'X-Content-Type-Options':'nosniff',
    'Content-Security-Policy':"default-src 'none'; sandbox",'Cache-Control':'no-store',
    ...(origin===APP_ORIGIN?{'Access-Control-Allow-Origin':APP_ORIGIN}:{}),Vary:'Origin',
   }});
  }
  const picked=files.get(token);
  if((!id&&!picked)||(picked&&runningImport))return new Response(null,{status:404});
  const source=picked?null:await client.request('item.preview',{id});
  const filePath=picked||source?.path;
  if(client!==core||!path.isAbsolute(filePath))return new Response(null,{status:404});
  file=picked?await files.openPreview(token):await fs.open(filePath,'r');
  if(picked&&runningImport)return new Response(null,{status:404});
  const stat=await file.stat();if(!stat.isFile()||stat.size<1)throw Error();
  const buf=Buffer.alloc(16);const {bytesRead}=await file.read(buf,0,16,0);
  const mime=previewMime(filePath,buf.subarray(0,bytesRead),source?.format);
  if(!mime||client!==core||(picked&&(runningImport||!files.has(token))))return new Response(null,{status:415});
  const slice=range(req.headers.get('range'),stat.size);
  if(slice===false)return new Response(null,{status:416,headers:{'Content-Range':'bytes */'+stat.size}});
  const [start,end]=slice||[0,stat.size-1];
  const headers={'Content-Type':mime,'Content-Length':String(end-start+1),'Accept-Ranges':'bytes','X-Content-Type-Options':'nosniff','Content-Security-Policy':"default-src 'none'; sandbox",'Cache-Control':'no-store'};
  if(slice)headers['Content-Range']='bytes '+start+'-'+end+'/'+stat.size;
  if(req.method==='HEAD')return new Response(null,{status:slice?206:200,headers});
  const stream=file.createReadStream({start,end,autoClose:true});file=null;
  streams.add(stream);if(picked)reviewStreams.add(stream);
  stream.once('close',()=>{streams.delete(stream);reviewStreams.delete(stream);});
  return new Response(Readable.toWeb(stream),{status:slice?206:200,headers});
 }catch{return new Response(null,{status:404});}finally{if(file)await file.close().catch(()=>{});}
}
function invalidLibraryAction(){
 return new CoreError('invalid_library_action','Недопустимое действие с библиотекой.');
}
function checkLibraryIdle(){
 if(selecting||mutating||dialogOpen||exchange.dragging)
  throw new CoreError('busy','Дождитесь завершения текущей операции.');
}
async function chooseLibrary(options){
 if(!record(options)||Object.keys(options).length!==1||!['open','new','reopen'].includes(options.mode))throw invalidLibraryAction();
 restoreAttempted=true;
 return switchLibrary(async owner=>{
  const reopening=options.mode==='reopen';
  if(reopening){
   if(!approvedLibrary||core)
    throw new CoreError('library_reopen_unavailable','Нет отключённой библиотеки для повторного открытия.');
   return {directory:approvedLibrary.directory,prior:approvedLibrary};
  }
  const r=await dialog.showOpenDialog(owner,{title:options.mode==='new'?'Выберите пустую папку для новой библиотеки':'Откройте библиотеку RefShelf',properties:['openDirectory',...(options.mode==='new'?['createDirectory']:[])]});
  if(shuttingDown||r.canceled||r.filePaths.length!==1)return null;
  const directory=r.filePaths[0];
  if(options.mode==='new'){
   try{await exec(exe,['library','init',directory,'--json'],{windowsHide:true,maxBuffer:1024*1024});}
   catch(error){throw safeStartupError(Buffer.from(typeof error?.stderr==='string'?error.stderr.slice(0,16385):''));}
  }
  return {directory,remember:true};
 });
}
async function restoreLibrary(...args){
 if(args.length)throw invalidLibraryAction();
 if(restoreAttempted||core)return null;
 restoreAttempted=true;
 try{
  return await switchLibrary(async()=>{
   const prior=await readLastLibrary(app.getPath('userData'));
   return prior?{directory:prior.directory,prior}:null;
  });
 }catch{return null;} // Unavailable/changed last library simply returns to the chooser.
}
async function leaveLibrary(...args){
 if(args.length)throw invalidLibraryAction();
 checkLibraryIdle();
 if(files.size)throw new CoreError('busy','Сначала завершите импорт или закройте его окно.');
 restoreAttempted=true;selecting=true;
 try{
  await closeLibrary(true);
  return {canReturn:!!approvedLibrary,connection_generation:connectionGeneration};
 }finally{selecting=false;}
}
async function switchLibrary(select){
 checkLibraryIdle();
 const owner=win;
 selecting=true;let next;
 try{
  const selection=await select(owner);if(!selection)return null;
  const {directory:dir,prior,remember}=selection;
  if(shuttingDown||win!==owner||owner.isDestroyed())return null;
  openingCore=next=new Core(exe,dir,data=>{
   if(core===next&&win===owner&&!owner.isDestroyed()&&!owner.webContents.isDestroyed()){
    thumbnails.invalidate();owner.webContents.send('rs:changed',data);
   }
  },reason=>disconnected(next,reason));
  const timeout={timeoutMs:HANDSHAKE_TIMEOUT};
  const handshake=async method=>{
   try{return await next.request(method,{},timeout);}
   catch(error){
    if(['core_protocol','core_timeout','core_disconnected'].includes(error?.code))throw error;
    throw safeCatalogError(error?.code)??new CoreError('core_protocol','Не удалось открыть библиотеку.');
   }
  };
  const version=await handshake('protocol.info');
  if(version?.version!==1)throw new CoreError('core_protocol','Несовместимая версия протокола библиотеки.');
  const info=await handshake('library.info');
  if(typeof info?.library_id!=='string'||!info.library_id||!Number.isSafeInteger(info.catalog_revision)||info.catalog_revision<0)
   throw new CoreError('core_protocol','Библиотека вернула неполные данные.');
  if(prior&&prior.id!==info.library_id)throw libraryChanged();
  if(shuttingDown||win!==owner||owner.isDestroyed()||next.closed)throw next.reason??new CoreError('core_disconnected','Библиотека не открылась.');
  await clearSession();
  if(shuttingDown||win!==owner||owner.isDestroyed()||next.closed)throw next.reason??new CoreError('core_disconnected','Библиотека не открылась.');
  const previous=core;
  core=next;next.ready=true;connectionProblem=null;approvedLibrary={directory:dir,id:info.library_id};connectionGeneration++;
  previous?.stop();
  if(remember)try{await rememberLastLibrary(app.getPath('userData'),approvedLibrary);}catch{}
  return {...info,id:info.library_id,connection_generation:connectionGeneration};
 }finally{if(openingCore===next)openingCore=null;if(next&&next!==core)next.stop();selecting=false;}
}
async function chooseFiles(){
 const client=active();if(dialogOpen)throw Error('Диалог уже открыт');dialogOpen=true;
 try{const r=await dialog.showOpenDialog(win,{title:'Импорт медиа',properties:['openFile','multiSelections'],filters:[{name:'Медиа',extensions:['jpeg','jpg','jfif','png','gif','webp','heic','heif','mp4','webm']}]});
 if(client!==core||r.canceled)return [];
 if(r.filePaths.length>512||files.size+r.filePaths.length>8192)throw Error('Слишком много файлов; откройте библиотеку заново.');
 return await files.pick(r.filePaths,{valid:()=>client===core});
 }finally{dialogOpen=false;}
}
async function openOriginalItem(input){
 if(!record(input)||Object.keys(input).some(k=>k!=='id'&&k!=='action')||typeof input.id!=='string'||!input.id||input.id.length>128||!['reveal','default','custom'].includes(input.action))throw new CoreError('invalid_params','Недопустимая команда открытия файла.');
 const client=active(),owner=win;
 if(dialogOpen||mutating||!owner?.isFocused())throw new CoreError('busy','Дождитесь завершения текущего действия.');
 dialogOpen=true;
 try{
  let pickedExe;
  if(input.action==='custom'){
   const picked=await dialog.showOpenDialog(owner,process.platform==='win32'?{title:'Выберите приложение (EXE)',properties:['openFile'],filters:[{name:'Приложения Windows',extensions:['exe']}]}:{title:'Выберите исполняемый файл приложения',properties:['openFile']});
   if(picked.canceled)return {cancelled:true};
   if(picked.filePaths.length!==1)throw new CoreError('invalid_params','Выберите одно приложение.');
   pickedExe=picked.filePaths[0];
  }
  if(core!==client||win!==owner||owner.isDestroyed())throw new CoreError('library_changed','Библиотека изменилась. Выберите файл заново.');
  await exchange.withOriginal(client,input.id,(original,assertCurrent)=>openOriginal({shell,assertCurrent},input.action,original,pickedExe));
  return {cancelled:false};
 }catch(error){
  if(core!==client)throw connectionProblem??libraryChanged();
  if(error instanceof CoreError)throw error;
  throw new CoreError('open_original_failed','Не удалось открыть оригинал. Файл может быть недоступен или выбранное приложение не поддерживает его.');
 }finally{dialogOpen=false;}
}
function sourceInput(input,optional){
 if(!record(input))throw new CoreError('invalid_params','Недопустимый запрос к подключённой папке.');
 const keys=Object.keys(input);
 if(optional&&keys.length===0)return {};
 if(keys.length!==1||keys[0]!=='id'||typeof input.id!=='string'||!input.id||input.id.length>128||
    Buffer.byteLength(input.id,'utf8')>128||input.id.includes('\0'))
  throw new CoreError('invalid_params','Выберите подключённую папку.');
 return {id:input.id};
}
async function withSourceMutation(action){
 const client=active(),owner=win;
 checkLibraryIdle();
 if(!owner?.isFocused())throw new CoreError('busy','Переключитесь на окно RefShelf.');
 const job={client,owner};
 sourceJob=job;mutating++;
 const current=()=>{
  if(sourceJob!==job||client!==core||owner!==win||owner.isDestroyed()||client.closed)
   throw connectionProblem??libraryChanged();
 };
 try{
  const result=await action(client,owner,current);
  current();return result;
 }finally{if(sourceJob===job)sourceJob=null;mutating--;}
}
async function listSources(...args){
 if(args.length)throw new CoreError('invalid_params','Недопустимый запрос к подключённым папкам.');
 const client=active(),rows=await client.request('source.list',{});
 if(client!==core)throw connectionProblem??libraryChanged();
 return rows;
}
async function connectSource(...args){
 if(args.length)throw new CoreError('invalid_params','Выберите папку через системный диалог.');
 return withSourceMutation(async(client,owner,current)=>{
  dialogOpen=true;
  try{
   const {canceled,filePaths}=await dialog.showOpenDialog(owner,{title:'Подключить папку',properties:['openDirectory']});
   current();
   if(canceled)return null;
   if(filePaths.length!==1||!path.isAbsolute(filePaths[0]))
    throw new CoreError('invalid_params','Выберите одну папку.');
   return await client.request('source.add',{path:filePaths[0]});
  }finally{dialogOpen=false;}
 });
}
async function scanSources(input,id){
 const filter=sourceInput(input,true);
 if(typeof id!=='string'||!/^[1-9]\d{0,14}$/u.test(id))
  throw new CoreError('invalid_params','Недопустимый запрос сканирования.');
 return withSourceMutation((client,owner,current)=>client.request('source.scan',{...filter,progress:true},{
  sourceProgress:data=>{
   try{current();if(!owner.webContents.isDestroyed())owner.webContents.send('rs:source-progress',{id,data});}catch{}
  },
 }));
}
async function disconnectSource(input){
 const params=sourceInput(input,false);
 return withSourceMutation(async(client,owner,current)=>{
  const rows=await client.request('source.list',{});
  current();
  const source=rows.find(row=>row.id===params.id);
  if(!source)throw new CoreError('invalid_params','Эта папка больше не подключена.');
  dialogOpen=true;
  try{
   const {response}=await dialog.showMessageBox(owner,{type:'warning',title:'Отключить папку?',
    message:'Оригиналы останутся на диске.',
    detail:source.path+'\n\nКарточки без других доступных копий могут исчезнуть из выдачи. Их метаданные сохранятся.',
    buttons:['Отмена','Отключить'],defaultId:0,cancelId:0,noLink:true});
   current();
   if(response!==1)return {cancelled:true};
   await client.request('source.remove',params);
   return {cancelled:false};
  }finally{dialogOpen=false;}
 });
}
function isWrite(method){
 return method==='notification.read'||method==='notification.read_all'||method==='item.edit_many'||/\.(?:import|trash|assign|edit|rename|create|update|delete)$/.test(method);
}
async function request(method,params,progressId){
 if(progressId!==undefined&&(method!=='item.import'||typeof progressId!=='string'||!/^[1-9]\d{0,14}$/u.test(progressId)))
  throw Error('Недопустимый запрос прогресса.');
 if(!allowed.has(method)||!record(params))throw Error('Недопустимый запрос');
 if(process.platform==='linux'&&(method==='item.rename'||method==='item.trash'))
  throw new CoreError('unsupported_platform','Physical file rename and recycling are disabled in the Linux preview.');
 const client=active(),write=isWrite(method);
 if(sourceJob&&write)throw new CoreError('busy','Дождитесь завершения операции с подключённой папкой.');
 if((method==='item.metadata'||method==='item.edit_many')&&!validItemMetadataRequest(method,params))
  throw new CoreError('invalid_params','Недопустимый запрос к метаданным карточек.');
 if(method==='item.thumbnail')return thumbnails.grant(client,params);
 if(method==='item.preview'){
   if(typeof params.id!=='string'||params.id.length>128||!params.id)throw Error('Invalid item ID');
   const {media_type}=await client.request(method,{id:params.id});if(client!==core)throw Error('Library changed');
   let token=byItem.get(params.id);if(!token){token=randomUUID();byItem.set(params.id,token);previews.set(token,params.id);}
   return {url:'rs-media://local/'+token,media_type};
 }
 if(method==='item.import'&&runningImport)throw new CoreError('busy','Импорт уже выполняется.');
 const importing=method==='item.import'?files.begin(params):null;
 const job=importing?{client,owner:win,id:progressId}:null;
 if(job){
  runningImport=job;
  // Do not let a review stream compete with the copy from the same drive.
  for(const stream of reviewStreams)stream.destroy();
 }
 if(importing)params=progressId===undefined?importing.params:{...importing.params,progress:true};
 if(write)mutating++;
 try{
  if(method==='item.trash'){
   if(dialogOpen||!Array.isArray(params.ids)||!params.ids.length||params.ids.length>512||params.ids.some(i=>typeof i!=='string'))throw Error('Недопустимый выбор');
   const ids=[...new Set(params.ids)];dialogOpen=true;
   try{const {response}=await dialog.showMessageBox(win,{type:'warning',title:'Корзина Windows',message:'Переместить выбранные файлы в системную корзину?',detail:'Карточек: '+ids.length+'. Если файл находится в подключённой папке, в корзину попадёт внешний оригинал.',buttons:['Отмена','В корзину'],defaultId:0,cancelId:0,noLink:true});
   if(response!==1)throw Error('Операция отменена');}finally{dialogOpen=false;}
   params={ids};
  }
  if(client!==core)throw connectionProblem??libraryChanged();
  const progress=job?.id===undefined?undefined:{
   importTotal:importing.handles.length,
   importProgress:data=>{
    if(runningImport!==job||client!==core||win!==job.owner||job.owner.isDestroyed()||job.owner.webContents.isDestroyed())return;
    try{job.owner.webContents.send('rs:import-progress',{id:job.id,data});}catch{}
   },
  };
  const result=await client.request(method,params,progress);
  if(client!==core)throw connectionProblem??libraryChanged();
  if(method==='library.info'&&result?.library_id!==approvedLibrary?.id){
   const reason=libraryChanged();client.fail(reason);throw reason;
  }
  return importing?files.finish(importing,result):result;
 }finally{
  if(runningImport===job)runningImport=null;
  if(importing)files.unlock(importing);if(write)mutating--;
 }
}
function openWindow(){
 const owner=win=new BrowserWindow({width:1320,height:850,minWidth:720,minHeight:520,autoHideMenuBar:true,backgroundColor:'#17191c',title:'RefShelf',icon:path.resolve(__dirname,'../../assets/refshelf.png'),webPreferences:{preload,contextIsolation:true,nodeIntegration:false,sandbox:true,webSecurity:true,webviewTag:false,allowRunningInsecureContent:false}});
 owner.removeMenu();owner.webContents.setWindowOpenHandler(()=>({action:'deny'}));owner.webContents.on('will-navigate',e=>e.preventDefault());owner.webContents.on('will-attach-webview',e=>e.preventDefault());
 owner.on('closed',()=>{
  if(win!==owner)return;
  win=null;void closeLibrary().catch(()=>{});
 });
 owner.webContents.on('render-process-gone',(_event,details)=>{
  if(win===owner&&!owner.isDestroyed()&&details.reason!=='clean-exit')void closeWithError('renderer');
 });
 Promise.resolve(owner.loadURL(entry)).catch(()=>{
  if(win===owner&&!owner.isDestroyed())void closeWithError('startup');
 });
 return owner;
}
void app.whenReady().then(async()=>{
 if(app.isPackaged&&!await hasPackageLayout()){await closeWithError('incomplete');return;}
 if(shuttingDown)return;
 session.defaultSession.setPermissionRequestHandler((_w,_p,cb)=>cb(false));session.defaultSession.setPermissionCheckHandler(()=>false);
 session.defaultSession.on('will-download',e=>e.preventDefault());
 protocol.handle('refshelf',asset);protocol.handle('rs-media',preview);
 for(const [ch,fn] of Object.entries({'rs:request':request,'rs:library':chooseLibrary,'rs:imports':chooseFiles,'rs:release-imports':handles=>files.release(handles),
   'rs:restore-library':restoreLibrary,'rs:leave-library':leaveLibrary,'rs:open-original':openOriginalItem,
  'rs:list-sources':listSources,'rs:connect-source':connectSource,'rs:scan-sources':scanSources,'rs:disconnect-source':disconnectSource,
  'rs:drop-paths':paths=>exchange.dropPaths(active(),paths),
  'rs:drop-begin':(name,size)=>exchange.begin(active(),name,size),
  'rs:drop-append':(token,position,data)=>exchange.append(active(),token,position,data),
  'rs:drop-finish':token=>exchange.finish(active(),token),
  'rs:drop-abort':token=>exchange.abort(token),
  'rs:paste-media':()=>exchange.paste(clipboardClient()),
  'rs:copy-media':params=>exchange.copy(clipboardClient(),params),
  'rs:prepare-media-drag':params=>exchange.prepare(active(),params)}))ipcMain.handle(ch,(ev,...args)=>{
   assertFrame(ev);
   return ['rs:request','rs:library','rs:restore-library','rs:leave-library','rs:open-original','rs:list-sources','rs:connect-source','rs:scan-sources','rs:disconnect-source'].includes(ch)?outcome(()=>fn(...args)):fn(...args);
 });
 ipcMain.on('rs:thumbnail-demand',(ev,input)=>{
  try{assertFrame(ev);thumbnails.updateDemand(active(),input);}catch{}
 });
 ipcMain.on('rs:start-media-drag',async(ev,token)=>{
  if(typeof token!=='string'||!/^[\da-f-]{36}$/iu.test(token))return;
  let result;
  try{
   assertFrame(ev);
   result=await exchange.drag(active(),{token},({files,icon})=>{
    if(!icon||icon.isEmpty())throw Error('Missing native drag preview');
    const originals=files.map(p=>p.replace(/^\\\\\?\\/u,''));
    ev.sender.startDrag({files:originals,icon});
   });
  }catch{result={started:false,failed:[{code:'drag_unavailable',message:'Не удалось начать перетаскивание.'}]};}
  if(!ev.sender.isDestroyed()&&ev.senderFrame===ev.sender.mainFrame)ev.reply('rs:drag-result',token,result);
 });
 openWindow();
 // Bound only an idle health probe, not long queued reads/imports.
 const unusable=new Set(['library_not_found','incompatible_format','newer_schema','unsupported_schema','invalid_catalog','integrity_failed','recovery_required']);
 timer=setInterval(async()=>{
  const client=core;
  if(polling||!client||client.closed||selecting||sourceJob||client.pending.size)return;
  polling=true;
  try{
   const info=await client.request('library.info',{}, {timeoutMs:HEALTH_TIMEOUT});
   if(core===client&&info?.library_id!==approvedLibrary?.id)client.fail(libraryChanged());
  }catch(error){if(core===client&&unusable.has(error?.code))client.fail(safeCatalogError(error.code));}
  finally{polling=false;}
 },1500);timer.unref();
}).catch(()=>closeWithError('startup'));
app.on('window-all-closed',()=>app.quit());
app.on('before-quit',()=>{shuttingDown=true;clearInterval(timer);});
app.on('will-quit',()=>{void closeLibrary().catch(()=>{});});
