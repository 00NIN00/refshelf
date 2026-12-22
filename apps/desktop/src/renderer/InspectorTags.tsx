import React,{useEffect,useLayoutEffect,useMemo,useRef,useState} from 'react';
import {Icon} from './Gallery';
import type {SelectionCard,Tag} from './model';
export const tagKey=(value:string)=>value.trim().normalize('NFKC').toLocaleLowerCase();
type Choice=Tag & {create?:boolean;partial?:boolean};
type Props={group?:'tag'|'collection';tags:Tag[];targets:SelectionCard[];open:boolean;onOpen:(open:boolean)=>void;onAdd:(choice:Choice)=>Promise<boolean>;onRemove:(tag:Tag)=>Promise<boolean>};
export function InspectorTags({group='tag',tags,targets,open,onOpen,onAdd,onRemove}:Props){
 const coll=group==='collection', single=coll?'коллекцию':'тег', plural=coll?'коллекции':'теги', field=coll?'collections':'tags';
 const base='rs-assignment-'+group, optionId=(i:number)=>coll?'rs-collection-option-'+i:'rs-assignment-option-'+i;
 const trigger=useRef<HTMLButtonElement>(null),entry=useRef<HTMLInputElement>(null),working=useRef(false);
 const handoff=useRef<{button:HTMLButtonElement;remove:HTMLButtonElement}|null>(null);
 const [text,setText]=useState(''),[cursor,setCursor]=useState(-1),[busy,setBusy]=useState(false);
 const counts=useMemo(()=>{const map=new Map<string,number>();targets.forEach(item=>item[field].forEach(id=>map.set(id,(map.get(id)??0)+1)));return map},[targets,field]);
 const assigned=useMemo(()=>tags.filter(t=>counts.has(t.id)),[tags,counts]);
 const find=tagKey(text);
 const exact=tags.find(t=>tagKey(t.name)===find);
 const choices:Choice[]=tags.filter(t=>(counts.get(t.id)??0)<targets.length&&(!find||tagKey(t.name).includes(find))).slice(0,12).map(t=>({...t,partial:counts.has(t.id)}));
 if(find&&!exact)choices.push({id:'',name:text.trim(),create:true});
 useEffect(()=>{if(open)entry.current?.focus();else{setText('');setCursor(-1)}},[open]);
 useLayoutEffect(()=>{
  const focus=handoff.current;
  if(!focus||focus.button.isConnected)return;
  handoff.current=null;
  if(focus.remove.isConnected&&document.activeElement===document.body)focus.remove.focus({preventScroll:true});
 },[counts]);
 const close=()=>{onOpen(false);requestAnimationFrame(()=>trigger.current?.focus())};
 const add=async(choice:Choice)=>{if(working.current)return;working.current=true;setBusy(true);try{if(await onAdd(choice))close()}finally{working.current=false;setBusy(false)}};
 const addToAll=async(t:Tag,button:HTMLButtonElement)=>{
  if(working.current)return;
  const next=button.nextElementSibling;
  const focus=document.activeElement===button&&next instanceof HTMLButtonElement?{button,remove:next}:null;
  handoff.current=focus;working.current=true;setBusy(true);
  let ok=false;
  try{ok=await onAdd(t)}
  finally{
   if(!ok&&handoff.current===focus)handoff.current=null;
   working.current=false;setBusy(false);
  }
 };
 const remove=async(t:Tag)=>{if(working.current)return;working.current=true;setBusy(true);try{if(await onRemove(t))requestAnimationFrame(()=>trigger.current?.focus())}finally{working.current=false;setBusy(false)}};
 const key=(e:React.KeyboardEvent<HTMLInputElement>)=>{
  if(e.nativeEvent.isComposing)return;
  if(e.key==='ArrowDown'&&choices.length){e.preventDefault();setCursor(i=>Math.min(i+1,choices.length-1))}
  if(e.key==='ArrowUp'&&choices.length){e.preventDefault();setCursor(i=>i<0?choices.length-1:Math.max(0,i-1))}
  if(e.key==='Enter'){e.preventDefault();const preferred=choices[cursor]??(exact?choices.find(t=>t.id===exact.id):choices.find(t=>t.create));if(preferred)void add(preferred)}
 };
 return <section className="inspector-section" id={base+'s'} aria-label={'Назначенные '+plural}>
  <h3 className="section-title">{coll?'Коллекции':'Теги'}<span className="spacer"/>
   <button ref={trigger} id={'rs-add-assignment-'+group} type="button" className="icon-btn" title={'Добавить '+single} aria-label={'Добавить '+single} aria-expanded={open} aria-controls={open?base+'-picker':undefined} onClick={()=>open?close():onOpen(true)}><Icon name="plus"/></button>
  </h3>
  <div className="tag-wrap">{assigned.length?assigned.map(t=>{
   const mixed=(counts.get(t.id)??0)<targets.length, addLabel='Добавить всем: '+t.name, removeLabel='Снять '+single+' '+t.name;
   return <span key={t.id} className={'tag-pill rs-assigned-tag'+(mixed?' rs-assigned-mixed':'')} title={mixed?'Есть у части выделенных':'Назначен'}>
    <span>{mixed?'± ':''}{t.name}</span>
    {mixed&&<button key="add-to-all" type="button" className="rs-chip-control" aria-label={addLabel} title={addLabel} aria-disabled={busy} onBlur={e=>{if(e.relatedTarget&&handoff.current?.button===e.currentTarget)handoff.current=null}} onClick={e=>void addToAll(t,e.currentTarget)}><Icon name="plus" small/></button>}
    <button key="remove" type="button" className="rs-chip-control" aria-label={removeLabel} title={removeLabel} aria-disabled={busy} onClick={()=>void remove(t)}><Icon name="x" small/></button>
   </span>;
  }):<span className="rs-mini">{coll?'Нет коллекций':'Нет тегов'}</span>}</div>
  {open&&<div id={base+'-picker'} className="rs-inline-picker" onKeyDown={e=>{if(e.key==='Escape'){e.preventDefault();e.stopPropagation();close()}}}>
   <input ref={entry} type="text" role="combobox" aria-label={'Найти или создать '+single+' для файла'} aria-controls={base+'-options'} aria-expanded="true" aria-autocomplete="list" aria-activedescendant={cursor>=0&&cursor<choices.length?optionId(cursor):undefined} placeholder={'Найти или создать '+single+'…'} value={text} onChange={e=>{setText(e.target.value);setCursor(-1)}} onKeyDown={key} />
   <div id={base+'-options'} className="tag-suggestions inline" role="listbox" aria-label={'Доступные '+plural}>{choices.length?choices.map((t,i)=><button type="button" role="option" aria-selected={cursor===i} id={optionId(i)} key={t.id||'new'} disabled={busy} className={'tag-suggestion'+(t.create?' suggestion-create':'')} onFocus={()=>setCursor(i)} onClick={()=>void add(t)}><Icon name={t.create?'plus':coll?'folder':'tag'} small/><span>{t.create?'Создать «'+t.name+'»':t.name}</span>{t.partial&&<span className="count">Есть у части</span>}</button>):<div className="suggestion-message">{exact?'Уже назначено всем':coll?'Нет доступных коллекций':'Нет доступных тегов'}</div>}</div>
  </div>}
 </section>
}
