import React,{useState} from 'react';
import type {Card} from './model';
export type NoteDrafts=Map<string,{text:string;base:string}>;
export function InspectorNote({card,drafts,busy,onSave}:{card:Card;drafts:NoteDrafts;busy:boolean;onSave:(id:string,note:string)=>Promise<boolean>}){
 const [,render]=useState(0),dirty=drafts.get(card.id),text=dirty?.text??card.note;
 const edit=(value:string)=>{if(value===card.note)drafts.delete(card.id);else drafts.set(card.id,{text:value,base:dirty?.base??card.note});render(n=>n+1)};
 const discard=()=>{drafts.delete(card.id);render(n=>n+1)};
 const save=async()=>{if(!dirty||busy)return;const submitted=dirty;
  if(await onSave(card.id,submitted.text)&&drafts.get(card.id)===submitted)discard();
 };
 return <section className="inspector-section rs-inline-note"><h3 className="section-title"><label htmlFor="rs-file-note">Заметка</label></h3>
  <textarea id="rs-file-note" rows={3} maxLength={5000} value={text} placeholder="Добавить заметку…" onChange={e=>edit(e.target.value)}
   onKeyDown={e=>{if(e.key==='Enter'&&(e.ctrlKey||e.metaKey)&&!e.nativeEvent.isComposing){e.preventDefault();e.stopPropagation();void save()}}}/>
  {dirty&&<><p className="rs-mini" role="status">{dirty.base!==card.note?'Сохранённая заметка изменилась. Сохранить ваш черновик вместо неё?':'Не сохранено'}</p>
   <div className="row"><button type="button" className="btn primary" disabled={busy} onClick={()=>void save()}>Сохранить заметку</button>
    <button type="button" className="btn" disabled={busy} onClick={discard}>Отменить</button></div></>}
 </section>;
}
