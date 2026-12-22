import React,{useEffect,useMemo,useRef,useState} from 'react';
import {Icon} from './Gallery';
import type {SelectionCard,Tag} from './model';
export const tagKey=(value:string)=>value.trim().normalize('NFKC').toLocaleLowerCase();
type Choice=Tag & {create?:boolean;partial?:boolean};
type Props={tags:Tag[];targets:SelectionCard[];open:boolean;onOpen:(open:boolean)=>void;onAdd:(choice:Choice)=>Promise<boolean>;onRemove:(tag:Tag)=>Promise<boolean>};
export function InspectorTags({tags,targets,open,onOpen,onAdd,onRemove}:Props){
 const trigger=useRef<HTMLButtonElement>(null),entry=useRef<HTMLInputElement>(null),working=useRef(false);
 const [text,setText]=useState(''),[cursor,setCursor]=useState(-1),[busy,setBusy]=useState(false);
 const counts=useMemo(()=>{const map=new Map<string,number>();targets.forEach(item=>item.tags.forEach(id=>map.set(id,(map.get(id)??0)+1)));return map},[targets]);
 const assigned=useMemo(()=>tags.filter(t=>counts.has(t.id)),[tags,counts]);
 const find=tagKey(text);
 const exact=tags.find(t=>tagKey(t.name)===find);
 const choices:Choice[]=tags.filter(t=>(counts.get(t.id)??0)<targets.length&&(!find||tagKey(t.name).includes(find))).slice(0,12).map(t=>({...t,partial:counts.has(t.id)}));
 if(find&&!exact)choices.push({id:'',name:text.trim(),create:true});
 useEffect(()=>{if(open)entry.current?.focus();else{setText('');setCursor(-1)}},[open]);
 const close=()=>{onOpen(false);requestAnimationFrame(()=>trigger.current?.focus())};
 const add=async(choice:Choice)=>{if(working.current)return;working.current=true;setBusy(true);try{if(await onAdd(choice))close()}finally{working.current=false;setBusy(false)}};
 const remove=async(t:Tag)=>{if(working.current)return;working.current=true;setBusy(true);try{if(await onRemove(t))requestAnimationFrame(()=>trigger.current?.focus())}finally{working.current=false;setBusy(false)}};
 const key=(e:React.KeyboardEvent<HTMLInputElement>)=>{
  if(e.nativeEvent.isComposing)return;
  if(e.key==='ArrowDown'&&choices.length){e.preventDefault();setCursor(i=>Math.min(i+1,choices.length-1))}
  if(e.key==='ArrowUp'&&choices.length){e.preventDefault();setCursor(i=>i<0?choices.length-1:Math.max(0,i-1))}
  if(e.key==='Enter'){e.preventDefault();const preferred=choices[cursor]??(exact?choices.find(t=>t.id===exact.id):choices.find(t=>t.create));if(preferred)void add(preferred)}
 };
 return <section className="inspector-section" id="rs-assignment-tags" aria-label="Назначенные теги">
  <h3 className="section-title">Теги<span className="spacer"/>
   <button ref={trigger} id="rs-add-assignment-tag" type="button" className="icon-btn" title="Добавить тег" aria-label="Добавить тег" aria-expanded={open} aria-controls={open?'rs-assignment-tag-picker':undefined} onClick={()=>open?close():onOpen(true)}><Icon name="plus"/></button>
  </h3>
  <div className="tag-wrap">{assigned.length?assigned.map(t=>{const mixed=(counts.get(t.id)??0)<targets.length;return <span key={t.id} className={'tag-pill rs-assigned-tag'+(mixed?' rs-assigned-mixed':'')} title={mixed?'Есть у части выделенных':'Назначен'}><span>{mixed?'± ':''}{t.name}</span><button type="button" className="rs-chip-control" aria-label={'Снять тег '+t.name} title={'Снять тег '+t.name} disabled={busy} onClick={()=>void remove(t)}><Icon name="x" small/></button></span>}):<span className="rs-mini">Нет тегов</span>}</div>
  {open&&<div id="rs-assignment-tag-picker" className="rs-inline-picker" onKeyDown={e=>{if(e.key==='Escape'){e.preventDefault();e.stopPropagation();close()}}}>
   <input ref={entry} type="text" role="combobox" aria-label="Найти или создать тег для файла" aria-controls="rs-assignment-tag-options" aria-expanded="true" aria-autocomplete="list" aria-activedescendant={cursor>=0&&cursor<choices.length?'rs-assignment-option-'+cursor:undefined} placeholder="Найти или создать тег…" value={text} onChange={e=>{setText(e.target.value);setCursor(-1)}} onKeyDown={key} />
   <div id="rs-assignment-tag-options" className="tag-suggestions inline" role="listbox" aria-label="Доступные теги">{choices.length?choices.map((t,i)=><button type="button" role="option" aria-selected={cursor===i} id={'rs-assignment-option-'+i} key={t.id||'new'} disabled={busy} className={'tag-suggestion'+(t.create?' suggestion-create':'')} onFocus={()=>setCursor(i)} onClick={()=>void add(t)}><Icon name={t.create?'plus':'tag'} small/><span>{t.create?'Создать «'+t.name+'»':t.name}</span>{t.partial&&<span className="count">Есть у части</span>}</button>):<div className="suggestion-message">{exact?'Этот тег уже назначен всем':'Нет доступных тегов'}</div>}</div>
  </div>}
 </section>
}
