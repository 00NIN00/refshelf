import React,{useMemo,useState} from 'react';
import {tagKey} from './InspectorTags';
import type {Query,Tag} from './model';

type Sign='include'|'exclude';
type Props={tags:Tag[];autoFocus?:boolean;query:Pick<Query,'include'|'exclude'|'match'>;onToggle:(id:string,sign:Sign)=>void;onMatch:(match:'AND'|'OR')=>void;onToggleMatch:()=>void;onClear:()=>void};
const optionId=(index:number)=>'rs-filter-tag-'+index;
const signName={none:'нет условия',include:'включён',exclude:'исключён'} as const;

export function tagMatchShortcut(e:React.KeyboardEvent){
 return !e.defaultPrevented&&!e.nativeEvent.isComposing&&!e.getModifierState('AltGraph')&&
  e.ctrlKey&&e.altKey&&!e.metaKey&&!e.shiftKey&&(e.code==='KeyO'||e.key.toLowerCase()==='o');
}

export function TagFilterPopup({tags,query,onToggle,onMatch,onToggleMatch,onClear,autoFocus=true}:Props){
 const [text,setText]=useState(''),[cursor,setCursor]=useState(-1);
 const term=tagKey(text);
 const visible=useMemo(()=>tags.filter(t=>!term||tagKey(t.name).includes(term)),[tags,term]);
 const highlight=visible[cursor];
 const handleKey=(e:React.KeyboardEvent<HTMLElement>)=>{
  if(tagMatchShortcut(e)){e.preventDefault();if(!e.repeat)onToggleMatch();return}
  if(e.defaultPrevented||e.nativeEvent.isComposing)return;
  const target=e.target as HTMLElement;
  const row=target.closest<HTMLElement>('[data-tag-option]');
  if(!row&&!target.matches('input[type="search"]'))return;
  if(e.key==='ArrowDown'||e.key==='ArrowUp'){
   if(!visible.length)return;
   e.preventDefault();
   const current=row?Number(row.dataset.tagOption):cursor;
   const next=current<0?(e.key==='ArrowDown'?0:visible.length-1):
    Math.min(visible.length-1,Math.max(0,current+(e.key==='ArrowDown'?1:-1)));
   setCursor(next);
   const item=document.getElementById(optionId(next));
   if(row)item?.focus();
   item?.scrollIntoView({block:'nearest'});
  }else if(e.key==='Enter'&&!e.altKey&&!e.ctrlKey&&!e.metaKey){
   const item=row?visible[Number(row.dataset.tagOption)]:
    highlight??visible.find(t=>tagKey(t.name)===term)??visible[0];
   if(!item)return;
   e.preventDefault();
   if(!e.repeat)onToggle(item.id,e.shiftKey?'exclude':'include');
  }
 };
 return <section className="rs-tag-filter" onKeyDown={handleKey} onContextMenu={e=>e.preventDefault()}>
  <div className="rs-tag-filter-head">
   <h2 className="pop-title">Фильтр по тегам</h2>
   <div className="rs-tag-filter-match" role="group" aria-label="Логика тегов">
    {(['AND','OR'] as const).map(mode=><button type="button" className={'btn tiny'+(mode===query.match?' primary':'')} key={mode}
     aria-pressed={mode===query.match} title={mode==='AND'?'Верны все условия':'Верно хотя бы одно условие'} onClick={()=>onMatch(mode)}>{mode}</button>)}
   </div>
  </div>
  <input type="search" autoFocus={autoFocus} role="combobox" aria-label="Найти тег" aria-autocomplete="list" aria-expanded="true"
   aria-controls="rs-filter-tag-options" aria-activedescendant={highlight?optionId(cursor):undefined}
   placeholder="Найти тег" value={text} onChange={e=>{setText(e.target.value);setCursor(-1)}}/>
  <div className="rs-tag-filter-help" aria-hidden="true">
   <span><b>✓</b> Клик / Enter</span><span><b>×</b> ПКМ / Shift+Enter</span>
  </div>
  <div className="rs-tag-filter-options" id="rs-filter-tag-options" role="listbox" aria-label="Теги" aria-multiselectable="true">
   {visible.map((tag,index)=>{
    const sign=query.include.includes(tag.id)?'include':query.exclude.includes(tag.id)?'exclude':'none';
    return <button type="button" className="rs-tag-filter-row" role="option" aria-selected={sign!=='none'}
     aria-label={tag.name+', '+signName[sign]} tabIndex={-1} data-tag-option={index} data-tag-sign={sign}
     data-keyboard-active={cursor===index?true:undefined} key={tag.id} id={optionId(index)}
     onFocus={()=>setCursor(index)} onClick={()=>onToggle(tag.id,'include')}
     onContextMenu={e=>{e.preventDefault();onToggle(tag.id,'exclude')}}>
      <span className="rs-tag-filter-mark" aria-hidden="true">{sign==='include'?'✓':sign==='exclude'?'×':''}</span>
      <span className="rs-tag-filter-name">{tag.name}</span>
    </button>;
   })}
  </div>
  {!visible.length&&<p className="rs-tag-filter-empty">{text?'Теги не найдены':'В библиотеке пока нет тегов'}</p>}
  <div className="rs-tag-filter-foot">
   <button className="btn tiny" type="button" disabled={!query.include.length&&!query.exclude.length} onClick={onClear}>Очистить выбранные</button>
   <span className="rs-mini" title="Переключить AND/OR"><kbd>Ctrl+Alt+O</kbd> · AND/OR</span>
  </div>
 </section>;
}
