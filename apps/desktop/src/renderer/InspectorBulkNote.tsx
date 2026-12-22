import React,{useRef,useState} from 'react';

export type BulkMetadata={
 total:number;
 favorite_count:number;
 note:{kind:'common';value:string}|{kind:'mixed'};
 catalog_revision:number;
};
export type BulkEditResult='saved'|'conflict'|'failed';
type Draft={ids:readonly string[];text:string;baseline:string|null;revision:number;confirmed:boolean;conflict:boolean};
type Props={
 ids:readonly string[];
 metadata:BulkMetadata|null;
 ready:boolean;
 busy:boolean;
 onSave:(note:string,expectedRevision:number)=>Promise<BulkEditResult>;
};

export function InspectorBulkNote({ids,metadata,ready,busy,onSave}:Props){
 const [savedDraft,setDraft]=useState<Draft|null>(null),saving=useRef(false);
 const draft=savedDraft?.ids===ids?savedDraft:null;
 const common=metadata?.note.kind==='common'?metadata.note.value:null;
 const mixed=metadata?.note.kind==='mixed';
 const needsReview=!!draft&&(draft.conflict||metadata?.catalog_revision!==draft.revision);
 const needsConfirmation=draft?.baseline===null;
 const canSave=!!(draft&&ready&&!busy&&!needsReview&&(!needsConfirmation||draft.confirmed));
 const change=(text:string)=>{
  if(!metadata)return;
  setDraft(previous=>{
   const current=previous?.ids===ids?previous:null;
   const baseline=current?current.baseline:common;
   if(text===baseline)return null;
   return current?{...current,text}:{ids,text,baseline,revision:metadata.catalog_revision,confirmed:false,conflict:false};
  });
 };
 const review=()=>{
  if(!draft||!metadata||!ready||busy)return;
  setDraft(draft.text===common?null:{...draft,baseline:common,revision:metadata.catalog_revision,confirmed:false,conflict:false});
 };
 const save=async()=>{
  if(!draft||!canSave||saving.current)return;
  saving.current=true;
  try{
   const result=await onSave(draft.text,draft.revision);
   if(result==='saved')setDraft(current=>current===draft?null:current);
   if(result==='conflict')setDraft(current=>current?.ids===ids&&current.revision===draft.revision?{...current,conflict:true,confirmed:false}:current);
  }finally{saving.current=false}
 };
 return <section className="inspector-section rs-inline-note rs-bulk-note">
  <h3 className="section-title"><label htmlFor="rs-bulk-note">Заметка для выбранных файлов</label></h3>
  {mixed&&<p className="rs-mini">У выбранных файлов разные заметки.</p>}
  <textarea id="rs-bulk-note" rows={3} maxLength={5000} disabled={!metadata} value={draft?.text??common??''}
   placeholder={mixed?'Введите новую общую заметку…':metadata?'Добавить общую заметку…':'Читаем заметки…'}
   onChange={e=>change(e.target.value)}
   onKeyDown={e=>{if(e.key==='Enter'&&(e.ctrlKey||e.metaKey)&&!e.nativeEvent.isComposing){e.preventDefault();e.stopPropagation();void save()}}}/>
  {!draft&&metadata&&(mixed||!!common)&&<button type="button" className="btn tiny" disabled={!ready||busy} onClick={()=>change('')}>Очистить заметки для всех</button>}
  {draft&&<>
   {needsReview?<div className="rs-bulk-note-review">
    <p className="rs-mini" role="status">Каталог изменился после начала редактирования. Проверьте текущие заметки перед сохранением.</p>
    {!mixed&&common!==null&&<p className="rs-mini rs-bulk-note-base">Текущая заметка: {common||'пусто'}</p>}
    <button type="button" className="btn tiny outline" disabled={!ready||busy} onClick={review}>Использовать текущие данные</button>
   </div>:needsConfirmation&&<label className="rs-bulk-note-confirm">
    <input type="checkbox" checked={draft.confirmed} disabled={!ready||busy}
     onChange={e=>{const confirmed=e.currentTarget.checked;setDraft(current=>current===draft?{...current,confirmed}:current)}}/>
    <span>Заменить разные заметки во всех выбранных файлах</span>
   </label>}
   <div className="row">
    <button type="button" className="btn primary" disabled={!canSave} onClick={()=>void save()}>Сохранить для {ids.length} {ids.length%10===1&&ids.length%100!==11?'файла':'файлов'}</button>
    <button type="button" className="btn" disabled={busy} onClick={()=>setDraft(null)}>Отменить</button>
   </div>
  </>}
 </section>;
}
