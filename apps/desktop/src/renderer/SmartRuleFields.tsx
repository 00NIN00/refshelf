import {useEffect,useState,type Dispatch,type SetStateAction} from 'react';
import {Icon} from './Gallery';
import {TagFilterPopup} from './TagFilterPopup';
import type {Query,Tag} from './model';

type Sign='include'|'exclude';
const without=(ids:string[],id:string)=>ids.filter(item=>item!==id);
const setTag=(q:Query,id:string,sign?:Sign):Query=>({...q,
 include:sign==='include'?[...without(q.include,id),id]:without(q.include,id),
 exclude:sign==='exclude'?[...without(q.exclude,id),id]:without(q.exclude,id),
});
type Count={query:Query;revision:number;total?:number};

export function SmartRuleFields({name,setName,rule,setRule,tags,collections,revision,count,formatCount,disabled}:{
 name:string;setName:(value:string)=>void;rule:Query;setRule:Dispatch<SetStateAction<Query>>;tags:Tag[];collections:Tag[];
 revision:number;count:(query:Query)=>Promise<number>;formatCount:(total:number)=>string;disabled:boolean;
}){
 const [estimate,setEstimate]=useState<Count|null>(null);
 const currentEstimate=estimate?.query===rule&&estimate.revision===revision?estimate:null;
 const label=(id:string)=>tags.find(t=>t.id===id)?.name??'Недоступный тег';
 const legacy=rule.tag_logic!=='signed';
 const noConditions=!rule.text.trim()&&!rule.include.length&&!rule.exclude.length&&!rule.types.length&&!rule.favorite&&!rule.untagged&&!rule.collection;

 useEffect(()=>{
  if(disabled)return;
  let live=true;
  const timer=window.setTimeout(()=>{
   void count(rule).then(total=>{if(live)setEstimate({query:rule,revision,total})},()=>{
    if(live)setEstimate({query:rule,revision});
   });
  },220);
  return()=>{live=false;window.clearTimeout(timer)};
 },[count,disabled,revision,rule]);

 // Use the main search's sign gestures, but do not switch a saved legacy draft to signed mode.
 const toggleTag=(id:string,sign:Sign)=>{if(!disabled)setRule(q=>setTag(q,id,q[sign].includes(id)?undefined:sign))};
 const chips=[...rule.include.map(id=>({id,excluded:false})),...rule.exclude.map(id=>({id,excluded:true}))];
 return <div className="rs-smart-rule">
  <p className="rs-mini">Файлы попадают в коллекцию автоматически, когда подходят под правило.</p>
  <div className="rs-rule-field">
   <label className="field-label" htmlFor="rs-rule-name">Название</label>
   <input id="rs-rule-name" autoFocus type="text" value={name} maxLength={200} required disabled={disabled} onChange={e=>setName(e.target.value)}/>
  </div>
  <fieldset className="rs-rule-group rs-rule-tag-group" aria-label="Условия по тегам" disabled={disabled}>
   <TagFilterPopup tags={tags} query={rule} autoFocus={false} onToggle={toggleTag}
    onMatch={match=>setRule(q=>q.match===match?q:{...q,match})}
    onToggleMatch={()=>setRule(q=>({...q,match:q.match==='AND'?'OR':'AND'}))}
    onClear={()=>setRule(q=>q.include.length||q.exclude.length?{...q,include:[],exclude:[]}:q)}/>
   {legacy&&<p className="rs-mini">Старый режим: исключённые теги действуют всегда. AND/OR связывает только включённые теги.</p>}
   {!!chips.length&&<div className="rs-rule-chips" aria-label="Выбранные теги">
    {chips.map(({id,excluded},i)=><span className="rs-rule-chip-entry" key={id}>
     {i>0&&<span className="filter-join">{legacy&&excluded?'AND':rule.match}</span>}
     <span className={'chip'+(excluded?' exclude':'')}>
      <button type="button" className="rs-tag-chip-mode rs-tag-chip-label" title={excluded?'Щелчок включает тег':'Shift+щелчок исключает тег'}
       onClick={e=>{const sign=e.shiftKey?'exclude':'include';setRule(q=>q[sign].includes(id)?q:setTag(q,id,sign))}}>{excluded?'NOT ':''}{label(id)}</button>
      <button type="button" aria-label={(excluded?'Убрать исключение ':'Убрать ')+label(id)}
       onClick={()=>setRule(q=>setTag(q,id))}><Icon name="x" small/></button>
     </span>
    </span>)}
   </div>}
  </fieldset>
  <fieldset className="rs-rule-group" disabled={disabled}>
   <legend>Другие фильтры</legend>
   <div className="rs-rule-filters">
    <div className="rs-rule-field"><label className="field-label" htmlFor="rs-rule-text">Текст поиска</label>
     <input type="search" id="rs-rule-text" value={rule.text} placeholder="Имя, заметка или тег" onChange={e=>setRule(q=>({...q,text:e.target.value}))}/></div>
    <div className="rs-rule-field"><label className="field-label" htmlFor="rs-rule-collection">Ручная коллекция</label>
     <select id="rs-rule-collection" value={rule.collection??''} onChange={e=>setRule(q=>({...q,collection:e.target.value||null}))}>
      <option value="">Вся медиатека</option>
      {rule.collection&&!collections.some(c=>c.id===rule.collection)&&<option value={rule.collection}>Недоступная коллекция</option>}
      {collections.map(c=><option value={c.id} key={c.id}>{c.name}</option>)}
     </select></div>
   </div>
   <div className="rs-rule-checks" role="group" aria-label="Типы файлов">
    {([['image','Изображения'],['gif','GIF'],['video','Видео']] as const).map(([id,title])=><label key={id}>
     <input type="checkbox" checked={rule.types.includes(id)} onChange={e=>{const checked=e.target.checked;setRule(q=>({...q,types:checked?[...q.types,id]:q.types.filter(t=>t!==id)}))}}/> {title}
    </label>)}
   </div>
   <div className="rs-rule-checks" role="group" aria-label="Дополнительные условия">
    <label><input type="checkbox" checked={rule.favorite} onChange={e=>{const checked=e.target.checked;setRule(q=>({...q,favorite:checked}))}}/> Избранное</label>
    <label><input type="checkbox" checked={rule.untagged} onChange={e=>{const checked=e.target.checked;setRule(q=>({...q,untagged:checked}))}}/> Без тегов</label>
   </div>
  </fieldset>
  <p className="rs-rule-count" role="status">{!currentEstimate?'Считаем подходящие файлы…':currentEstimate.total===undefined?'Не удалось посчитать подходящие файлы.':'Подходит: '+formatCount(currentEstimate.total)}</p>
  {noConditions&&<p className="rs-mini">Без условий в коллекцию попадут все файлы.</p>}
 </div>;
}
