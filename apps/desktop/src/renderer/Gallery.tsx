import React,{useEffect,useMemo,useRef,useState} from 'react';
import {Card,domainKind,formatKind,usePreview} from './model';
export function Icon({name,small=false}:{name:string;small?:boolean}){return <svg className={'icon'+(small?' small':'')} aria-hidden="true"><use href={'#i-'+name}/></svg>}
export function IconButton({name,label,onClick,pressed,extra=''}:{name:string;label:string;onClick:React.MouseEventHandler<HTMLButtonElement>;pressed?:boolean;extra?:string}){
 return <button type="button" className={'icon-btn '+extra} title={label} aria-label={label} aria-pressed={pressed} onClick={onClick}><Icon name={name}/></button>
}
export function ExportGrip({id,onPrepare,onStart,onHint,extra=''}:{id:string;onPrepare:(id:string)=>void;onStart:(id:string)=>void;onHint:()=>void;extra?:string}){
 const held=useRef<{pointerId:number;x:number;y:number}|null>(null);
 const title='Зажмите кнопку мыши и перетащите в другую программу';
 const release=(e:React.PointerEvent<HTMLButtonElement>)=>{
  if(e.currentTarget.hasPointerCapture(e.pointerId))e.currentTarget.releasePointerCapture(e.pointerId);
 };
 return <button type="button" data-rs-export-grip className={'icon-btn rs-export-grip '+extra} title={title} aria-label="Перетащить в другую программу" draggable={false}
  onFocus={()=>onPrepare(id)} onPointerEnter={()=>onPrepare(id)}
  onPointerDown={e=>{
   e.stopPropagation();
   if(!e.isTrusted||e.button!==0||e.pointerType!=='mouse')return;
   e.preventDefault();e.currentTarget.focus({preventScroll:true});
   held.current={pointerId:e.pointerId,x:e.clientX,y:e.clientY};
   try{e.currentTarget.setPointerCapture(e.pointerId)}catch{}
   onPrepare(id);
  }}
  onPointerMove={e=>{
   const start=held.current;
   if(!start||start.pointerId!==e.pointerId||!e.isTrusted||e.pointerType!=='mouse')return;
   e.stopPropagation();
   if(!(e.buttons&1)){held.current=null;release(e);return}
   if(Math.hypot(e.clientX-start.x,e.clientY-start.y)<5)return;
   held.current=null;release(e);
   // Native drag starts inside the trusted pointer event, while the left button is still held.
   onStart(id);
  }}
  onPointerUp={e=>{if(held.current?.pointerId!==e.pointerId)return;held.current=null;e.stopPropagation();release(e);onHint()}}
  onPointerCancel={e=>{held.current=null;release(e)}}
  onLostPointerCapture={()=>{held.current=null}}
  onClick={e=>{e.stopPropagation();if(e.detail===0)onHint()}} onDoubleClick={e=>e.stopPropagation()}
  onDragStart={e=>{e.preventDefault();e.stopPropagation()}}><svg className="icon small" viewBox="0 0 24 24" aria-hidden="true"><path d="M9 5h.01M15 5h.01M9 12h.01M15 12h.01M9 19h.01M15 19h.01" strokeWidth="3" strokeLinecap="round"/></svg></button>
}
export function Media({item,revision,controls=false,onRatio}:{item:Card;revision:number;controls?:boolean;onRatio?:(ratio:number)=>void}) {
 const data=usePreview(item,revision);const [failed,setFailed]=useState(false);
 useEffect(()=>setFailed(false),[data?.url]);
 if(!data||failed)return <span className="rs-preview-fallback"><Icon name={domainKind(item.media_type)==='video'?'play':'image'}/><span className="rs-mini">{item.state==='available'?'Нет предпросмотра':'Файл недоступен'}</span></span>;
 return data.media_type==='video'?<video src={data.url} aria-label={item.name} controls={controls} preload="metadata" playsInline muted={!controls} onLoadedMetadata={e=>{const v=e.currentTarget;if(v.videoHeight)onRatio?.(v.videoWidth/v.videoHeight)}} onError={()=>setFailed(true)}/>:<img src={data.url} alt={item.name} draggable={false} loading={controls?'eager':'lazy'} onLoad={e=>{const i=e.currentTarget;if(i.naturalHeight)onRatio?.(i.naturalWidth/i.naturalHeight)}} onError={()=>setFailed(true)}/>;
}
export function Gallery({items,selection,active,revision,cellSize,layout,onSelect,onOpen,onMenu,onMore,hasMore,loadingMore,unreadIds,onEnd,onPrepareExport,onStartExport,onExportHint}:{items:Card[];selection:Set<string>;active:string|null;revision:number;cellSize:number;layout:'tiles'|'square'|'natural';onSelect:(id:string,toggle:boolean,range:boolean)=>void;onOpen:(item:Card)=>void;onMenu:(ev:React.MouseEvent|React.KeyboardEvent,item:Card)=>void;onMore:()=>void;hasMore:boolean;loadingMore:boolean;unreadIds:Set<string>;onEnd:(extend:boolean)=>void;onPrepareExport:(id:string)=>void;onStartExport:(id:string)=>void;onExportHint:()=>void}){
 const ref=useRef<HTMLDivElement>(null),gripPointer=useRef(false);
 const [view,setView]=useState({width:800,height:550,top:0}),[ratios,setRatios]=useState<Map<string,number>>(new Map());
 useEffect(()=>{const n=ref.current;if(!n)return;const measure=()=>setView({...{width:n.clientWidth,height:n.clientHeight},top:n.scrollTop});const ro=new ResizeObserver(measure);ro.observe(n);measure();return()=>ro.disconnect()},[]);
 const gap=14;const columns=Math.max(1,Math.floor((Math.max(1,view.width-48)+gap)/(cellSize+gap)));const colWidth=Math.max(64,(view.width-48-(columns-1)*gap)/columns);
 const {display,total}=useMemo(()=>{const bottoms=new Array<number>(columns).fill(0);
  const display=items.map((item,index)=>{
   const height=Math.max(75,Math.round(colWidth/(layout==='square'?1:layout==='natural'?Math.min(3.8,Math.max(.35,ratios.get(item.id)??4/3)):4/3))+28);
   const col=layout==='natural'?bottoms.indexOf(Math.min(...bottoms)):index%columns;
   const top=bottoms[col];bottoms[col]=top+height+gap;return {item,index,top,left:col*(colWidth+gap),height};
  });
  return {display,total:Math.max(0,...bottoms)-gap};
 },[items,columns,colWidth,layout,ratios]);
 const shown=display.filter(box=>box.top+box.height>=view.top-370&&box.top<=view.top+view.height+370);
 const learn=(id:string,ratio:number)=>setRatios(old=>{if(Math.abs((old.get(id)??0)-ratio)<.002)return old;const next=new Map(old);next.set(id,ratio);return next});
 useEffect(()=>{if(hasMore&&!loadingMore&&display.length>0&&view.top+view.height+250>=total)onMore()},[display.length,view.top,view.height,total,hasMore,loadingMore,onMore]);
 const showCard=(id:string)=>{const box=display.find(i=>i.item.id===id);const node=ref.current;if(!node||!box)return;
  if(box.top<node.scrollTop)node.scrollTop=box.top;else if(box.top+box.height>node.scrollTop+node.clientHeight)node.scrollTop=box.top+box.height-node.clientHeight+30;
  setView(v=>({...v,top:node.scrollTop}));requestAnimationFrame(()=>node.querySelector<HTMLElement>('[data-item-id="'+CSS.escape(id)+'"]')?.focus());};
 useEffect(()=>{const jump=(e:Event)=>showCard((e as CustomEvent<string>).detail);const node=ref.current;node?.addEventListener('refshelf-focus-card',jump);return()=>node?.removeEventListener('refshelf-focus-card',jump)},[display]);
 const move=(ev:React.KeyboardEvent,i:number)=>{
  const change:Record<string,number>={ArrowLeft:-1,ArrowRight:1,ArrowUp:-columns,ArrowDown:columns};
  if(ev.key in change||ev.key==='Home'||ev.key==='End'){ev.preventDefault();if(ev.key==='End'&&hasMore){onEnd(ev.shiftKey);return}const ix=ev.key==='Home'?0:ev.key==='End'?items.length-1:Math.max(0,Math.min(items.length-1,i+change[ev.key]));const item=items[ix];onSelect(item.id,ev.ctrlKey,ev.shiftKey);showCard(item.id);}
  else if(ev.key==='Enter'||ev.key===' '){ev.preventDefault();if(ev.shiftKey&&ev.key==='Enter')onSelect(items[i].id,true,false);else onOpen(items[i])}
  else if((ev.key==='F10'&&ev.shiftKey)||ev.key==='ContextMenu'){ev.preventDefault();onMenu(ev,items[i])}
 };
 return <div ref={ref} className="gallery-scroll" onPointerDownCapture={e=>{gripPointer.current=e.target instanceof Element&&!!e.target.closest('[data-rs-export-grip]')}} onScroll={ev=>{const top=ev.currentTarget.scrollTop;setView(v=>({...v,top}))}}>
  <div className="gallery rs-virtual" role="listbox" aria-label="Сетка медиафайлов" aria-multiselectable="true" style={{height:Math.max(0,total)}}>
   {shown.map(({item,index,top,left,height})=><div key={item.id} data-item-id={item.id} role="option" aria-selected={selection.has(item.id)} aria-label={item.name} tabIndex={active===item.id||(!active&&index===0)?0:-1}
     className={'media-card rs-positioned'+(selection.has(item.id)?' selected':'')} style={{top,left,width:colWidth,height}} onClick={e=>onSelect(item.id,e.ctrlKey||e.metaKey,e.shiftKey)} onDoubleClick={()=>onOpen(item)} onKeyDown={e=>{if(e.target===e.currentTarget)move(e,index)}} onContextMenu={e=>onMenu(e,item)}
     draggable onDragStart={e=>{if(gripPointer.current){e.preventDefault();return}e.dataTransfer.effectAllowed='copy';e.dataTransfer.setData('application/x-refshelf-card',item.id)}}>
     <div className="thumb"><Media item={item} revision={revision} onRatio={ratio=>learn(item.id,ratio)}/>{(domainKind(item.media_type)==='gif'||domainKind(item.media_type)==='video')&&<span className="format-badge">{formatKind(item.media_type)}</span>}{item.favorite&&<span className="star-mark"><Icon name="star"/></span>}</div>
     {(selection.has(item.id)||active===item.id)&&<ExportGrip id={item.id} extra="rs-card-export-grip" onPrepare={onPrepareExport} onStart={onStartExport} onHint={onExportHint}/>}
     <IconButton name="more" label={'Меню файла '+item.name} extra="card-more" onClick={e=>{e.stopPropagation();onMenu(e,item)}}/>
     <div className="media-caption"><span className="media-name">{item.name}</span>{unreadIds.has(item.id)&&<span className="rs-rediscovered" title="Повторно найден">●</span>}{item.state!=='available'&&<span className="rs-mini">Недоступен</span>}{item.tags.length>0&&<span className="tag-dot" title="Есть теги"/>}</div>
    </div>)}
  </div>
  {hasMore&&<button className="btn rs-load-more" type="button" onClick={onMore} disabled={loadingMore}>{loadingMore?'Загрузка…':'Загрузить ещё'}</button>}
 </div>
}
