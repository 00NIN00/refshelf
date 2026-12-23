import {useEffect,useRef,useState,type MouseEvent} from 'react';
import {IconButton} from './Gallery';
import {formatProgressEta,makeProgressEta} from './progressEta';
import {connectionProblem,describeProblem,type ConnectedSource,type ConnectionProblem,type SourceProgress,type SourceScanIssue,type SourceScanReport} from './model';

type SourceBridge=Pick<NonNullable<Window['refshelf']>,'listSources'|'connectSource'|'scanSources'|'disconnectSource'|'onSourceProgress'>;
type Operation='load'|'connect'|'scan'|'disconnect';
const availability:Record<ConnectedSource['availability'],string>={
 online:'Доступна',
 root_offline:'Диск или папка недоступны',
 permission_denied:'Нет доступа к папке',
 unverified:'Ещё не проверялась',
};
const issueText=(issue:SourceScanIssue)=>issue.message||issue.code;
const onBackdrop=(event:MouseEvent<HTMLDialogElement>)=>{
 if(event.target!==event.currentTarget)return false;
 const rect=event.currentTarget.getBoundingClientRect();
 return event.clientX<rect.left||event.clientX>=rect.right||event.clientY<rect.top||event.clientY>=rect.bottom;
};

export function ConnectedSourcesDialog({bridge,onClose,onError,onChanged}:{
 bridge:SourceBridge;onClose:()=>void;onError:(problem:ConnectionProblem)=>void;onChanged:()=>void;
}){
 const dialog=useRef<HTMLDialogElement>(null),pressedBackdrop=useRef(false),running=useRef(false),mounted=useRef(false);
 const [sources,setSources]=useState<ConnectedSource[]|null>(null);
 const [operation,setOperation]=useState<Operation|null>('load');
 const [scanState,setScanState]=useState<{progress:SourceProgress;eta:string}|null>(null);
 const progress=scanState?.progress??null;
 const [report,setReport]=useState<SourceScanReport|null>(null);
 const [error,setError]=useState(''),[notice,setNotice]=useState('');
 const locked=operation!==null;
 const critical=!!(error||report?.failures.length||report?.warnings.length);
 const folderIndex=progress?.source_index,folderCount=progress?.source_count;
 const total=progress?.phase==='indexing'?progress.source_total:undefined;
 const processed=progress?.source_attempted;
 const determinate=total!==undefined&&total>0&&processed!==undefined;
 function handleError(value:unknown){
  if(!mounted.current)return;
  const problem=connectionProblem(value);
  setError(describeProblem(problem));onError(problem);
 }
 async function refresh(){
  try{
   const fresh=await bridge.listSources();
   if(mounted.current)setSources(fresh.filter(item=>item.enabled));
  }catch(value){handleError(value)}
 }
 async function act(kind:Operation,work:()=>Promise<void>){
  if(running.current||!mounted.current)return;
  running.current=true;setOperation(kind);setError('');setNotice('');
  if(kind==='connect'||kind==='scan')setReport(null);
  try{await work()}
  catch(value){handleError(value)}
  finally{running.current=false;if(mounted.current)setOperation(null)}
 }
 useEffect(()=>{
  mounted.current=true;
  const el=dialog.current;
  if(el&&!el.open)el.showModal();
  void act('load',refresh);
  return()=>{mounted.current=false;if(el?.open)el.close()};
 },[bridge]);

 async function scan(id?:string){
  const estimator=makeProgressEta();let current=true;
  setOperation('scan');setScanState({progress:{phase:'discovering',attempted:0},eta:'Оцениваем время…'});
  const stop=bridge.onSourceProgress(event=>{
   if(!mounted.current||!current)return;
   const done=event.phase==='indexing'?event.source_attempted:undefined;
   const total=event.phase==='indexing'?event.source_total:undefined;
   const seconds=estimator.sample('folder:'+(event.source_index??'current'),done,total,performance.now());
   const finished=total===0||total!==undefined&&done!==undefined&&done>=total;
   const eta=finished?'':seconds===null?'Оцениваем время…':'До конца проверки папки: '+formatProgressEta(seconds);
   setScanState(previous=>({
    progress:{...event,attempted:Math.max(previous?.progress.attempted??0,event.attempted)},eta,
   }));
  });
  try{
   const result=await bridge.scanSources(id?{id}:undefined);
   if(mounted.current)setReport(result);
  }catch(value){handleError(value)}
  finally{current=false;stop();if(mounted.current)setScanState(null)}
  if(mounted.current){onChanged();await refresh()}
 }
 function connect(){
  void act('connect',async()=>{
   const source=await bridge.connectSource();
   if(!source||!mounted.current)return;
   setSources(previous=>[...(previous??[]).filter(s=>s.id!==source.id),source]);
   onChanged();
   await scan(source.id);
  });
 }
 function disconnect(id:string){
  void act('disconnect',async()=>{
   // The trusted main process shows the confirmation and accepts only known source IDs.
   const result=await bridge.disconnectSource({id});
   if(!mounted.current||result.cancelled)return;
   setSources(previous=>previous?.filter(s=>s.id!==id)??null);
   setNotice('Папка отключена. Файлы остались на диске.');
   onChanged();await refresh();
  });
 }
 function dismiss(explicit:boolean){
  if(!running.current&&(explicit||!critical))onClose();
 }
 return <dialog ref={dialog} className="dialog rs-source-dialog" aria-labelledby="rs-source-title"
  onPointerDown={e=>{pressedBackdrop.current=e.button===0&&onBackdrop(e)}}
  onPointerCancel={()=>{pressedBackdrop.current=false}}
  onClick={e=>{const outside=pressedBackdrop.current&&onBackdrop(e);pressedBackdrop.current=false;if(outside)dismiss(false)}}
  onCancel={e=>{e.preventDefault();dismiss(false)}}>
  <div className="dialog-header"><h2 id="rs-source-title">Подключённые папки</h2>{!locked&&<IconButton name="x" label="Закрыть окно" onClick={()=>dismiss(true)}/>}</div>
  <div className="dialog-body rs-source-body">
   <p>RefShelf показывает файлы из этих папок, не копируя их в медиатеку. Автоматического обновления нет.</p>
   <div className="rs-source-actions">
    <button type="button" className="btn primary" disabled={locked||critical} onClick={connect}>Подключить папку</button>
    <button type="button" className="btn outline" disabled={locked||critical||!sources?.length} onClick={()=>void act('scan',()=>scan())}>Обновить все</button>
    {!sources&&!locked&&<button type="button" className="btn outline" onClick={()=>void act('load',refresh)}>Повторить загрузку списка</button>}
   </div>
   {sources&&sources.length>0?<><p className="rs-mini">Состояние при последней проверке, не в реальном времени.</p>
    <ul className="rs-source-list" aria-label="Список подключённых папок">
     {sources.map(item=><li key={item.id} className="rs-source-row">
      <div className="rs-source-description"><strong>{item.path}</strong><span>{availability[item.availability]}</span></div>
      <div className="rs-source-actions">
       <button type="button" className="btn tiny" disabled={locked||critical} onClick={()=>void act('scan',()=>scan(item.id))}>Обновить</button>
       <button type="button" className="btn tiny danger" disabled={locked||critical} onClick={()=>disconnect(item.id)}>Отключить</button>
      </div>
     </li>)}
    </ul></>:sources&&<p>Пока нет подключённых папок.</p>}
   <div className="rs-source-progress">
    <div>{operation&&<div role="status">
     {operation==='scan'?<>
      {total===0?<span className="rs-source-progress-empty">В этой папке нет файлов для проверки.</span>:
        <progress aria-label="Проверка файлов в текущей папке" value={determinate?processed:undefined} max={determinate?total:undefined}/>}
      {folderIndex!==undefined&&folderCount!==undefined&&folderCount>1&&<span>Папка {folderIndex} из {folderCount}</span>}
      {determinate&&<span>В этой папке: {processed} / {total}</span>}
      <span>{progress?.phase==='indexing'?'Проверяем файлы…':progress?'Ищем файлы…':'Обновляем список папок…'}</span>
      {!!progress?.attempted&&<span>Проверено кандидатов: {progress.attempted}</span>}
     </>:<span>{operation==='load'?'Загружаем папки…':operation==='connect'?'Ожидаем выбора папки…':'Отключаем папку…'}</span>}
    </div>}</div>
    <span className="rs-progress-eta">{scanState?.eta??''}</span>
   </div>
   {report&&<section className="rs-source-report" aria-label="Результаты обновления папок">
    <p role="status">Просмотрено: {report.scanned} · Добавлено: {report.added} · Обновлено: {report.updated} · Ошибок: {report.failures.length} · Предупреждений: {report.warnings.length}</p>
    {([['Ошибки',report.failures],['Предупреждения',report.warnings]] as const).map(([label,issues])=>!!issues.length&&
     <details key={label} open className="rs-source-issues">
      <summary>{label}: {issues.length}</summary>
      <ul>{issues.map((issue,index)=><li key={issue.source_id+'-'+index}><span>{issue.path}</span><span>{issueText(issue)}</span></li>)}</ul>
     </details>
    )}
   </section>}
   {error&&<p className="rs-error" role="alert">{error}</p>}
   {notice&&<p role="status">{notice}</p>}
   <div className="dialog-actions">
    {critical&&<button type="button" className="btn outline" disabled={locked} onClick={()=>{setReport(null);setError('')}}>Скрыть результаты</button>}
    <button type="button" className="btn" disabled={locked} onClick={()=>dismiss(true)}>Закрыть</button>
   </div>
  </div>
 </dialog>;
}
