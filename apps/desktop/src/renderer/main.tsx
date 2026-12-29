import React,{useCallback,useEffect,useLayoutEffect,useMemo,useRef,useState} from 'react';
import {createRoot} from 'react-dom/client';
import {FocusTarget,Gallery,Icon,IconButton,Media} from './Gallery';
import {api,call as request,Card,CatalogNotice,connectionProblem,ConnectionProblem,describeProblem,emptyQuery,endsConnection,ExchangeFailure,formatKind,Lib,LibraryMode,Page,Patch,Pick,Query,Search,SelectionCard,SelectionPage,size,Smart,Sort,StagedExchange,Tag} from './model';
import {InspectorTags,tagKey} from './InspectorTags';
import {TagFilterPopup,tagMatchShortcut} from './TagFilterPopup';
import {SmartRuleFields} from './SmartRuleFields';
import {ImportProgressPanel,makeImportRun,type ImportRun} from './ImportProgressPanel';
import {ConnectedSourcesDialog} from './ConnectedSourcesDialog';
import {ImportReviewFiles} from './ImportReviewFiles';
import {InspectorNote,type NoteDrafts} from './InspectorNote';
import {InspectorBulkNote,type BulkMetadata,type BulkEditResult} from './InspectorBulkNote';
import {tagDeletionPlan} from './tagDeletion';
import {physicalMoveAllowed,physicalSelectionAllowed} from './fileMoves';
import {ThumbnailContext,ThumbnailQueue,thumbnailSize} from './thumbnails';
import './RefShelf.css';

type Modal={title:string;kind:'name'|'preview'|'import'|'delete'|'manager'|'collectionAdd'|'notifications'|'sources'|'smartRule';smartTarget?:Smart;deleteEntity?:boolean;tagDependencies?:Smart[];path?:string;help?:string;initial?:string;nameAction?:(value:string)=>Promise<void>;card?:Card;ids?:string[];files?:Pick[];exchangeNotes?:string[];collection?:Tag;group?:'tag'|'collection'|'smart'};
type ImportReport={duplicate:Array<{id:string;index:number}>;failed:Array<{index:number;message:string;handle?:string;code?:string}>;added:number;promoted:number};
type SuspendedImport={modal:Modal;report:ImportReport;value:string;draftTags:string[];draftCollection:string;draftNewTags:string[];newCollectionName:string;fullVideoValidation:boolean};
type Menu={kind:'tags'|'filters'|'sort'|'view'|'item'|'entity';x:number;y:number;card?:Card;entity?:Tag;group?:'collection'|'smart';trigger?:HTMLElement};
const canMoveCard=(card:Card|undefined)=>physicalMoveAllowed(api?.platform,card);
const unknownError=(e:unknown)=>describeProblem(connectionProblem(e));
const stalePage=(e:unknown)=>connectionProblem(e).code==='stale_page';
const importFailureText=(failure:ImportReport['failed'][number])=>
 failure.code==='unsupported_media'&&failure.message.startsWith('QuickTime (MOV) is not supported')
  ?'Видео QuickTime (MOV) не поддерживается. Экспортируйте его в MP4: просто поменять расширение недостаточно.'
  :failure.message;
const pointerOnBackdrop=(event:React.MouseEvent<HTMLDialogElement>)=>{
 if(event.target!==event.currentTarget)return false;
 const rect=event.currentTarget.getBoundingClientRect();
 return event.clientX<rect.left||event.clientX>=rect.right||event.clientY<rect.top||event.clientY>=rect.bottom;
};
type Session={library:Lib;key:number;live:boolean};
type BulkPatch={favorite:boolean}|{note:string};
type BulkRead={ids:string[];revision:number;reload:number;metadata:BulkMetadata|null;error?:string};
const button=(caption:string,action:React.MouseEventHandler<HTMLButtonElement>,className='btn')=><button type="button" className={className} onClick={action}>{caption}</button>;
const countLabel=(n:number)=>n+' '+(n%10===1&&n%100!==11?'файл':[2,3,4].includes(n%10)&&![12,13,14].includes(n%100)?'файла':'файлов');
const rpcPage={limit:72,cursor:null};
const regularPages=(r:Search):Search=>({...r,next_page:r.next_page?{...r.next_page,limit:rpcPage.limit}:null,previous_page:r.previous_page?{...r.previous_page,limit:rpcPage.limit}:r.previous_page});
const prependPage=(current:Search|null,previous:Search):Search=>{
 if(!current)return previous;
 const ids=new Set(current.items.map(i=>i.id));
 return {...current,previous_page:previous.previous_page,items:[...previous.items.filter(i=>!ids.has(i.id)),...current.items]};
};
const setToggle=(items:string[],id:string,on:boolean)=>on?Array.from(new Set([...items,id])):items.filter(i=>i!==id);
const stem=(name:string)=>name.lastIndexOf('.')>0?name.slice(0,name.lastIndexOf('.')):name;
const editableTarget=(target:EventTarget|null)=>target instanceof Element&&!!target.closest('input, textarea, select, [contenteditable]:not([contenteditable="false"]), [role="textbox"]');
 const externalFileDrag=(data:DataTransfer)=>Array.from(data.types).includes('Files')&&!Array.from(data.types).includes('application/x-refshelf-card');
 const overCollectionSidebar=(target:EventTarget|null)=>target instanceof Element&&!!target.closest('.sidebar');
 const failureLines=(failures:ExchangeFailure[])=>failures.map(f=>(f.name?f.name+': ':'')+f.message);
 const sortLabels:Record<Sort,string>={newest:'Сначала новые',oldest:'Сначала старые',name:'По имени А–Я','name-desc':'По имени Я–А',size:'Сначала крупные',type:'По типу файла'};

function App(){
 const current=useRef<Session|null>(null),sequence=useRef(0),picking=useRef(false),restored=useRef(false);
 const [session,setSession]=useState<Session|null>(null),[problem,setProblem]=useState<ConnectionProblem|null>(null);
 const [connecting,setConnecting]=useState(!!api?.restoreLastLibrary);
 const [landing,setLanding]=useState<'recover'|'return'|null>(null);
 const loseConnection=useCallback((failure:ConnectionProblem)=>{
  if(current.current)current.current.live=false;
  current.current=null;setSession(null);setLanding('recover');setProblem(failure);
 },[]);
 useEffect(()=>api?.onConnectionLost?.(loseConnection),[loseConnection]);
 const openVia=useCallback(async(action:()=>Promise<Lib|null>,silent=false)=>{
  if(picking.current)return;
  picking.current=true;setConnecting(true);
  try{
   const chosen=await action();if(!chosen)return;
   if(current.current)current.current.live=false;
   const next={library:chosen,key:++sequence.current,live:true};
   current.current=next;setSession(next);setLanding(null);setProblem(null);
  }catch(error){if(!silent)setProblem(connectionProblem(error))}
  finally{picking.current=false;setConnecting(false)}
 },[]);
 useEffect(()=>{
  const bridge=api;
  if(!bridge?.restoreLastLibrary||restored.current)return;
  restored.current=true;
  void openVia(()=>bridge.restoreLastLibrary(),true);
 },[openVia]);
 const verifyLibrary=(mode:LibraryMode)=>{const bridge=api;return bridge?openVia(()=>bridge.pickLibrary({mode})):Promise.resolve();};
 const leave=async()=>{
  if(!api||picking.current)return;
  picking.current=true;setConnecting(true);
  try{
   const {canReturn}=await api.leaveLibrary();
   if(current.current)current.current.live=false;
   current.current=null;setSession(null);setLanding(canReturn?'return':null);setProblem(null);
  }catch(error){setProblem(connectionProblem(error))}
  finally{picking.current=false;setConnecting(false)}
 };
 const errorDisplay=problem?<div className="rs-error" role="alert">{describeProblem(problem)}{session&&<button type="button" onClick={()=>setProblem(null)} aria-label="Закрыть сообщение">×</button>}</div>:null;
 if(session)return <LibraryWorkspace key={session.key} session={session} leave={leave} connecting={connecting} connectionError={errorDisplay} onLost={loseConnection}/>;
 return <main className="empty-state" aria-label="Начало работы" onDragOver={e=>{if(externalFileDrag(e.dataTransfer))e.preventDefault()}} onDrop={e=>{if(externalFileDrag(e.dataTransfer))e.preventDefault()}}>
  <Icon name="folder"/><h2>{landing==='recover'?'Библиотека отключена':'Личная медиатека'}</h2>
  {!problem&&landing!=='recover'&&<p>Откройте папку библиотеки RefShelf или создайте новую.</p>}
  {errorDisplay}
  <div className="rs-library-actions">
   {landing==='recover'&&<button type="button" className="btn primary" disabled={connecting||!api} onClick={()=>void verifyLibrary('reopen')}>Открыть заново</button>}
   <button type="button" className={'btn '+(landing==='recover'?'outline':'primary')} disabled={connecting||!api} onClick={()=>void verifyLibrary('open')}>Открыть библиотеку</button>
   <button type="button" className="btn outline" disabled={connecting||!api} onClick={()=>void verifyLibrary('new')}>Создать библиотеку</button>
   {landing==='return'&&<button type="button" className="btn outline" disabled={connecting||!api} onClick={()=>void verifyLibrary('reopen')}>Вернуться к библиотеке</button>}
  </div>
  {connecting&&<p role="status">Подключение…</p>}{!api&&<p className="rs-warning">Запустите настольное приложение RefShelf.</p>}
 </main>;
}

function LibraryWorkspace({session,leave,connecting,connectionError,onLost}:{session:Session;leave:()=>Promise<void>;connecting:boolean;connectionError:React.ReactNode;onLost:(problem:ConnectionProblem)=>void}){
 const library=session.library;
 const thumbnailQueue=useMemo(()=>new ThumbnailQueue(),[session]);
 useEffect(()=>{thumbnailQueue.resume();return()=>thumbnailQueue.close()},[thumbnailQueue]);
 const call=useCallback(async<T,>(method:string,params:Record<string,unknown> = {}):Promise<T>=>{
  if(!session.live)throw new Error('core_disconnected: Library session ended');
  try{
   const reply=await request<T>(method,params);
   if(!session.live)throw new Error('core_disconnected: Library session ended');
   return reply;
  }catch(e){const problem=connectionProblem(e);if(session.live&&endsConnection(problem.code))onLost(problem);throw e}
 },[session,onLost]);
 const [tags,setTags]=useState<Tag[]>([]),[collections,setCollections]=useState<Tag[]>([]),[smart,setSmart]=useState<Smart[]>([]);
 const [query,setQuery]=useState<Query>(emptyQuery),[scope,setScope]=useState('all'),[result,setResult]=useState<Search|null>(null);
 const refreshWindow=useRef<{key:string;edge:'first'|'last'}|null>(null),latestResult=useRef<Search|null>(null);
 const [revision,setRevision]=useState(library.catalog_revision),[refresh,setRefresh]=useState(0),[loading,setLoading]=useState(false),[more,setMore]=useState(false),[busy,setBusy]=useState(false);
 const [focusTarget,setFocusTarget]=useState<FocusTarget|null>(null),[prependVersion,setPrependVersion]=useState(0);
 const boundarySerial=useRef(0),boundaryRunning=useRef(false);
 const [active,setActive]=useState<string|null>(null),[selection,setSelection]=useState<Set<string>>(new Set());
 const [inspectorTagsOpen,setInspectorTagsOpen]=useState(false),[inspectorCollectionsOpen,setInspectorCollectionsOpen]=useState(false);
 const noteDrafts=useRef<NoteDrafts>(new Map());
 const [bulkInfo,setBulkInfo]=useState<BulkRead|null>(null),[bulkReload,reloadBulk]=useState(0),editingBulk=useRef(false);
 const [dragOver,setDragOver]=useState(false),[staging,setStaging]=useState(false);
 const [inspector,setInspector]=useState(true),[nav,setNav]=useState(false),[layout,setLayout]=useState<'tiles'|'square'|'natural'>('tiles'),[cellSize,setCellSize]=useState(174),[sort,setSort]=useState<Sort>('newest');
 const [menu,setMenu]=useState<Menu|null>(null),[modal,setModal]=useState<Modal|null>(null),[value,setValue]=useState(''),[tagSuggest,setTagSuggest]=useState(-2);
 const [fullVideoValidation,setFullVideoValidation]=useState(false);
 const [ruleDraft,setRuleDraft]=useState<Query>(emptyQuery),ruleSaving=useRef(false);
 const [draftTags,setDraftTags]=useState<string[]>([]),[draftCollection,setDraftCollection]=useState(''),[draftSelected,setDraftSelected]=useState<string[]>([]),[pickerText,setPickerText]=useState(''),[pickerItems,setPickerItems]=useState<Card[]>([]);
 const [bulkCards,setBulkCards]=useState<Map<string,SelectionCard>>(new Map()),[activeExtra,setActiveExtra]=useState<Card|null>(null);
 const [notifications,setNotifications]=useState<CatalogNotice[]>([]);
 const [pickerNext,setPickerNext]=useState<Page|null>(null),[pickerRefresh,setPickerRefresh]=useState(0),[pickerBusy,setPickerBusy]=useState(false),[draftNewTags,setDraftNewTags]=useState<string[]>([]),[newCollectionName,setNewCollectionName]=useState('');
 const [importRun,setImportRun]=useState<ImportRun|null>(null),importRunning=useRef(false);
 const [importTagFocus,setImportTagFocus]=useState(-1),[importReport,setImportReport]=useState<ImportReport|null>(null);
 const [suspendedImport,setSuspendedImport]=useState<SuspendedImport|null>(null),importJumpInFlight=useRef(false);
 const [error,setError]=useState(''),[notice,setNotice]=useState('');const [inlineTag,setInlineTag]=useState('');
 const searchBoxRef=useRef<HTMLDivElement>(null),searchRef=useRef<HTMLInputElement>(null),dialogRef=useRef<HTMLDialogElement>(null),rootRef=useRef<HTMLDivElement>(null),menuRef=useRef<HTMLDivElement>(null);
 const backdropPressed=useRef(false),viewButton=useRef<HTMLButtonElement>(null);
 const [viewPopupStyle,setViewPopupStyle]=useState<React.CSSProperties>();
 const sourceRevision=useRef(library.catalog_revision);
 const modalCurrent=useRef<Modal|null>(null),dragDepth=useRef(0),exchangeGate=useRef(false),lastShortcutPaste=useRef(-Infinity),exportInFlight=useRef(false),dragTicket=useRef<{key:string;token:string|null;expires:number;pending:boolean;failed:ExchangeFailure[]}|null>(null);
 const anchor=useRef<string|null>(null),queryEpoch=useRef(0),bulkEpoch=useRef(0),previewPage=useRef(false),pendingFocus=useRef<string|null>(null),beforeModal=useRef<HTMLElement|null>(null),pageBusy=useRef(false),refRev=useRef(library.catalog_revision);
 const resolvedQuery={...query,collection:collections.some(c=>c.id===scope)?scope:query.collection,favorite:scope==='favorites'||query.favorite,untagged:scope==='untagged'||query.untagged};
 const queryKey=JSON.stringify(resolvedQuery);
 const writeQuery=useRef<Query>(resolvedQuery),reconcileTimer=useRef<number|undefined>(undefined),readingNotices=useRef(new Set<string>());
 useEffect(()=>{writeQuery.current=JSON.parse(queryKey) as Query},[queryKey]);
 const noteNotice=(message:string)=>setNotice(message);
 const refreshRevision=useCallback((next:number)=>{
  if(!Number.isSafeInteger(next)||next<=refRev.current)return;
  refRev.current=next;window.clearTimeout(reconcileTimer.current);reconcileTimer.current=undefined;
  thumbnailQueue.advance(next);setRevision(next);setRefresh(n=>n+1);
 },[thumbnailQueue]);
 const countRule=useCallback(async(rule:Query)=>(await call<Search>('catalog.search',{query:rule,page:{limit:1,cursor:null}})).total,[call]);
 const reconcileAfterMutation=useCallback((before:number)=>{
  if(!session.live||refRev.current>before||reconcileTimer.current!==undefined)return;
  // The backend normally emits catalog.changed after responding. Only pull if the event did not arrive.
  reconcileTimer.current=window.setTimeout(()=>{
   reconcileTimer.current=undefined;
   if(session.live&&refRev.current<=before)void call<Lib>('library.info').then(l=>refreshRevision(l.catalog_revision)).catch(()=>{});
  },90);
 },[session,call,refreshRevision]);
 useEffect(()=>()=>{window.clearTimeout(reconcileTimer.current);reconcileTimer.current=undefined},[]);
 useEffect(()=>{if(!library||!api)return;const un=api.onCatalogChanged(e=>refreshRevision(e.catalog_revision));const tick=()=>{if(document.visibilityState==='visible')void call<Lib>('library.info').then(l=>refreshRevision(l.catalog_revision)).catch(()=>{})};window.addEventListener('focus',tick);return()=>{un();window.removeEventListener('focus',tick)}},[library,refreshRevision]);
 useEffect(()=>{if(!library)return;let gone=false;
  Promise.all([call<Tag[]>('tag.list'),call<Tag[]>('collection.list'),call<Smart[]>('smart.list'),call<CatalogNotice[]>('notification.list')]).then(([t,c,s,n])=>{if(!gone){setTags(t);setCollections(c);setSmart(s);setNotifications(n)}}).catch(e=>{if(!gone)setError(unknownError(e))});
  return()=>{gone=true};
 },[library,refresh]);
 useEffect(()=>{latestResult.current=result},[result]);
 useEffect(()=>{
  if(!library)return;
  const my=++queryEpoch.current,key=sort+':'+queryKey;
  const previous=refreshWindow.current?.key===key?latestResult.current:null;
  const edge=previous?refreshWindow.current?.edge??'first':'first';
  const keep=Math.max(rpcPage.limit,previous?.items.length??0);
  setLoading(true);
  const timer=window.setTimeout(async()=>{
   try{
    const query:Query=JSON.parse(queryKey);
    const page={...rpcPage,limit:Math.min(500,keep)};
    let updated=await call<Search>('catalog.search',{query,page,sort,...(edge==='last'?{edge:'last'}:{})});
    if(my!==queryEpoch.current)return;
    // Cursor revisions change on writes. Rebuild the same visible window with new cursors
    // while continuing to display the prior cards instead of jumping to page one.
    while(updated.items.length<keep){
     const cursor=edge==='last'?updated.previous_page:updated.next_page;
     if(!cursor)break;
     const chunk=await call<Search>('catalog.search',{query,page:{...cursor,limit:Math.min(500,keep-updated.items.length)},sort});
     if(my!==queryEpoch.current)return;
     if(!chunk.items.length)break;
     updated=edge==='last'?prependPage(updated,chunk):{...chunk,items:[...updated.items,...chunk.items]};
    }
    refreshWindow.current={key,edge};setResult(regularPages(updated));
   }catch(e){if(my===queryEpoch.current){setError(unknownError(e));if(!previous)setResult(null)}}
   finally{if(my===queryEpoch.current)setLoading(false)}
  },145);
  return()=>{window.clearTimeout(timer);queryEpoch.current++};
 },[library,queryKey,sort,refresh,call]);
 const refreshStalePage=useCallback(()=>{setResult(r=>r?{...r,next_page:null,previous_page:null}:r);setRefresh(r=>r+1)},[]);
 const loadMore=useCallback(async()=>{if(!result?.next_page||loading||pageBusy.current||boundaryRunning.current)return;
  pageBusy.current=true;setMore(true);const epoch=queryEpoch.current;try{
   const next=await call<Search>('catalog.search',{query:JSON.parse(queryKey),page:result.next_page as Page,sort});
    if(epoch===queryEpoch.current)setResult(r=>{
     if(!r)return next;
     const existing=new Set(r.items.map(i=>i.id));
     return {...next,items:[...r.items,...next.items.filter(i=>!existing.has(i.id))]};
    });
  }catch(e){if(epoch===queryEpoch.current){if(stalePage(e))refreshStalePage();else{setError(unknownError(e));setResult(r=>r?{...r,next_page:null}:r)}}}
  finally{pageBusy.current=false;setMore(false)}
 },[result,loading,queryKey,sort,call,refreshStalePage]);
 const loadPrevious=useCallback(async()=>{
  if(!result?.previous_page||loading||pageBusy.current||boundaryRunning.current)return;
  pageBusy.current=true;setMore(true);
  const epoch=queryEpoch.current;
  try{
   const before=await call<Search>('catalog.search',{query:JSON.parse(queryKey),page:result.previous_page,sort});
   if(epoch===queryEpoch.current){setResult(r=>prependPage(r,before));setPrependVersion(v=>v+1)}
  }catch(e){if(epoch===queryEpoch.current){
   if(stalePage(e))refreshStalePage();else{setError(unknownError(e));setResult(r=>r?{...r,previous_page:null}:r)}
  }}finally{pageBusy.current=false;if(!boundaryRunning.current)setMore(false)}
 },[result,loading,queryKey,sort,call,refreshStalePage]);
 useEffect(()=>{if(!notice)return;const t=window.setTimeout(()=>setNotice(''),4500);return()=>window.clearTimeout(t)},[notice]);
 useEffect(()=>{modalCurrent.current=modal},[modal]);
 useEffect(()=>{if(!modal?.kind)return;const d=dialogRef.current;if(d&&!d.open)d.showModal();return()=>{if(d?.open)d.close()}},[modal?.kind]);
 useEffect(()=>{if(menu?.kind==='entity'&&menu.group==='smart')menuRef.current?.querySelector<HTMLButtonElement>('button')?.focus()},[menu]);
 useEffect(()=>{dragTicket.current=null;dragDepth.current=0;setDragOver(false)},[library,revision]);
 useEffect(()=>{if(menu){const close=(e:PointerEvent)=>{if(menu.kind==='tags'&&e.target instanceof Element&&e.target.closest('#tags-filter-button'))return;if(!menuRef.current?.contains(e.target as Node))setMenu(null)};const esc=(e:KeyboardEvent)=>{if(e.key==='Escape'){setMenu(null);if(menu.kind==='view')viewButton.current?.focus();else if(menu.kind==='tags')document.getElementById('tags-filter-button')?.focus();else if(menu.kind==='entity'&&menu.group==='smart')menu.trigger?.focus()}};document.addEventListener('pointerdown',close);document.addEventListener('keydown',esc);return()=>{document.removeEventListener('pointerdown',close);document.removeEventListener('keydown',esc)}}},[menu]);
 useEffect(()=>{if(modal?.kind!=='collectionAdd')return;let gone=false;const h=window.setTimeout(()=>{void call<Search>('catalog.search',{query:{...emptyQuery,text:pickerText},page:rpcPage,sort:'name'}).then(r=>{if(!gone){setPickerItems(r.items);setPickerNext(r.next_page)}}).catch(e=>{if(!gone)setError(unknownError(e))})},170);return()=>{gone=true;window.clearTimeout(h)}},[modal,pickerText,pickerRefresh,call]);

 const morePicker=async()=>{if(!pickerNext||pickerBusy)return;setPickerBusy(true);try{const r=await call<Search>('catalog.search',{query:{...emptyQuery,text:pickerText},page:pickerNext,sort:'name'});setPickerItems(list=>[...list,...r.items]);setPickerNext(r.next_page)}catch(e){if(stalePage(e)){setPickerNext(null);setPickerItems([]);setPickerRefresh(v=>v+1)}else setError(unknownError(e))}finally{setPickerBusy(false)}};
 const cards=result?.items??[];
 const cardById=useMemo(()=>new Map(cards.map(c=>[c.id,c])),[cards]);
 const selectionIds=useMemo(()=>Array.from(selection),[selection]);
 const representativeId=active&&selection.has(active)?active:selectionIds[0];
 const activeCard=representativeId?(cardById.get(representativeId)??(activeExtra?.id===representativeId?activeExtra:undefined)):undefined;
 const selected=useMemo(()=>selectionIds.flatMap(id=>{const c=cardById.get(id)??bulkCards.get(id)??(activeExtra?.id===id?activeExtra:undefined);return c?[c]:[]}),[selectionIds,cardById,bulkCards,activeExtra]);
 const canMoveSelection=(ids:string[])=>physicalSelectionAllowed(api?.platform,ids,[...selected,...(activeExtra?[activeExtra]:[]),...cards]);
 const assignmentTargets=selected;
 const bulkIds=selectionIds.length>1?selectionIds:null;
 const bulkView=bulkIds&&bulkInfo?.ids===bulkIds?bulkInfo:null;
 const bulkMetadata=bulkView?.metadata??null;
 const bulkFresh=!!(bulkMetadata&&bulkView?.revision===revision&&bulkView.reload===bulkReload&&bulkMetadata.catalog_revision>=revision);
 const bulkError=bulkView?.revision===revision&&bulkView.reload===bulkReload?bulkView.error:undefined;
 useEffect(()=>{
  if(!bulkIds){setBulkInfo(null);return}
  let gone=false;
  call<BulkMetadata>('item.metadata',{ids:bulkIds}).then(metadata=>{
   if(gone)return;
   if(metadata.total!==bulkIds.length)throw Error('Не удалось получить свойства всего выделения.');
   setBulkInfo({ids:bulkIds,revision,reload:bulkReload,metadata});
  }).catch(e=>{
   if(!gone)setBulkInfo({ids:bulkIds,revision,reload:bulkReload,metadata:null,error:
    connectionProblem(e).code==='request_too_large'?'Выделение не помещается в одну операцию. Выберите меньше файлов.':unknownError(e)});
  });
  return()=>{gone=true};
 },[bulkIds,revision,bulkReload,call]);
 const unreadNotices=useMemo(()=>notifications.filter(n=>n.unread),[notifications]);
 const rediscovered=useMemo(()=>unreadNotices.filter(n=>['rediscovered','own_restored','source_readded'].includes(n.kind)&&n.card_id),[unreadNotices]);
 const readAllInFlight=useRef(false);
 const unreadIds=useMemo(()=>new Set(rediscovered.flatMap(n=>n.card_id?[n.card_id]:[])),[rediscovered]);
 useEffect(()=>{bulkEpoch.current++;setBulkCards(new Map());if(!pendingFocus.current){setSelection(new Set());setActive(null);setActiveExtra(null)}},[queryKey]);
 useEffect(()=>{if(!representativeId||cardById.has(representativeId))return;let gone=false;call<Card>('item.info',{id:representativeId}).then(i=>{if(!gone)setActiveExtra(i)}).catch(()=>{});return()=>{gone=true}},[representativeId,cardById,revision,call]);
 useEffect(()=>{if(pendingFocus.current&&cardById.has(pendingFocus.current)){const id=pendingFocus.current;pendingFocus.current=null;requestAnimationFrame(()=>document.querySelector<HTMLElement>('[data-item-id="'+CSS.escape(id)+'"]')?.focus())}},[cardById]);
 const selectAll=async()=>{if(!library||loading)return;const epoch=++bulkEpoch.current;setBusy(true);try{
  const chosen=new Map<string,SelectionCard>();let page:Page|null={limit:500,cursor:null};
  do {const next:SelectionPage=await call<SelectionPage>('catalog.selection',{query:JSON.parse(queryKey),page,sort});if(epoch!==bulkEpoch.current)return;next.items.forEach(i=>chosen.set(i.id,i));page=next.next_page} while(page);
  setBulkCards(chosen);setSelection(new Set(chosen.keys()));setActive(a=>a&&chosen.has(a)?a:chosen.keys().next().value??null);setInspector(true);
 }catch(e){if(epoch===bulkEpoch.current){if(stalePage(e))refreshStalePage();else setError(unknownError(e))}}finally{setBusy(false)}};

 const collection=collections.find(c=>c.id===scope),smartCollection=smart.find(c=>c.id===scope);
 const legacyTagLogic=!!smartCollection&&query.tag_logic!=='signed';
 const signedChips=[...query.include.map(id=>({id,state:'include' as const})),...query.exclude.map(id=>({id,state:'exclude' as const}))];
 const suggestions=useMemo(()=>{
  const term=tagKey(query.text);const all=tags.filter(t=>!term||tagKey(t.name).includes(term)).sort((a,b)=>a.name.localeCompare(b.name,'ru'));
  const exact=all.find(t=>tagKey(t.name)===term);
  const items:Array<Tag&{create?:boolean}>=exact?[exact,...all.filter(t=>t.id!==exact.id).slice(0,7)]:all.slice(0,8);
  if(term&&!exact)items.push({id:'',name:query.text.trim(),create:true});
  return items;
 },[query.text,tags]);
 useEffect(()=>{setInspectorTagsOpen(false);setInspectorCollectionsOpen(false)},[active]);
 const clearError=()=>setError('');
 const mutate=async(action:()=>Promise<unknown>,done?:string)=>{
  if(!session.live||connecting)return false;
  const before=refRev.current;setBusy(true);clearError();
  try{await action();if(!session.live)return false;if(done)noteNotice(done);return true}
  catch(e){setError(unknownError(e));return false}
  finally{reconcileAfterMutation(before);setBusy(false)}
 };
 const forgetSelected=(ids:Set<string>)=>{
  bulkEpoch.current++;
  if(anchor.current&&ids.has(anchor.current))anchor.current=null;
  if(pendingFocus.current&&ids.has(pendingFocus.current))pendingFocus.current=null;
  setSelection(old=>{const keep=new Set(old);let removed=false;for(const id of ids)removed=keep.delete(id)||removed;return removed?keep:old});
  setBulkCards(old=>{const keep=new Map(old);let removed=false;for(const id of ids)removed=keep.delete(id)||removed;return removed?keep:old});
  setActive(old=>old&&ids.has(old)?null:old);
  setActiveExtra(old=>old&&ids.has(old.id)?null:old);
  setMenu(old=>old?.card&&ids.has(old.card.id)?null:old);
 };
 const useSavedCard=(saved:Card)=>{
  setResult(old=>old&&old.items.some(item=>item.id===saved.id)?{...old,items:old.items.map(item=>item.id===saved.id?saved:item)}:old);
  setActiveExtra(old=>old?.id===saved.id?saved:old);
 };
 const changeFavorite=(card:Card)=>{
  if(busy)return;
  void mutate(async()=>{
   const saved=await call<Card>('item.edit',{id:card.id,favorite:!card.favorite});
   if(!saved.favorite&&writeQuery.current.favorite){
    const removed=new Set([saved.id]);forgetSelected(removed);
    setResult(old=>{
     if(!old)return old;
     const items=old.items.filter(item=>!removed.has(item.id));
     return items.length===old.items.length?old:{...old,items,total:Math.max(0,old.total-1)};
    });
   }else useSavedCard(saved);
  });
 };
 const editBulk=async(ids:string[],patch:BulkPatch,expected_revision:number):Promise<BulkEditResult>=>{
  if(busy||editingBulk.current||!bulkFresh||ids!==bulkIds)return 'failed';
  editingBulk.current=true;let conflicted=false;
  try{
   const ok=await mutate(async()=>{
    let reply:{affected:number};
    try{reply=await call('item.edit_many',{ids,...patch,expected_revision})}
    catch(e){
     if(stalePage(e)){conflicted=true;reloadBulk(n=>n+1)}
     if(connectionProblem(e).code==='request_too_large')throw new Error('Выделение не помещается в одну операцию. Выберите меньше файлов.');
     throw e;
    }
    const targets=new Set(ids);
    if('favorite' in patch&&!patch.favorite&&writeQuery.current.favorite){
     forgetSelected(targets);
     setResult(old=>{
      if(!old)return old;
      const items=old.items.filter(item=>!targets.has(item.id));
      return items.length===old.items.length?old:{...old,items,total:Math.max(0,old.total-old.items.length+items.length)};
     });
    }else if(reply.affected>0){
     if('note' in patch&&writeQuery.current.text.trim())forgetSelected(targets);
     setResult(old=>old?{...old,items:old.items.map(item=>targets.has(item.id)?{...item,...patch}:item)}:old);
     setActiveExtra(old=>old&&targets.has(old.id)?{...old,...patch}:old);
    }
    setBulkInfo(old=>old?.ids===ids&&old.metadata?{...old,metadata:{...old.metadata,
     ...('favorite' in patch?{favorite_count:patch.favorite?ids.length:0}:{note:{kind:'common' as const,value:patch.note}})}}:old);
   },'note' in patch?'Заметка сохранена для '+ids.length+' файлов':undefined);
   return ok?'saved':conflicted?'conflict':'failed';
  }finally{editingBulk.current=false}
 };
 const allBulkFavorites=!!(bulkMetadata&&bulkMetadata.favorite_count===bulkMetadata.total);
 const bulkFavoriteState=bulkMetadata?(allBulkFavorites?true:bulkMetadata.favorite_count?'mixed':false):undefined;
 const bulkFavoriteLabel=allBulkFavorites?'Убрать все из избранного':'Добавить все в избранное';
 const toggleInspectorFavorite=()=>{
  if(bulkIds){if(bulkFresh&&bulkMetadata)void editBulk(bulkIds,{favorite:!allBulkFavorites},bulkMetadata.catalog_revision)}
  else if(activeCard)changeFavorite(activeCard);
 };
 const clearInspectorSelection=()=>{
  forgetSelected(selection);setActive(null);setActiveExtra(null);
 };
 const tagById=(id:string)=>tags.find(t=>t.id===id)?.name??id;
 const tagOp=(q:{include:string[];exclude:string[];match:'AND'|'OR'},id:string,state:'include'|'exclude'|'none')=>({...q,include:setToggle(q.include,id,state==='include'),exclude:setToggle(q.exclude,id,state==='exclude')});
 const setTag=(id:string,state:'include'|'exclude'|'none')=>{setQuery(q=>({...q,...tagOp(q,id,state),tag_logic:'signed'}));setTagSuggest(-2)};
 const togglePopupTag=(id:string,sign:'include'|'exclude')=>setQuery(q=>({
  ...q,...tagOp(q,id,(sign==='include'?q.include:q.exclude).includes(id)?'none':sign),tag_logic:'signed'
 }));
 const chooseTagMatch=(match:'AND'|'OR')=>setQuery(q=>q.match===match?q:{...q,match,tag_logic:'signed'});
 const toggleTagMatch=()=>setQuery(q=>({...q,tag_logic:'signed',match:q.match==='AND'?'OR':'AND'}));
 const clearPopupTags=()=>setQuery(q=>q.include.length||q.exclude.length?{...q,include:[],exclude:[],tag_logic:'signed'}:q);
 const searchSuggestionsArmed=tagSuggest>=-1;
 useEffect(()=>{
  if(!searchSuggestionsArmed)return;
  const box=searchBoxRef.current;if(!box)return;
  const page=box.ownerDocument,view=page.defaultView;
  const dismissOutside=(e:Event)=>{if(e.target instanceof Node&&!box.contains(e.target))setTagSuggest(-2)};
  const dismissOnWindowBlur=(e:FocusEvent)=>{if(e.target===view)setTagSuggest(-2)};
  page.addEventListener('pointerdown',dismissOutside,true);
  page.addEventListener('focusin',dismissOutside,true);
  view?.addEventListener('blur',dismissOnWindowBlur);
  return()=>{
   page.removeEventListener('pointerdown',dismissOutside,true);
   page.removeEventListener('focusin',dismissOutside,true);
   view?.removeEventListener('blur',dismissOnWindowBlur);
  };
 },[searchSuggestionsArmed]);
 const handleSearchBlur=(e:React.FocusEvent<HTMLDivElement>)=>{
  const box=e.currentTarget,related=e.relatedTarget;
  if(related instanceof Node){if(!box.contains(related))setTagSuggest(-2);return}
  queueMicrotask(()=>{if(box.isConnected&&!box.contains(box.ownerDocument.activeElement))setTagSuggest(-2)});
 };
 const handleSearchCompositeKeys=(e:React.KeyboardEvent)=>{
  if(e.defaultPrevented||e.nativeEvent.isComposing)return;
  if(e.key==='Escape'&&searchSuggestionsArmed){
   e.preventDefault();
   if(e.target instanceof Element&&e.target.closest('.tag-suggestions'))searchRef.current?.focus();
   setTagSuggest(-2);return;
  }
  if(tagMatchShortcut(e)){e.preventDefault();if(!e.repeat){toggleTagMatch();setTagSuggest(-2)}}
 };
 const filterReset=()=>{setQuery(smartCollection?.query??emptyQuery);setTagSuggest(-2)};
 const changeScope=(id:string,seed?:Query)=>{setScope(id);setQuery(seed??emptyQuery);setActive(null);setSelection(new Set());setNav(false);setBulkCards(new Map());setActiveExtra(null)};
 const launch=(m:Modal,trigger?:HTMLElement)=>{beforeModal.current=trigger??(document.activeElement instanceof HTMLElement?document.activeElement:null);setMenu(null);setValue(m.initial??'');setInlineTag('');setDraftTags([]);setFullVideoValidation(false);setDraftCollection(collection?.id??'');setDraftSelected([]);setPickerText('');setPickerItems([]);setPickerNext(null);setDraftNewTags([]);setNewCollectionName('');setImportReport(null);setImportTagFocus(-1);clearError();modalCurrent.current=m;setModal(m)};
 const close=()=>{
  if(modal?.kind==='import'){if(modal.files)void api?.releaseImportFiles(modal.files.map(f=>f.handle)).catch(()=>{});setImportReport(null)}
  modalCurrent.current=null;setModal(null);
  const restore=()=>{(beforeModal.current?.isConnected?beforeModal.current:searchRef.current)?.focus()};
  if(modal?.kind==='smartRule')requestAnimationFrame(restore);else queueMicrotask(restore);
 };
 const resumeImport=()=>{
  if(!suspendedImport||modalCurrent.current||!session.live||busy||connecting)return;
  beforeModal.current=document.activeElement instanceof HTMLElement?document.activeElement:null;
  setMenu(null);clearError();setImportReport(suspendedImport.report);setValue(suspendedImport.value);
  setDraftTags(suspendedImport.draftTags);setDraftCollection(suspendedImport.draftCollection);
  setDraftNewTags(suspendedImport.draftNewTags);setNewCollectionName(suspendedImport.newCollectionName);
  setFullVideoValidation(suspendedImport.fullVideoValidation);
  modalCurrent.current=suspendedImport.modal;setModal(suspendedImport.modal);setSuspendedImport(null);
 };
 const nameDialog=(title:string,initial:string,action:(value:string)=>Promise<void>)=>launch({kind:'name',title,initial,nameAction:action});
 const addTag=()=>nameDialog('Создать тег','',async name=>{await call('tag.create',{name})});
 const addCollection=()=>nameDialog('Создать коллекцию','',async name=>{const c=await call<Tag>('collection.create',{name});changeScope(c.id)});
 const openSmartRule=(seed:Query,target?:Smart,trigger?:HTMLElement)=>{
  setRuleDraft(seed);
  launch({kind:'smartRule',title:target?'Изменить правило умной коллекции':'Создать умную коллекцию',initial:target?.name??'',smartTarget:target},trigger);
 };
 const saveSmart=()=>openSmartRule(resolvedQuery);
 const editSmartRule=(target:Tag,trigger?:HTMLElement)=>{
  const saved=smart.find(item=>item.id===target.id);
  if(saved)openSmartRule(saved.query,saved,trigger);
 };
 const toggle=(id:string,multi:boolean,range:boolean)=>{setSelection(old=>{
  if(range&&anchor.current){const a=cards.findIndex(c=>c.id===anchor.current),b=cards.findIndex(c=>c.id===id);if(a>=0&&b>=0)return new Set([...cards.slice(Math.min(a,b),Math.max(a,b)+1).map(c=>c.id)])}
  if(!range)anchor.current=id;
  if(!multi)return new Set([id]);const n=new Set(old);if(n.has(id))n.delete(id);else n.add(id);return n;
 });setActive(id);setInspector(true)};
 const applyAssignment=async(ids:string[],patch:Patch)=>{
  const reply=await call<{affected:number}>('item.assign',{ids,patch});
  if(!(reply.affected>0))return;
  const candidates=new Set(ids),filter=writeQuery.current;
  const mayLeaveFilter=!!(filter.untagged&&patch.add_tags?.length||
   patch.remove_tags?.some(id=>filter.include.includes(id))||
   patch.add_tags?.some(id=>filter.exclude.includes(id))||
   filter.collection&&patch.remove_collections?.includes(filter.collection));
  const membership=(values:string[],add:string[]|undefined,remove:string[]|undefined)=>
   (add?.length||remove?.length)?Array.from(new Set([...values.filter(id=>!remove?.includes(id)),...(add??[])])):values;
  const apply=<T extends SelectionCard,>(item:T):T=>candidates.has(item.id)?{...item,
   tags:membership(item.tags,patch.add_tags,patch.remove_tags),
   collections:membership(item.collections,patch.add_collections,patch.remove_collections)}:item;
  // An aggregate affected count cannot identify individual rows after a tag/filter change.
  // Disarm only the targeted selection when the predicate can lose rows, never in All.
  if(mayLeaveFilter)forgetSelected(candidates);
  else{
   setActiveExtra(old=>old?apply(old):old);
   setBulkCards(old=>{const next=new Map(old);for(const id of candidates){const row=old.get(id);if(row)next.set(id,apply(row))}return next});
  }
  setResult(old=>old?{...old,items:old.items.map(apply)}:old);
 };
 const assign=(ids:string[],patch:Patch)=>mutate(()=>applyAssignment(ids,patch));
 const assignTag=async(ids:string[],tag:Tag,create:boolean,remove:boolean)=>{
  if(!ids.length)return false;
  return mutate(async()=>{
   const real=create?await call<Tag>('tag.create',{name:tag.name}):tag;
   if(create)setTags(prev=>prev.some(t=>t.id===real.id)?prev:[...prev,real]);
   await applyAssignment(ids,{[remove?'remove_tags':'add_tags']:[real.id]});
  });
 };
 const canStage=()=>session.live&&!!api&&!connecting&&!busy&&!exchangeGate.current&&!exportInFlight.current&&!suspendedImport&&(!modal||modal.kind==='import'&&!importReport);
 const acceptMedia=async(getPicks:()=>Promise<StagedExchange>,emptyMessage?:string)=>{
  if(!canStage())return;exchangeGate.current=true;setStaging(true);const fromModal=modal?.kind==='import';
  try{
   const incoming=await getPicks();
   if(!session.live||(fromModal?modalCurrent.current?.kind!=='import':!!modalCurrent.current)){
    await api?.releaseImportFiles(incoming.picks.map(p=>p.handle));return;
   }
   const notes=[...(incoming.warning?[incoming.warning]:[]),...failureLines(incoming.failed)];
   if(!incoming.picks.length){if(notes.length||emptyMessage)setError(notes.join(' · ')||emptyMessage||'');return}
   if(fromModal)setModal(current=>current?.kind==='import'?{...current,files:[...(current.files??[]),...incoming.picks],exchangeNotes:[...(current.exchangeNotes??[]),...notes]}:current);
   else{launch({kind:'import',title:'Импорт медиа',files:incoming.picks,exchangeNotes:notes});if(incoming.picks.length===1)setValue(stem(incoming.picks[0].name))}
  }catch(e){setError(unknownError(e))}finally{exchangeGate.current=false;setStaging(false)}
 };
 const chooseFiles=()=>{if(suspendedImport){resumeImport();return Promise.resolve()}const bridge=api;return bridge?acceptMedia(async()=>({picks:await bridge.pickImportFiles(),failed:[]})):Promise.resolve()};
 const chooseMoreFiles=chooseFiles;
 const pasteIntoPrep=()=>{const bridge=api;return bridge?acceptMedia(()=>bridge.pasteMedia(),'В буфере обмена нет поддерживаемых медиафайлов.'):Promise.resolve()};
 const onPaste=(e:ClipboardEvent)=>{
  if(!document.hasFocus()||editableTarget(e.target)||e.defaultPrevented)return;
  if(performance.now()-lastShortcutPaste.current<=250){e.preventDefault();return}
  if(!canStage())return;e.preventDefault();void pasteIntoPrep();
 };
 const onExternalEnter=(e:React.DragEvent)=>{
  if(!externalFileDrag(e.dataTransfer))return;
  e.preventDefault();if(overCollectionSidebar(e.target)){dragDepth.current=0;setDragOver(false);return}if(!canStage())return;
  dragDepth.current+=1;setDragOver(true);
 };
 const onExternalOver=(e:React.DragEvent)=>{
  if(!externalFileDrag(e.dataTransfer))return;
  e.preventDefault();const denied=overCollectionSidebar(e.target)||!canStage();e.dataTransfer.dropEffect=denied?'none':'copy';if(denied){dragDepth.current=0;setDragOver(false)}else setDragOver(true);
 };
 const onExternalLeave=(e:React.DragEvent)=>{
  if(!externalFileDrag(e.dataTransfer)&&!dragDepth.current)return;
  dragDepth.current=Math.max(0,dragDepth.current-1);if(!dragDepth.current)setDragOver(false);
 };
 const onExternalDrop=(e:React.DragEvent)=>{
  if(!externalFileDrag(e.dataTransfer))return;
  e.preventDefault();dragDepth.current=0;setDragOver(false);
  if(overCollectionSidebar(e.target))return;
  const bridge=api;if(!canStage()||!bridge)return;
  const files=Array.from(e.dataTransfer.files);
  if(!files.length){setError('Приложение не передало файлы. Сохраните оригинал и добавьте его через «Импорт».');return}
  void acceptMedia(()=>bridge.stageDroppedFiles(files),'Не удалось получить файлы. Сохраните оригинал и добавьте его через «Импорт».');
 };
 const importText=inlineTag.trim();
 const importTagChoices=tags.filter(t=>t.name.toLocaleLowerCase().includes(importText.toLocaleLowerCase())).map(t=>({name:t.name,id:t.id,create:false}));
 if(importText&&!tags.some(t=>t.name.toLocaleLowerCase()===importText.toLocaleLowerCase())&&!draftNewTags.some(t=>t.toLocaleLowerCase()===importText.toLocaleLowerCase()))importTagChoices.push({name:importText,id:'',create:true});
 const addImportTag=(entry:{name:string;id:string;create:boolean})=>{if(entry.create)setDraftNewTags(old=>old.includes(entry.name)?old:[...old,entry.name]);else setDraftTags(old=>setToggle(old,entry.id,true));setInlineTag('');setImportTagFocus(-1)};
 const importTagKeyboard=(e:React.KeyboardEvent<HTMLInputElement>)=>{if(e.nativeEvent.isComposing)return;if(e.key==='ArrowDown'&&importTagChoices.length){e.preventDefault();setImportTagFocus(i=>Math.min(i+1,importTagChoices.length-1))}else if(e.key==='ArrowUp'&&importTagChoices.length){e.preventDefault();setImportTagFocus(i=>Math.max(0,i-1))}else if(e.key==='Enter'&&!e.ctrlKey){e.preventDefault();const choice=importTagChoices[importTagFocus]??importTagChoices.find(t=>t.name.toLocaleLowerCase()===importText.toLocaleLowerCase());if(choice&&importText)addImportTag(choice)}};
 const placeMenu=(r:DOMRect,kind:Menu['kind'],data:Partial<Menu>={},at?:{x:number;y:number})=>{if(menu?.kind===kind&&kind!=='item'&&kind!=='entity'){setMenu(null);return}setMenu({kind,x:Math.max(8,Math.min(at?.x??r.left,window.innerWidth-(kind==='tags'?372:290)-8)),y:Math.min(at?.y??r.bottom+5,Math.max(8,window.innerHeight-345)),...data})};
 useLayoutEffect(()=>{
  if(menu?.kind!=='view')return;
  const place=()=>{
   const anchor=viewButton.current,popover=menuRef.current;if(!anchor||!popover)return;
   const rect=anchor.getBoundingClientRect(),width=popover.offsetWidth,height=popover.scrollHeight,padding=8,gap=5;
   const above=Math.max(0,rect.top-gap-padding),below=Math.max(0,window.innerHeight-rect.bottom-gap-padding);
   const higher=height>below&&above>below,maxHeight=higher?above:below;
   const left=Math.max(padding,Math.min(rect.right-width,window.innerWidth-width-padding));
   setViewPopupStyle({left,top:higher?rect.top-gap-Math.min(height,maxHeight):rect.bottom+gap,maxHeight});
  };
  place();window.addEventListener('resize',place);
  return()=>window.removeEventListener('resize',place);
 },[menu?.kind,inspector]);
 const showMenu=(ev:React.MouseEvent|React.KeyboardEvent,kind:Menu['kind'],data:Partial<Menu>={})=>{ev.preventDefault();ev.stopPropagation();placeMenu(ev.currentTarget.getBoundingClientRect(),kind,kind==='entity'&&data.group==='smart'&&ev.currentTarget instanceof HTMLElement?{...data,trigger:ev.currentTarget}:data,ev.type==='contextmenu'&&'clientX'in ev?{x:ev.clientX,y:ev.clientY}:undefined)};
 const readNotice=async(id:string)=>{
  if(readAllInFlight.current||readingNotices.current.has(id))return;
  const before=refRev.current;readingNotices.current.add(id);
  try{
   const {read}=await call<{read:string}>('notification.read',{id});
   setNotifications(old=>old.map(n=>n.id===read&&n.unread?{...n,unread:false}:n));
  }catch(e){setError(unknownError(e))}
  finally{readingNotices.current.delete(id);reconcileAfterMutation(before)}
 };
 const readAllNotices=async()=>{
  if(busy||readAllInFlight.current||!unreadNotices.length)return;
  const ids=new Set(unreadNotices.map(n=>n.id));
  readAllInFlight.current=true;
  try{
   await mutate(async()=>{
    await call<{affected:number}>('notification.read_all',{ids:[...ids]});
    setNotifications(old=>old.map(n=>n.unread&&ids.has(n.id)?{...n,unread:false}:n));
   });
  }finally{readAllInFlight.current=false}
 };
 const acknowledge=(id:string)=>{for(const n of rediscovered)if(n.card_id===id)void readNotice(n.id)};
 const openItem=(card:Card)=>{acknowledge(card.id);launch({kind:'preview',title:card.name,card})};

 const jumpFromReport=async(id:string)=>{
  const origin=modalCurrent.current;
  const report=origin?.kind==='import'?importReport:null;
  if(report&&(busy||importJumpInFlight.current))return;
  if(report)importJumpInFlight.current=true;
  try{
   const card=await call<Card>('item.info',{id});
   if(origin!==modalCurrent.current)return;
   setScope('all');setQuery({...emptyQuery,text:card.name});setActive(id);setActiveExtra(card);
   setSelection(new Set([id]));pendingFocus.current=id;setInspector(true);acknowledge(id);
   if(origin&&report){
    // Unlike close(), this deliberately preserves the grants for failed rows.
    setSuspendedImport({modal:origin,report,value,draftTags,draftCollection,draftNewTags,newCollectionName,fullVideoValidation});
    setImportReport(null);modalCurrent.current=null;setModal(null);
   }else close();
  }catch(e){if(origin===modalCurrent.current)setError(unknownError(e))}
  finally{if(report)importJumpInFlight.current=false}
 };
 const goPreview=async(direction:number)=>{
  if(modal?.kind!=='preview'||!modal.card||previewPage.current)return;const ix=cards.findIndex(c=>c.id===modal.card!.id);
  if(ix<0)return;let card:Card|undefined=cards[ix+direction];
  const cursor=direction>0?result?.next_page:result?.previous_page;
  if(!card&&cursor&&!pageBusy.current){
   previewPage.current=true;pageBusy.current=true;const epoch=queryEpoch.current;
   try{
    const next=await call<Search>('catalog.search',{query:JSON.parse(queryKey),page:cursor,sort});
    if(epoch!==queryEpoch.current)return;
    if(direction>0){setResult(old=>old?{...next,items:[...old.items,...next.items]}:next);card=next.items[0]}
    else {setResult(old=>prependPage(old,next));setPrependVersion(v=>v+1);card=next.items.at(-1)}
   }catch(e){if(stalePage(e))refreshStalePage();else setError(unknownError(e))}
   finally{previewPage.current=false;pageBusy.current=false}
  }
  if(card){acknowledge(card.id);setModal(current=>current?.kind==='preview'?{...current,title:card!.name,card}:current);setActive(card.id);setSelection(new Set([card.id]))}
 };
 const focusBoundary=async(edge:'first'|'last',extend:boolean,from:string)=>{
  if(!result||loading)return;
  const serial=++boundarySerial.current,epoch=++queryEpoch.current;
  bulkEpoch.current++;boundaryRunning.current=true;setMore(true);
  const query:Query=JSON.parse(queryKey);
  try{
   const seek=edge==='last'?!!result.next_page:!!result.previous_page;
   const target=seek?await call<Search>('catalog.search',{query,sort,page:rpcPage,...(edge==='last'?{edge:'last'}:{})}):result;
   if(epoch!==queryEpoch.current)return;
   const card=(edge==='last'?target.items.at(-1):target.items[0]);if(!card)return;
   if(extend){
    const fromAnchor=anchor.current??from;
    if(target.items.length===target.total){
     const index=target.items.findIndex(i=>i.id===fromAnchor);
     const start=index>=0?index:Math.max(0,target.items.findIndex(i=>i.id===from));
     setSelection(new Set((edge==='last'?target.items.slice(start):target.items.slice(0,start+1)).map(i=>i.id)));
     setBulkCards(new Map());
    }else{
     const range=new Map<string,SelectionCard>(),fallback=new Map<string,SelectionCard>();
     let seenAnchor=false,seenFrom=false,page:Page|null={limit:500,cursor:null};
     while(page){
      const response:SelectionPage=await call('catalog.selection',{query,sort,page});
      if(epoch!==queryEpoch.current)return;
      if(response.catalog_revision!==target.catalog_revision)throw new Error('stale_page: catalog changed while reading range');
      for(const row of response.items){
       if(edge==='first'){
        if(!seenFrom)fallback.set(row.id,row);
        seenFrom||=row.id===from;
        range.set(row.id,row);
        if(row.id===fromAnchor){seenAnchor=true;break}
       }else{
        seenFrom||=row.id===from;seenAnchor||=row.id===fromAnchor;
        if(seenAnchor)range.set(row.id,row);
        else if(seenFrom)fallback.set(row.id,row);
       }
      }
      page=edge==='first'&&seenAnchor?null:response.next_page;
     }
     const chosen=seenAnchor?range:fallback;
     if(!chosen.size)chosen.set(card.id,card);
     setBulkCards(chosen);setSelection(new Set(chosen.keys()));
    }
   }else{anchor.current=card.id;setBulkCards(new Map());setSelection(new Set([card.id]))}
   if(seek){refreshWindow.current={key:sort+':'+queryKey,edge};setResult(target)}
   setActive(card.id);setActiveExtra(null);setInspector(true);setFocusTarget({id:card.id,serial});
  }catch(e){if(epoch===queryEpoch.current){if(stalePage(e))refreshStalePage();else setError(unknownError(e))}}
  finally{if(serial===boundarySerial.current){boundaryRunning.current=false;setMore(false)}}
 };
 const renameItem=(card:Card)=>canMoveCard(card)&&!bulkIds&&launch({kind:'name',title:'Переименовать файл',initial:stem(card.name),path:card.own_path??card.external_path??undefined,help:!card.own_path&&card.external_path?"Будет переименован сам исходный файл в подключённой папке, а не только карточка.":undefined,nameAction:async name=>{useSavedCard(await call<Card>('item.rename',{id:card.id,name}))}});
 const editNote=(card:Card)=>{setMenu(null);setInspector(true);if(active!==card.id){setActive(card.id);setActiveExtra(card);setSelection(new Set([card.id]));setBulkCards(new Map());anchor.current=card.id}requestAnimationFrame(()=>document.getElementById('rs-file-note')?.focus())};
 const trash=(ids:string[])=>{if(!busy&&canMoveSelection(ids))launch({kind:'delete',title:'В системную корзину',ids})};
 const itemMenu=(ev:React.MouseEvent|React.KeyboardEvent,card:Card)=>showMenu(ev,'item',{card});
 const openOriginal=async(card:Card,action:'reveal'|'default'|'custom')=>{
  if(busy||!api||!session.live||card.state!=='available')return;
  setMenu(null);clearError();setBusy(true);
  try{const r=await api.openOriginal({id:card.id,action});if(!r.cancelled)noteNotice(action==='reveal'?(api?.platform==='linux'?'Команда открытия файлового менеджера отправлена':'Команда открытия Проводника отправлена'):'Команда открытия файла отправлена')}
  catch(e){setError(unknownError(e))}finally{setBusy(false)}
 };
 const originalAction=(card:Card,action:'reveal'|'default'|'custom',caption:string)=><button type="button" className="menu-item" disabled={card.state!=='available'||busy} data-rs-open-original={action} data-rs-open-id={card.id} onClick={()=>void openOriginal(card,action)}>{caption}</button>;
 const navigate=(id:string,caption:string,icon:string,entity?:Tag,group?:'collection'|'smart',seed?:Query)=><div className="nav-item" key={id}
   onDragOver={e=>{if(group==='collection'&&e.dataTransfer.types.includes('application/x-refshelf-card')){e.preventDefault();e.dataTransfer.dropEffect='copy'}}}
   onDrop={e=>{if(group!=='collection')return;const item=e.dataTransfer.getData('application/x-refshelf-card');if(!cards.some(c=>c.id===item))return;e.preventDefault();void assign(selection.has(item)?selected.map(c=>c.id):[item],{add_collections:[id]})}}>
   <button className={'nav-button'+(scope===id?' current':'')} aria-current={scope===id?'page':undefined} onClick={()=>changeScope(id,seed)}><Icon name={icon}/><span className="nav-label">{caption}</span></button>
   {entity&&<IconButton name="more" label={'Меню коллекции '+caption} extra="nav-more" onClick={e=>showMenu(e,'entity',{entity,group})}/>}
  </div>;
 const copySelected=async(mode:'files'|'active-pixels')=>{
  if(!api||!session.live||connecting)return;
  const ids=mode==='active-pixels'?(active?[active]:[]):Array.from(selection);
  if(!ids.length)return;
  try {
   const r=await api.copyMedia({ids,mode});
   if(r.copied.length)noteNotice(r.failed.length?'В буфере: '+r.copied.length+' · Не удалось: '+r.failed.length:mode==='files'?'Файлов в буфере: '+r.copied.length:'Скопировано в буфер обмена');
   if(r.failed.length){if(!r.copied.length)noteNotice('Не удалось скопировать в буфер.');setError(failureLines(r.failed).join(' · '))}
   else if(!r.copied.length){noteNotice('Файлы не скопированы.');setError('Ничего не скопировано в буфер обмена.')}
  }catch(e){noteNotice('Не удалось скопировать в буфер.');setError(unknownError(e))}
 };
 const exportIds=(id:string)=>selection.has(id)?Array.from(selection):[id];
 const ticketKey=(id:string)=>JSON.stringify([library?.id,revision,exportIds(id)]);
 const prepareExport=(id:string)=>{
  if(!api||!session.live||connecting||busy||exportInFlight.current)return;
  const key=ticketKey(id),now=Date.now(),current=dragTicket.current;
  if(current?.key===key&&(current.pending||current.expires>now))return;
  const ticket={key,token:null as string|null,expires:0,pending:true,failed:[] as ExchangeFailure[]};
  dragTicket.current=ticket;
  void api.prepareMediaDrag({ids:exportIds(id)}).then(r=>{
   if(dragTicket.current===ticket){if(r.busy){dragTicket.current=null;return}ticket.token=r.token;ticket.failed=r.failed;ticket.expires=Date.now()+4500;ticket.pending=false}
  }).catch(e=>{if(dragTicket.current===ticket){const message=unknownError(e);if(/drag already active/i.test(message)){dragTicket.current=null;return}ticket.failed=[{code:'drag_prepare',message}];ticket.expires=Date.now()+4500;ticket.pending=false}});
 };
 const startExport=(id:string)=>{
  if(!api||!session.live||connecting||exportInFlight.current)return;
  const ticket=dragTicket.current,now=Date.now();
  if(!ticket||ticket.key!==ticketKey(id)||ticket.pending||ticket.expires<=now){
   prepareExport(id);noteNotice('Готовим оригиналы. Попробуйте перетащить ещё раз.');return;
  }
  dragTicket.current=null;
  if(ticket.failed.length){setError(failureLines(ticket.failed).join(' · '));return}
  if(!ticket.token){setError('Нет доступных оригиналов для перетаскивания.');return}
  exportInFlight.current=true;
  // Electron must start its native drag during the trusted HTML dragstart, with no await before this call.
  void api.startMediaDrag({token:ticket.token}).then(r=>{
   if(r.failed.length)setError(failureLines(r.failed).join(' · '));
   else if(r.cancelled)noteNotice('Перетаскивание отменено.');
   else if(!r.started)setError('Не удалось начать перетаскивание.');
  }).catch(e=>setError(unknownError(e))).finally(()=>{exportInFlight.current=false});
 };
 const onClipboardKey=(e:KeyboardEvent)=>{
  // The selected cards can outlive element focus; body-focused shortcuts must reach the app.
  if(e.defaultPrevented||!document.hasFocus()||editableTarget(e.target)||!e.ctrlKey||e.altKey||e.metaKey)return;
  const key=e.key.toLowerCase();
  const clipboardCopy=key==='c'||e.code==='KeyC',clipboardPaste=key==='v'||e.code==='KeyV';
  if(!e.shiftKey&&clipboardPaste&&canStage()){
   e.preventDefault();if(!e.repeat){lastShortcutPaste.current=performance.now();void pasteIntoPrep()}return;
  }
  if((!modal||modal.kind==='preview')&&clipboardCopy&&session.live&&!connecting&&!(window.getSelection()?.toString())){
   const mode=e.shiftKey?'active-pixels':'files';
   if(mode==='active-pixels'?active!==null:selection.size>0){e.preventDefault();if(!e.repeat)void copySelected(mode);}
  }
 };
 useEffect(()=>{
  window.addEventListener('keydown',onClipboardKey);window.addEventListener('paste',onPaste);
  return()=>{window.removeEventListener('keydown',onClipboardKey);window.removeEventListener('paste',onPaste)};
 });
 const onKeyboard=(e:React.KeyboardEvent)=>{const target=e.target as HTMLElement;const editing=editableTarget(target);if(e.isDefaultPrevented())return;
  if(!session.live||connecting||modal)return;
  if(e.ctrlKey&&['k','f'].includes(e.key.toLowerCase())){e.preventDefault();searchRef.current?.focus();return}
  if(e.ctrlKey&&e.key.toLowerCase()==='i'){e.preventDefault();void chooseFiles();return}
  if(e.ctrlKey&&e.shiftKey&&e.key.toLowerCase()==='s'&&library){e.preventDefault();saveSmart();return}
  if(e.ctrlKey&&e.shiftKey&&e.key.toLowerCase()==='n'&&library){e.preventDefault();addCollection();return}
  if(!editing&&e.ctrlKey&&e.key.toLowerCase()==='a'&&library){e.preventDefault();void selectAll();return}
  if(!editing&&!e.ctrlKey&&!e.altKey&&!e.metaKey&&e.key.toLowerCase()==='t'&&library){e.preventDefault();if(e.shiftKey){const t=document.getElementById('tags-filter-button');if(t)placeMenu(t.getBoundingClientRect(),'tags')}else if(activeCard){setInspector(true);setInspectorTagsOpen(true)}return}
  if(!editing&&!e.ctrlKey&&!e.altKey&&!e.metaKey&&e.key.toLowerCase()==='c'&&activeCard){e.preventDefault();setInspector(true);setInspectorCollectionsOpen(true);return}
  if(!editing&&!e.ctrlKey&&!e.altKey&&!e.metaKey&&e.key.toLowerCase()==='f'&&(bulkIds||activeCard)){e.preventDefault();if(!e.repeat)toggleInspectorFavorite();return}
  if(!editing&&e.key==='F2'&&activeCard&&canMoveCard(activeCard)){e.preventDefault();if(!bulkIds)renameItem(activeCard)}
  if(!editing&&e.key==='Delete'&&selected.length){const ids=api?.platform==='linux'?selectionIds:selected.map(c=>c.id);if(canMoveSelection(ids)){e.preventDefault();trash(ids)}}
 };
 const chooseSearchTag=async(t:Tag&{create?:boolean},state:'include'|'exclude')=>{
  if(t.create){if(busy)return;await mutate(async()=>{const created=await call<Tag>('tag.create',{name:t.name});setTags(old=>old.some(item=>item.id===created.id)?old:[...old,created]);if(searchBoxRef.current?.contains(document.activeElement))searchRef.current?.focus();setQuery(q=>({...q,...tagOp(q,created.id,state),text:'',tag_logic:'signed'}));setTagSuggest(-2)});return}
  searchRef.current?.focus();setQuery(q=>({...q,...tagOp(q,t.id,state),text:'',tag_logic:'signed'}));setTagSuggest(-2);
 };
 const handleSearchKeys=(e:React.KeyboardEvent<HTMLInputElement>)=>{
  if(e.nativeEvent.isComposing)return;
  if(!e.shiftKey&&e.key==='ArrowDown'&&suggestions.length){e.preventDefault();setTagSuggest(i=>Math.max(0,Math.min(i+1,suggestions.length-1)));return}
  if(!e.shiftKey&&e.key==='ArrowUp'&&suggestions.length){e.preventDefault();setTagSuggest(i=>i<0?suggestions.length-1:Math.max(0,i-1));return}
  if(e.key==='Enter'&&!e.ctrlKey&&!e.altKey&&!e.metaKey){
   const term=tagKey(query.text);const found=suggestions[tagSuggest]??(term?tags.find(t=>tagKey(t.name)===term):undefined);
   if(found){e.preventDefault();void chooseSearchTag(found,e.shiftKey?'exclude':'include')}
   else setTagSuggest(-2);
  }
 };
 const confirmModal=async()=>{if(!modal||busy||modal.kind==='import'&&(importJumpInFlight.current||importRunning.current))return;
  if(['preview','manager','notifications'].includes(modal.kind))return close();
  if(modal.kind==='smartRule'){
   if(!value.trim()||ruleSaving.current)return;
   const target=modal.smartTarget;
   if(target){
    const latest=smart.find(item=>item.id===target.id);
    if(!latest||latest.name!==target.name||JSON.stringify(latest.query)!==JSON.stringify(target.query)){
     setError('Сохранённое правило изменилось. Закройте окно и откройте его снова.');return;
    }
   }
   ruleSaving.current=true;
   try{
    const ok=await mutate(async()=>{
     const saved=await call<Smart>(target?'smart.update':'smart.create',{...(target?{id:target.id}:{}),name:value.trim(),query:ruleDraft});
     setSmart(items=>items.some(item=>item.id===saved.id)?items.map(item=>item.id===saved.id?saved:item):[...items,saved]);
     if(!target||scope===saved.id)changeScope(saved.id,saved.query);
    },'Правило сохранено');
    if(ok)close();
   }finally{ruleSaving.current=false}
  }
  else if(modal.kind==='name'&&modal.nameAction&&value.trim()){const ok=await mutate(()=>modal.nameAction!(value.trim()),'Сохранено');if(ok)close()}
  else if(modal.kind==='delete'&&modal.ids?.length){const ok=await mutate(async()=>{const r=await call<{trashed:Array<{id:string}>;failed:Array<{id:string;message:string}>}>('item.trash',{ids:modal.ids});noteNotice('В корзине: '+r.trashed.length+' · Ошибки: '+r.failed.length);if(r.failed.length)setError(r.failed.map(f=>f.message).join(' · '));});if(ok){setSelection(new Set());setActive(null);close()}}
  else if(modal.kind==='collectionAdd'&&modal.collection&&draftSelected.length){const ok=await assign(draftSelected,{add_collections:[modal.collection.id]});if(ok)close()}
  else if(modal.kind==='import'&&modal.files?.length){
   const files=modal.files;
   const pending=importReport?importReport.failed.map(f=>files[f.index]).filter(Boolean):files;
   if(!pending.length)return close();
   const outcome:{report?:ImportReport}={};
   const run=makeImportRun(pending.map(file=>file.name));
   importRunning.current=true;setImportRun(run);
   let stop:(()=>void)|undefined,ok=false;
   try{
    stop=api?.onImportProgress?.(run.push);
    ok=await mutate(async()=>{
    let ids=draftTags.slice();let collectionId=draftCollection;
    // Preparation never writes. Creation starts only after the user confirms.
    for(const name of draftNewTags){const existing=tags.find(t=>t.name.toLocaleLowerCase()===name.toLocaleLowerCase());const tag=existing??await call<Tag>('tag.create',{name});ids=Array.from(new Set([...ids,tag.id]));setDraftTags(ids);setDraftNewTags(old=>old.filter(t=>t!==name))}
    if(collectionId==='__new__'){const name=newCollectionName.trim();if(!name)throw new Error('Введи название коллекции.');const c=await call<Tag>('collection.create',{name});collectionId=c.id;setDraftCollection(c.id)}
    const sources=pending.map(f=>({handle:f.handle,...(files.length===1&&value.trim()&&value.trim()!==stem(f.name)?{name:value.trim()+f.name.slice(stem(f.name).length)}:{})}));
    const r=await call<{added:unknown[];promoted:unknown[];duplicate:Array<{id:string;index:number}>;failed:ImportReport['failed']}>('item.import',{sources,tags:ids,collections:collectionId?[collectionId]:[],video_validation:fullVideoValidation?'full':'quick'});
    const originalIndex=(i:number)=>files.findIndex(f=>f.handle===pending[i]?.handle);
    const failed=r.failed.map(f=>({...f,index:originalIndex(f.index)}));
    const duplicates=r.duplicate.map(d=>({...d,index:originalIndex(d.index)}));
    outcome.report={added:(importReport?.added??0)+r.added.length,promoted:(importReport?.promoted??0)+r.promoted.length,duplicate:[...(importReport?.duplicate??[]),...duplicates],failed};
    });
   }catch(e){setError(unknownError(e))}
   finally{importRunning.current=false;run.close();try{stop?.()}finally{setImportRun(null)}}
   const report=outcome.report;
   if(ok&&report){
    const imported=report.added+report.promoted;
    if(imported&&!report.duplicate.length&&!report.failed.length&&!modal.exchangeNotes?.length){
     close();noteNotice('Импортировано: '+countLabel(imported));
    }else setImportReport(report);
   }
  }
 };
 const renameEntity=(g:'tag'|'collection'|'smart',entity:Tag)=>nameDialog('Переименовать «'+entity.name+'»',entity.name,async name=>{if(g==='smart')await call('smart.update',{id:entity.id,name,query:(entity as Smart).query});else await call(g+'.rename',{id:entity.id,name})});
 const removeEntity=async(g:'tag'|'collection'|'smart',entity:Tag)=>{
  let dependencies:Smart[]|undefined;
  if(g==='tag'){
   try{dependencies=tagDeletionPlan(await call<Smart[]>('smart.list'),entity.id)}catch(e){setError(unknownError(e));return}
  }
  launch({kind:'name',deleteEntity:true,tagDependencies:dependencies,title:'Удалить «'+entity.name+'»?',initial:entity.name,nameAction:async()=>{
   await call(g+'.delete',dependencies===undefined?{id:entity.id}:{id:entity.id,update_dependents:dependencies});
   if(g==='tag'){setQuery(q=>({...q,include:q.include.filter(id=>id!==entity.id),exclude:q.exclude.filter(id=>id!==entity.id)}));setTagSuggest(-2)}
   if(scope===entity.id)changeScope('all');
  }});
 };
 const activeIds=selectionIds;
 const title=collection?.name??smartCollection?.name??(scope==='favorites'?'Избранное':scope==='untagged'?'Без тегов':'Все файлы');
 const filterActive=!!(query.types.length||query.favorite||query.untagged);
 const openMoreCollection=()=>{if(collection)launch({kind:'collectionAdd',title:'Добавить в «'+collection.name+'»',collection})};
 const mainError=error?<div className="rs-error" role="alert">{error} <button type="button" onClick={clearError} aria-label="Закрыть сообщение">×</button></div>:null;
 return <ThumbnailContext.Provider value={thumbnailQueue}><div ref={rootRef} onKeyDown={onKeyboard} onDragEnter={onExternalEnter} onDragOver={onExternalOver} onDragLeave={onExternalLeave} onDrop={onExternalDrop}>
  <div className={'shell'+(!inspector?' no-inspector':' inspector-open')}>
   <aside className={'sidebar'+(nav?' open':'')} aria-label="Навигация медиатеки">
    <IconButton name="x" label="Закрыть навигацию" extra="sidebar-close" onClick={()=>setNav(false)}/>
    <nav aria-label="Библиотека">{navigate('all','Все файлы','grid')}{navigate('favorites','Избранное','star')}{navigate('untagged','Без тегов','tag')}</nav>
    <div className="group-label">Коллекции<IconButton name="plus" label="Создать коллекцию" onClick={addCollection}/></div>
    <nav aria-label="Ручные коллекции">{collections.map(c=>navigate(c.id,c.name,'folder',c,'collection'))}</nav>
    <div className="group-label">Умные коллекции<IconButton name="plus" label="Создать умную коллекцию" onClick={()=>openSmartRule(emptyQuery)}/></div>
    <nav aria-label="Умные коллекции">{smart.map(c=>navigate(c.id,c.name,'smart',c,'smart',c.query))}</nav>
    <div className="sidebar-bottom">{api?.listSources&&<button type="button" className="nav-button" aria-disabled={connecting||busy||staging||!!modal} onClick={()=>{
     if(!session.live||connecting||busy||staging||modalCurrent.current||exchangeGate.current||exportInFlight.current||importJumpInFlight.current)return;
     sourceRevision.current=refRev.current;launch({kind:'sources',title:'Подключённые папки'});
    }}><Icon name="folder"/><span>Подключённые папки</span></button>}<button className="nav-button" onClick={()=>launch({kind:'manager',group:'tag',title:'Теги'})}><Icon name="tag"/><span>Управление тегами</span></button><button className="nav-button" onClick={()=>launch({kind:'notifications',title:'Уведомления'})}><Icon name="info"/><span>Уведомления {unreadNotices.length||''}</span></button><button className="nav-button" aria-disabled={connecting||busy||staging||!!modal||!!suspendedImport}
    title={suspendedImport?'Сначала вернитесь к результатам импорта и закройте их.':undefined} onClick={()=>{
     if(connecting||busy||staging||modalCurrent.current||suspendedImport||exchangeGate.current||exportInFlight.current||importJumpInFlight.current)return;
     void leave();
    }}><Icon name="folder"/><span>Открыть другую библиотеку</span></button></div>
   </aside>
   <div className="nav-scrim" onClick={()=>setNav(false)}></div>
   <main className="workspace">
    <div className="page-heading"><IconButton name="menu" label="Открыть коллекции" extra="mobile-nav" onClick={()=>setNav(true)}/><h1>{title}</h1><span className="total" aria-live="polite">{countLabel(result?.total??0)}</span><span className="spacer"/>{collection&&button('Добавить файлы',openMoreCollection,'btn outline')}{suspendedImport?button('К результатам импорта',resumeImport,'btn primary'):button('＋ Импорт',()=>void chooseFiles(),'btn primary')}</div>
    <div className="toolbar">
     <div ref={searchBoxRef} className="search" onKeyDown={handleSearchCompositeKeys} onBlur={handleSearchBlur}><Icon name="search" small/>
      <input ref={searchRef} role="combobox" aria-label="Поиск по имени, заметке и тегам" aria-autocomplete="list" aria-expanded={tagSuggest>=-1&&suggestions.length>0} aria-controls={tagSuggest>=-1&&suggestions.length?'rs-search-tag-options':undefined} aria-activedescendant={suggestions[tagSuggest]?'rs-search-tag-option-'+tagSuggest:undefined} placeholder="Поиск файлов и тегов" value={query.text} onClick={()=>{if(tagSuggest===-2)setTagSuggest(-1)}} onChange={e=>{setQuery(q=>({...q,text:e.target.value}));setTagSuggest(-1)}} onKeyDown={handleSearchKeys}/>
      {query.text&&<IconButton name="x" label="Очистить поиск" onClick={()=>{setQuery(q=>({...q,text:''}));searchRef.current?.focus();setTagSuggest(-2)}}/>}
      <div className="rs-search-combine" role="group" aria-label="Логика тегов поиска">{(['AND','OR'] as const).map(mode=><button type="button" key={mode} aria-pressed={query.match===mode} title={(mode==='AND'?'Верны все условия, включая исключения':'Верно хотя бы одно условие, включая исключения')+' · Ctrl+Alt+O'} onClick={()=>{chooseTagMatch(mode);setTagSuggest(-2)}}>{mode}</button>)}</div>
      {tagSuggest>=-1&&suggestions.length>0&&<div className="tag-suggestions"><div id="rs-search-tag-options" role="listbox" aria-label="Подсказки тегов">{suggestions.map((t,i)=><div className="rs-search-suggestion-row" role="presentation" key={t.id||'new'}>
       <button type="button" id={'rs-search-tag-option-'+i} role="option" aria-selected={i===tagSuggest} aria-label={t.create?'Создать тег '+t.name:'Включить тег '+t.name} className={'tag-suggestion'+(t.create?' suggestion-create':'')} onClick={e=>void chooseSearchTag(t,e.shiftKey?'exclude':'include')}><Icon name="plus" small/><span className="suggestion-name">{t.create?'Создать «'+t.name+'»':t.name}</span>{query.include.includes(t.id)&&<Icon name="check" small/>}</button>

      </div>)}</div><div className="suggestion-help">Enter включает · Shift+Enter или Shift+щелчок исключает</div></div>}
     </div>
     <button id="tags-filter-button" className={'btn'+(query.include.length+query.exclude.length?' active':'')} onClick={e=>showMenu(e,'tags')} aria-expanded={menu?.kind==='tags'}><Icon name="tag" small/>Теги{query.include.length+query.exclude.length>0?' '+(query.include.length+query.exclude.length):''}</button>
     <button className={'btn'+(filterActive?' active':'')} onClick={e=>showMenu(e,'filters')} aria-expanded={menu?.kind==='filters'}><Icon name="filter" small/>Фильтры</button>
     <button className="btn" title="Сортировка" onClick={e=>showMenu(e,'sort')}><Icon name="sort" small/><span className="sort-label">{sortLabels[sort]}</span></button>
     <button ref={viewButton} className="icon-btn rs-view-trigger" type="button" aria-label="Вид сетки" aria-haspopup="dialog" aria-expanded={menu?.kind==='view'} title="Вид сетки" onClick={e=>showMenu(e,'view')}><Icon name="grid"/></button>
     <IconButton name="bookmark" label="Сохранить поиск как умную коллекцию" onClick={saveSmart}/>
     <IconButton name="panel" label="Свойства файла" pressed={inspector} onClick={()=>setInspector(x=>!x)}/>
    </div>
    {(query.text||query.include.length||query.exclude.length||filterActive||smartCollection)&&<div className="filter-chips">
     {query.text&&<span className="chip">{query.text}<button type="button" aria-label="Убрать текст поиска" onClick={()=>setQuery(q=>({...q,text:''}))}><Icon name="x" small/></button></span>}
     {signedChips.map(({id,state},i)=>{const excluded=state==='exclude';return <React.Fragment key={id}>
      {i>0&&<span className="filter-join">{legacyTagLogic&&excluded?'AND':query.match}</span>}
      <span className={'chip'+(excluded?' exclude':'')}><button type="button" className="rs-tag-chip-mode rs-tag-chip-label" title={excluded?'Щелчок включает тег':'Shift+щелчок исключает тег'} onClick={e=>setTag(id,e.shiftKey?'exclude':'include')}>{excluded?'NOT ':''}{tagById(id)}</button><button type="button" aria-label={(excluded?'Убрать исключение ':'Убрать ')+tagById(id)} onClick={()=>setTag(id,'none')}><Icon name="x" small/></button></span>
     </React.Fragment>})}
     {legacyTagLogic&&query.exclude.length>0&&<span className="rs-mini" title="В этой сохранённой коллекции исключения действуют на весь фильтр. Нажмите AND или OR в поиске, чтобы изменить способ объединения условий.">Старое правило</span>}
     {query.types.map(t=><span key={t} className="chip">{formatKind(t)}<button type="button" aria-label="Убрать фильтр типа" onClick={()=>setQuery(q=>({...q,types:setToggle(q.types,t,false)}))}><Icon name="x" small/></button></span>)}
     {query.favorite&&<span className="chip">Избранное<button type="button" aria-label="Убрать фильтр избранного" onClick={()=>setQuery(q=>({...q,favorite:false}))}><Icon name="x" small/></button></span>}
     {query.untagged&&<span className="chip">Без тегов<button type="button" aria-label="Убрать фильтр без тегов" onClick={()=>setQuery(q=>({...q,untagged:false}))}><Icon name="x" small/></button></span>}
     {button('Сбросить',filterReset,'btn tiny')}
    </div>}
    {connectionError}
    {!modal&&mainError}
    {!cards.length?(<div className="gallery-scroll"><div className="empty-state"><Icon name={collection?'folder':'search'}/><h2>{loading?'Загрузка…':collection?'В коллекции пока нет файлов':'Ничего не найдено'}</h2><p>{loading?'Читаем данные библиотеки':collection?'Добавьте файлы из медиатеки или импортируйте новые.':'Попробуйте убрать часть условий или импортировать файлы.'}</p>{!loading&&<div className="row">{collection?button('Добавить из медиатеки',openMoreCollection,'btn primary'):button('Сбросить фильтры',filterReset,'btn outline')}{button('Импортировать',()=>void chooseFiles())}</div>}</div></div>):<Gallery items={cards} selection={selection} active={active} revision={revision} cellSize={cellSize} layout={layout} onSelect={toggle} onOpen={openItem} onMenu={itemMenu} onMore={()=>void loadMore()} hasMore={!!result?.next_page} hasPrevious={!!result?.previous_page} loadingMore={more} unreadIds={unreadIds} onBoundary={(edge,extend,from)=>void focusBoundary(edge,extend,from)} onPrevious={()=>void loadPrevious()} focusTarget={focusTarget} prependVersion={prependVersion} onPrepareExport={prepareExport} onStartExport={startExport}/>}
   </main>
   {inspector&&<aside className="inspector" aria-label={bulkIds?'Свойства выбранных файлов':'Свойства выбранного файла'}>
    <div className="inspector-header"><span>{bulkIds?'Свойства группы':'Свойства файла'}</span><span className="spacer"/>
     {bulkIds?<button type="button" className="icon-btn rs-favorite-button rs-bulk-favorite" aria-label={bulkFavoriteLabel}
      title={bulkFavoriteState==='mixed'?'Часть файлов уже в избранном. '+bulkFavoriteLabel:bulkFavoriteLabel}
      aria-pressed={bulkFavoriteState} aria-disabled={!bulkFresh||busy} onClick={toggleInspectorFavorite}>
       <Icon name="star"/>{bulkFavoriteState==='mixed'&&<span className="rs-fav-mixed-fill" aria-hidden="true"><Icon name="star"/></span>}
      </button>:activeCard&&<><IconButton name="star" label={activeCard.favorite?'Убрать из избранного':'В избранное'} pressed={activeCard.favorite} extra="rs-favorite-button" onClick={toggleInspectorFavorite}/><IconButton name="more" label="Действия с выбранным файлом" onClick={e=>itemMenu(e,activeCard)}/></>}
     <IconButton name="x" label="Закрыть свойства" onClick={()=>setInspector(false)}/>
    </div>
    {!activeCard&&!bulkIds?<div className="inspector-empty"><Icon name="image"/><p>Выберите файл в сетке,<br/>чтобы посмотреть его свойства</p></div>:<>
     {bulkIds&&<div className="rs-bulk-heading"><p className="rs-selection" role="status">Выбрано: {bulkIds.length}</p><button type="button" className="btn tiny" onClick={clearInspectorSelection}>Очистить выделение</button></div>}
     {activeCard&&<><button type="button" className="inspector-preview rs-preview-button" aria-label={bulkIds?'Предпросмотр файла '+activeCard.name:'Открыть предпросмотр'} onClick={()=>openItem(activeCard)}><Media item={activeCard} revision={revision}/></button>
      {bulkIds&&<p className="rs-bulk-preview-caption" title={activeCard.name}>Предпросмотр: {activeCard.name}</p>}</>}
     <div className="inspector-body">
      {!bulkIds&&activeCard&&<><div className="row"><h2 className="file-title">{activeCard.name}</h2>{canMoveCard(activeCard)&&<IconButton name="edit" label="Переименовать файл" onClick={()=>renameItem(activeCard)}/>}</div>
      <div className="file-extension">{formatKind(activeCard.media_type)} {size(activeCard.byte_size)} {activeCard.state!=='available'?' · Файл недоступен':''}</div></>}
      {bulkError&&<div className="rs-bulk-read-error" role="status"><p>{bulkError}</p><button type="button" className="btn tiny" onClick={()=>reloadBulk(n=>n+1)}>Повторить</button></div>}
      <InspectorTags tags={tags} targets={assignmentTargets} open={inspectorTagsOpen} onOpen={setInspectorTagsOpen}
       onAdd={async t=>assignTag(activeIds,t,t.create===true,false)} onRemove={async t=>assignTag(activeIds,t,false,true)}/>
      <InspectorTags group="collection" tags={collections} targets={assignmentTargets} open={inspectorCollectionsOpen} onOpen={setInspectorCollectionsOpen}
       onAdd={async t=>mutate(async()=>{const c=t.create?await call<Tag>('collection.create',{name:t.name}):t;if(t.create)setCollections(prev=>prev.some(item=>item.id===c.id)?prev:[...prev,c]);await applyAssignment(activeIds,{add_collections:[c.id]})})}
       onRemove={async t=>assign(activeIds,{remove_collections:[t.id]})}/>
      {bulkIds?<InspectorBulkNote ids={bulkIds} metadata={bulkMetadata} ready={bulkFresh} busy={busy}
       onSave={(note,expectedRevision)=>editBulk(bulkIds,{note},expectedRevision)}/>:
       activeCard&&<InspectorNote card={activeCard} drafts={noteDrafts.current} busy={busy} onSave={(id,note)=>mutate(async()=>{useSavedCard(await call<Card>('item.edit',{id,note}))},'Заметка сохранена')}/>}
     </div>
    </>}
   </aside>}
  </div>
  {menu&&<div className={'popover rs-item-menu'+(menu.kind==='tags'?' wide':menu.kind==='view'?' rs-view-menu':'')} ref={menuRef} style={menu.kind==='view'?viewPopupStyle:{left:menu.x,top:menu.y,maxWidth:'calc(100vw - 16px)',maxHeight:`calc(100dvh - ${menu.y+8}px)`}} role="dialog" aria-label={menu.kind==='view'?'Вид сетки':'Действия'}>
   {menu.kind==='tags'&&<TagFilterPopup tags={tags} query={query} onToggle={togglePopupTag} onMatch={chooseTagMatch} onToggleMatch={toggleTagMatch} onClear={clearPopupTags}/>}
   {menu.kind==='filters'&&<><div className="pop-title">Фильтры</div>{['image','gif','video'].map(k=><label key={k} className="check-row"><input type="checkbox" checked={query.types.includes(k)} onChange={e=>setQuery(q=>({...q,types:setToggle(q.types,k,e.target.checked)}))}/>{formatKind(k)}</label>)}<label className="check-row"><input type="checkbox" checked={query.favorite} onChange={e=>setQuery(q=>({...q,favorite:e.target.checked}))}/>Избранное</label><label className="check-row"><input type="checkbox" checked={query.untagged} onChange={e=>setQuery(q=>({...q,untagged:e.target.checked}))}/>Без тегов</label></>}
   {menu.kind==='sort'&&<><div className="pop-title">Сортировка</div>{(Object.keys(sortLabels) as Sort[]).map(k=><button key={k} className={'menu-item'+(sort===k?' selected':'')} onClick={()=>{setSort(k);setMenu(null)}}>{sortLabels[k]}</button>)}</>}
   {menu.kind==='view'&&<><div className="pop-title">Вид сетки</div>{([['tiles','Плитки'],['square','Квадратная сетка'],['natural','По пропорциям']] as const).map(([mode,label])=><button type="button" key={mode} className={'menu-item'+(layout===mode?' selected':'')} aria-pressed={layout===mode} onClick={()=>setLayout(mode)}>{label}</button>)}<label className="view-size">Размер карточек<input aria-label="Размер карточек" type="range" min="130" max="300" step="10" value={cellSize} onChange={e=>setCellSize(Number(e.target.value))}/></label></>}
   {menu.kind==='item'&&menu.card&&<>{button('Предпросмотр',()=>openItem(menu.card!),'menu-item')}{originalAction(menu.card,'reveal',api?.platform==='linux'?'Показать в файловом менеджере':'Показать в Проводнике')}{originalAction(menu.card,'default','Открыть в приложении по умолчанию')}{originalAction(menu.card,'custom','Открыть с помощью…')}{canMoveCard(menu.card)&&!bulkIds&&button('Переименовать',()=>renameItem(menu.card!),'menu-item')}{!bulkIds&&button('Заметка',()=>editNote(menu.card!),'menu-item')}{canMoveSelection(selection.has(menu.card!.id)?activeIds:[menu.card!.id])&&button('В системную корзину',()=>trash(selection.has(menu.card!.id)?activeIds:[menu.card!.id]),'menu-item danger')}</>}
   {menu.kind==='entity'&&menu.entity&&menu.group&&<>{menu.group==='smart'&&button('Изменить правило',()=>editSmartRule(menu.entity!,menu.trigger),'menu-item')}{button('Переименовать',()=>renameEntity(menu.group!,menu.entity!),'menu-item')}{button('Удалить коллекцию',()=>removeEntity(menu.group!,menu.entity!),'menu-item danger')}</>}
  </div>}
  {dragOver&&!modal&&<div className="drag-overlay rs-external-drag" aria-hidden="true"><Icon name="upload"/><h2>Добавить в медиатеку</h2><p>Отпустите изображения, GIF или видео</p></div>}
  {modal?.kind==='sources'&&api&&<ConnectedSourcesDialog bridge={api} onClose={close}
   onError={problem=>{if(session.live&&endsConnection(problem.code))onLost(problem)}}
   onChanged={()=>{reconcileAfterMutation(sourceRevision.current);sourceRevision.current=refRev.current}}/>}
  {modal&&modal.kind!=='sources'&&<dialog ref={dialogRef} aria-labelledby={modal.kind==='smartRule'?'rs-smart-dialog-title':undefined} className={'dialog '+(dragOver&&modal.kind==='import'?'rs-import-drag-ready ':'')+(modal.kind==='preview'?'preview-dialog':modal.kind==='import'?'import-review':modal.kind==='collectionAdd'?'collection-picker':modal.kind==='smartRule'?'rs-smart-dialog':'')} onPointerDown={e=>{backdropPressed.current=e.button===0&&pointerOnBackdrop(e)}}
   onPointerCancel={()=>{backdropPressed.current=false}}
   onClick={e=>{
    const allowed=backdropPressed.current&&pointerOnBackdrop(e);
    backdropPressed.current=false;
    if(!allowed||busy||connecting||staging||error||ruleSaving.current)return;
    const dismissible=modal.kind==='preview'||modal.kind==='manager'||modal.kind==='smartRule'||
     modal.kind==='notifications'&&!readingNotices.current.size||
     modal.kind==='collectionAdd'&&!pickerBusy&&!draftSelected.length||
     modal.kind==='name'&&!modal.deleteEntity;
    if(dismissible)close();
   }} onCancel={e=>{e.preventDefault();if(!busy&&!ruleSaving.current)close()}} onKeyDown={e=>{if(modal.kind==='smartRule'&&e.key==='Escape'&&!e.nativeEvent.isComposing){e.preventDefault();if(!busy&&!ruleSaving.current)close();return}if(e.ctrlKey&&e.key==='Enter'){e.preventDefault();void confirmModal()}if(modal.kind==='preview'&&['ArrowLeft','ArrowRight'].includes(e.key)&&!['VIDEO','BUTTON'].includes((e.target as HTMLElement).tagName)){e.preventDefault();void goPreview(e.key==='ArrowLeft'?-1:1)}}}>
   <div className="dialog-header"><h2 id={modal.kind==='smartRule'?'rs-smart-dialog-title':undefined}>{modal.title}</h2>{!busy&&<IconButton name="x" label="Закрыть" onClick={close}/>}</div>
   <form className="dialog-body rs-form" onSubmit={e=>{e.preventDefault();void confirmModal()}}>
    {modal.kind==='smartRule'&&<SmartRuleFields name={value} setName={setValue} rule={ruleDraft} setRule={setRuleDraft} tags={tags} collections={collections} revision={revision} count={countRule} formatCount={countLabel} disabled={busy}/>}
    {modal.kind==='preview'&&modal.card&&<><div className="large-media rs-media"><Media item={modal.card} revision={revision} controls/></div><div className="rs-card-preview-actions">{button('← Предыдущий',()=>void goPreview(-1))}{button('Следующий →',()=>void goPreview(1))}</div></>}
    {modal.kind==='name'&&modal.deleteEntity&&<><p>{modal.tagDependencies!==undefined?'Тег будет снят со всех карточек. Файлы останутся на диске.':'Запись будет удалена из медиатеки. Файлы останутся на диске.'}</p>{!!modal.tagDependencies?.length&&<div className="rs-dialog-options"><p><strong>Тег используется в умных коллекциях:</strong></p><ul>{modal.tagDependencies.map(c=><li key={c.id}>{c.name}</li>)}</ul><p>Удалить также условия с этим тегом? Состав этих коллекций изменится; если других условий не останется, коллекция может показать все файлы. Сами коллекции сохранятся.</p></div>}</>}{modal.kind==='name'&&!modal.deleteEntity&&<input autoFocus type="text" aria-label="Название" value={value} maxLength={200} required onChange={e=>setValue(e.target.value)}/>}
    {modal.help&&<p className="rs-mini">{modal.help}</p>}{modal.kind==='name'&&modal.path&&<div className="rs-path" aria-label="Путь к файлу">Путь: {modal.path}</div>}
    {modal.kind==='delete'&&<p>Выбрано файлов: <strong>{modal.ids?.length}</strong>. Отправить оригиналы выбранных карточек в системную корзину? Это не просто скрытие карточки.</p>}
    {modal.kind==='notifications'&&<div className="rs-dialog-options">{unreadNotices.length===0?<p>Нет непрочитанных уведомлений.</p>:unreadNotices.map(n=><div key={n.id} className="rs-notice">
     <div>{n.kind==='rediscovered'?'Файл снова найден':n.kind==='own_restored'?'Оригинал восстановлен':n.kind==='source_readded'?'Файл вернулся из источника':n.kind==='source_online'?'Папка снова доступна':n.kind==='primary_changed'?'Изменился путь к оригиналу':'Обновление медиатеки'}</div>
     <div className="rs-notice-path">{n.path}</div>{n.card_id&&button('К карточке',()=>void jumpFromReport(n.card_id!),'btn tiny')}{button('Отметить прочитанным',()=>void readNotice(n.id),'btn tiny')}
    </div>)}</div>}{modal.kind==='manager'&&<><div className="rs-dialog-options">{tags.map(t=><div className="check-row rs-nav-manager" key={t.id}>{t.name}<div className="rs-action-cluster"><IconButton name="edit" label={'Переименовать '+t.name} onClick={()=>renameEntity('tag',t)}/><IconButton name="trash" label={'Удалить '+t.name} onClick={()=>removeEntity('tag',t)}/></div></div>)}</div>{button('Создать тег',addTag,'btn outline')}</>}
    {modal.kind==='collectionAdd'&&<><input autoFocus type="text" aria-label="Найти файлы в медиатеке" value={pickerText} onChange={e=>setPickerText(e.target.value)}/><div className="collection-file-options">{pickerItems.map(i=><label key={i.id} className={'collection-choice'+(draftSelected.includes(i.id)?' chosen':'')}><input type="checkbox" disabled={i.collections.includes(modal.collection!.id)} checked={i.collections.includes(modal.collection!.id)||draftSelected.includes(i.id)} onChange={e=>setDraftSelected(s=>setToggle(s,i.id,e.target.checked))}/><div className="thumb"><Media item={i} revision={revision} tier={thumbnailSize(128)}/></div><span className="collection-choice-name">{i.name}</span></label>)}</div>{pickerNext&&<button type="button" className="btn rs-load-more" disabled={pickerBusy} onClick={()=>void morePicker()}>{pickerBusy?'Загрузка…':'Показать ещё'}</button>}</>}
    {modal.kind==='import'&&importRun&&<ImportProgressPanel run={importRun}/>}
    {modal.kind==='import'&&(importReport?<div className="rs-report" role="status">
     <p className="rs-import-summary">Добавлено: {importReport.added} · Перенесено из внешних: {importReport.promoted} · Дубли: {importReport.duplicate.length} · Ошибки: {importReport.failed.length}</p>
     {importReport.duplicate.map(d=><div key={d.id+'-'+d.index} className="check-row"><span>{modal.files?.[d.index]?.name}: файл уже есть</span>{button('К карточке',()=>void jumpFromReport(d.id),'btn tiny')}</div>)}
     {importReport.failed.map((f,i)=><div key={f.index+'-'+i} className="rs-warning">{modal.files?.[f.index]?.name??'Файл'}: {importFailureText(f)}</div>)}
     {!!modal.exchangeNotes?.length&&<div className="rs-exchange-notes">{modal.exchangeNotes.map((n,i)=><p key={i}>{n}</p>)}</div>}
    </div>:<><p>{dragOver?'Отпустите файлы, чтобы добавить их к партии.':'Назначьте теги и коллекцию перед добавлением.'}</p>{staging&&<p role="status">Читаем файлы…</p>}{!!modal.exchangeNotes?.length&&<div className="rs-exchange-notes" role="status">{modal.exchangeNotes.map((n,i)=><p key={i}>{n}</p>)}</div>}<div className="import-review-layout">
     <ImportReviewFiles files={modal.files} paused={!!importRun}/>
     <div className="import-metadata">{modal.files?.length===1?<><label className="field-label" htmlFor="import-name">Название файла</label><input id="import-name" type="text" value={value} onChange={e=>setValue(e.target.value)}/></>:<div className="import-batch-note">Пакетное добавление. Исходные названия сохранятся.</div>}
      <label className="field-label" htmlFor="import-tag-input">Теги</label>
      <div className="import-selected-tags">{draftTags.map(id=><span className="tag-pill" key={id}>{tagById(id)}<button type="button" className="icon-btn" tabIndex={-1} aria-label={'Убрать '+tagById(id)} onClick={()=>setDraftTags(old=>setToggle(old,id,false))}><Icon name="x" small/></button></span>)}{draftNewTags.map(t=><span className="tag-pill" key={t}>{t} (новый)<button type="button" className="icon-btn" tabIndex={-1} aria-label={'Убрать '+t} onClick={()=>setDraftNewTags(old=>old.filter(n=>n!==t))}><Icon name="x" small/></button></span>)}</div>
      <input id="import-tag-input" role="combobox" aria-controls="import-tag-options" aria-expanded={!!importText} aria-autocomplete="list" aria-activedescendant={importTagFocus>=0?'rs-import-option-'+importTagFocus:undefined} type="text" value={inlineTag} placeholder="Найти или создать тег…" onChange={e=>{setInlineTag(e.target.value);setImportTagFocus(-1)}} onKeyDown={importTagKeyboard}/>
      {importText&&<div id="import-tag-options" className="tag-suggestions inline rs-input-options" role="listbox" aria-label="Теги для импорта">{importTagChoices.map((t,i)=><button type="button" role="option" aria-selected={i===importTagFocus} id={'rs-import-option-'+i} tabIndex={-1} className={'tag-suggestion'+(t.create?' suggestion-create':'')} key={t.id||'new'} onClick={()=>addImportTag(t)}><Icon name={t.create?'plus':'tag'} small/>{t.create?'Создать «'+t.name+'»':t.name}</button>)}</div>}
      <label className="field-label" htmlFor="import-collection">Коллекция</label><select id="import-collection" value={draftCollection} onChange={e=>setDraftCollection(e.target.value)}><option value="">Без коллекции</option>{collections.map(c=><option key={c.id} value={c.id}>{c.name}</option>)}<option value="__new__">＋ Новая коллекция</option></select>
      {draftCollection==='__new__'&&<input id="import-collection-name" type="text" placeholder="Название новой коллекции" aria-label="Название новой коллекции" value={newCollectionName} onChange={e=>setNewCollectionName(e.target.value)}/>}
      {modal.files?.some(f=>f.media_type==='video'||/\.(mp4|webm)$/i.test(f.name))&&<label className="rs-video-validation"><input type="checkbox" checked={fullVideoValidation} onChange={e=>setFullVideoValidation(e.target.checked)}/> Полная проверка видео <small className="rs-mini">Медленнее, проверяет всю запись</small></label>}
     </div>
    </div></>)}
    {mainError}
    <div className="dialog-actions">{!busy&&button(importReport||['preview','manager','notifications'].includes(modal.kind)?'Закрыть':'Отмена',close)}{modal.kind==='import'&&!importReport&&!busy&&button('Добавить ещё',()=>void chooseMoreFiles(),'btn outline')}
     {modal.kind==='notifications'&&unreadNotices.length>0&&<button type="button" className="btn primary" disabled={busy} onClick={()=>void readAllNotices()}>Прочитать все</button>}
     {!['preview','manager','notifications'].includes(modal.kind)&&(!importReport||importReport.failed.length>0)&&<button type="submit" className={'btn '+(modal.kind==='delete'||modal.deleteEntity?'danger':'primary')} disabled={busy||staging||(modal.kind==='collectionAdd'&&!draftSelected.length)||(modal.kind==='smartRule'&&!value.trim())}>{busy?(modal.kind==='import'?'Импортируем '+countLabel(importReport?.failed.length??modal.files?.length??0)+'…':'Подождите…'):importReport?'Повторить неудачные':modal.kind==='import'||modal.kind==='collectionAdd'?'Добавить':modal.kind==='delete'?'В корзину':modal.tagDependencies?.length?'Удалить тег и условия':modal.deleteEntity?'Удалить':'Сохранить'}</button>}
    </div>
   </form>
  </dialog>}
  {notice&&<div className="toast" role="status" aria-live="polite">{notice}</div>}
 </div></ThumbnailContext.Provider>
}
createRoot(document.getElementById('root')!).render(<App/>);
