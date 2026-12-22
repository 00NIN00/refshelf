import React,{useEffect,useLayoutEffect,useMemo,useRef,useState} from 'react';
import {Card,domainKind,formatKind,usePreview} from './model';
import {thumbnailSize,type ThumbnailDemand,type ThumbnailSize,useThumbnail} from './thumbnails';
export function Icon({name,small=false}:{name:string;small?:boolean}){return <svg className={'icon'+(small?' small':'')} aria-hidden="true"><use href={'#i-'+name}/></svg>}
export function IconButton({name,label,onClick,pressed,extra=''}:{name:string;label:string;onClick:React.MouseEventHandler<HTMLButtonElement>;pressed?:boolean;extra?:string}){
 return <button type="button" className={'icon-btn '+extra} title={label} aria-label={label} aria-pressed={pressed} onClick={onClick}><Icon name={name}/></button>
}
export function Media({item,revision,controls=false,tier=512,demand,onRatio}:{item:Card;revision:number;controls?:boolean;tier?:ThumbnailSize;demand?:ThumbnailDemand;onRatio?:(ratio:number)=>void}) {
 const original=usePreview(controls?item:undefined,revision);
 const thumbnail=useThumbnail(controls?undefined:item,revision,tier,demand);
 const data=controls?original:thumbnail.data;
 const [failedUrl,setFailedUrl]=useState<string|null>(null);
 useEffect(()=>setFailedUrl(null),[data?.url]);
 return <span ref={thumbnail.marker} style={{display:'contents'}}>{!data||failedUrl===data.url
  ?<span className="rs-preview-fallback"><Icon name={domainKind(item.media_type)==='video'?'play':'image'}/><span className="rs-mini">{item.state!=='available'?'Файл недоступен':controls||!thumbnail.pending?'Нет предпросмотра':'Загрузка…'}</span></span>
  :controls&&data.media_type==='video'
   ?<video src={data.url} aria-label={item.name} controls preload="metadata" playsInline onError={()=>setFailedUrl(data.url)}/>
   :<img src={data.url} alt={item.name} draggable={false} loading="eager" onLoad={e=>{
    const image=e.currentTarget,url=data.url;
    if(image.naturalHeight)onRatio?.(image.naturalWidth/image.naturalHeight);
    if(!controls)void image.decode().then(()=>{
     if(image.isConnected&&image.getAttribute('src')===url)thumbnail.loaded(url);
    }).catch(()=>{});
   }} onError={()=>{if(controls)setFailedUrl(data.url);else thumbnail.failed(data.url)}}/>}</span>;
}
export type FocusTarget={id:string;serial:number};
type LayoutBox={index:number;top:number;left:number;height:number};
const firstVisible=(lane:LayoutBox[],minimum:number)=>{
 let first=0,last=lane.length;
 while(first<last){const mid=(first+last)>>>1;const box=lane[mid];if(box.top+box.height<minimum)first=mid+1;else last=mid}
 return first;
};
export function Gallery({items,selection,active,revision,cellSize,layout,onSelect,onOpen,onMenu,onMore,hasMore,hasPrevious,loadingMore,unreadIds,onBoundary,onPrevious,focusTarget,prependVersion,onPrepareExport,onStartExport}:{items:Card[];selection:Set<string>;active:string|null;revision:number;cellSize:number;layout:'tiles'|'square'|'natural';onSelect:(id:string,toggle:boolean,range:boolean)=>void;onOpen:(item:Card)=>void;onMenu:(ev:React.MouseEvent|React.KeyboardEvent,item:Card)=>void;onMore:()=>void;hasMore:boolean;hasPrevious:boolean;loadingMore:boolean;unreadIds:Set<string>;onBoundary:(edge:'first'|'last',extend:boolean,from:string)=>void;onPrevious:()=>void;focusTarget:FocusTarget|null;prependVersion:number;onPrepareExport:(id:string)=>void;onStartExport:(id:string)=>void}){
 const ref=useRef<HTMLDivElement>(null),gridRef=useRef<HTMLDivElement>(null),cardDrag=useRef(false),controlHeld=useRef(false),hoverPrepare=useRef<number|undefined>(undefined);
 const leading=useRef<{id:string|undefined;version:number}>({id:undefined,version:0}),focusApplied=useRef(0);
 const edgeMove=useRef<{id:string;offset:number;toggle:boolean;range:boolean}|null>(null);
 const stopHover=()=>{if(hoverPrepare.current!==undefined){clearTimeout(hoverPrepare.current);hoverPrepare.current=undefined}};
 useEffect(()=>()=>{if(hoverPrepare.current!==undefined)clearTimeout(hoverPrepare.current)},[]);
 useEffect(()=>{
  const remember=(e:KeyboardEvent)=>{if(e.isTrusted)controlHeld.current=e.ctrlKey||(e.type==='keydown'&&(e.key==='Control'||e.code==='ControlLeft'||e.code==='ControlRight'))};
  const clear=()=>{controlHeld.current=false};
  window.addEventListener('keydown',remember,true);window.addEventListener('keyup',remember,true);window.addEventListener('blur',clear);
  return()=>{window.removeEventListener('keydown',remember,true);window.removeEventListener('keyup',remember,true);window.removeEventListener('blur',clear)};
 },[]);
 const [view,setView]=useState({width:800,height:550,top:0,inset:0,dpr:window.devicePixelRatio||1,direction:1,rapid:false});
 const updateScroll=(old:typeof view,top:number)=>old.top===top?old:{...old,top,direction:top>old.top?1:-1};
 const ratioValues=useRef(new Map<string,number>()),ratioFrame=useRef(0),scrollFrame=useRef(0),[ratioRevision,bumpRatios]=useState(0);
 const motion=useRef({top:0,time:0,rapid:false,timer:0});
 const syncScroll=(node:HTMLDivElement)=>{
  const state=motion.current,top=node.scrollTop;
  if(top===state.top)return;
  const time=performance.now(),distance=Math.abs(top-state.top),elapsed=time-state.time;
  state.rapid=state.rapid||distance>=Math.max(120,node.clientHeight*.35)||elapsed>0&&elapsed<70&&distance>=48&&distance/elapsed>=3;
  state.top=top;state.time=time;
  const rapid=state.rapid;
  if(rapid){
   window.clearTimeout(state.timer);
   state.timer=window.setTimeout(()=>{state.rapid=false;setView(v=>v.rapid?{...v,rapid:false}:v)},120);
  }
  setView(v=>{const next=updateScroll(v,top);return next.rapid===rapid?next:{...next,rapid}});
 };
 useLayoutEffect(()=>{
  const n=ref.current;if(!n)return;
  const measure=()=>setView(old=>{
   const next={...updateScroll(old,n.scrollTop),width:n.clientWidth,height:n.clientHeight,inset:gridRef.current?.offsetTop??0,dpr:window.devicePixelRatio||1};
   return old.width===next.width&&old.height===next.height&&old.top===next.top&&old.inset===next.inset&&old.dpr===next.dpr?old:next;
  });
  const ro=new ResizeObserver(measure);ro.observe(n);window.addEventListener('resize',measure);measure();
  return()=>{ro.disconnect();window.removeEventListener('resize',measure);cancelAnimationFrame(ratioFrame.current);cancelAnimationFrame(scrollFrame.current);window.clearTimeout(motion.current.timer)};
 },[]);
 const gap=14;const columns=Math.max(1,Math.floor((Math.max(1,view.width-48)+gap)/(cellSize+gap)));const colWidth=Math.max(64,(view.width-48-(columns-1)*gap)/columns);
 const tier=thumbnailSize(colWidth);
 const rowHeight=Math.round(colWidth/(layout==='square'?1:4/3))+28;
 const masonry=useMemo(()=>{
  if(layout!=='natural')return null;
  const bottoms=new Array<number>(columns).fill(0);
  const lanes:Array<LayoutBox[]>=Array.from({length:columns},()=>[]);
  const byIndex=items.map((item,index)=>{
   const height=Math.max(75,Math.round(colWidth/Math.min(3.8,Math.max(.35,ratioValues.current.get(item.id)??4/3)))+28);
   const col=bottoms.indexOf(Math.min(...bottoms));
   const top=bottoms[col];bottoms[col]=top+height+gap;
   const box={index,top,left:col*(colWidth+gap),height};lanes[col].push(box);return box;
  });
  return {byIndex,lanes,total:Math.max(0,...bottoms)-gap};
 },[items,columns,colWidth,layout,ratioRevision]);
 const fixedBox=(index:number):LayoutBox=>({index,top:Math.floor(index/columns)*(rowHeight+gap),left:(index%columns)*(colWidth+gap),height:rowHeight});
 const total=Math.max(0,masonry?.total??Math.ceil(items.length/columns)*(rowHeight+gap)-gap);
 const shown=useMemo(()=>{
  const minimum=view.top-370,maximum=view.top+view.height+370,out:LayoutBox[]=[];
  if(masonry){
   for(const lane of masonry.lanes)for(let i=firstVisible(lane,minimum);i<lane.length&&lane[i].top<=maximum;i++)out.push(lane[i]);
   return out.sort((a,b)=>a.index-b.index);
  }
  const pitch=rowHeight+gap;
  const from=Math.max(0,Math.ceil((minimum-rowHeight)/pitch))*columns;
  const to=Math.min(items.length,(1+Math.floor(maximum/pitch))*columns);
  for(let i=from;i<to;i++)out.push(fixedBox(i));
  return out;
 },[masonry,view.top,view.height,items.length,columns,colWidth,rowHeight]);
 const learn=(id:string,ratio:number)=>{
  if(Math.abs((ratioValues.current.get(id)??0)-ratio)<.002)return;
  ratioValues.current.set(id,ratio);
  while(ratioValues.current.size>2048)ratioValues.current.delete(ratioValues.current.keys().next().value!);
  if(layout==='natural'&&!ratioFrame.current)ratioFrame.current=requestAnimationFrame(()=>{ratioFrame.current=0;bumpRatios(n=>n+1)});
 };
 // Request at most the next cursor page while there is still a viewport of
 // metadata to scroll through. Actual image work is independently bounded.
 const pageLead=Math.max(250,Math.min(1400,Math.round(view.height*1.35)));
 useEffect(()=>{if(hasMore&&!loadingMore&&items.length>0&&view.top+view.height+pageLead>=total)onMore()},[items.length,view.top,view.height,pageLead,total,hasMore,loadingMore,onMore]);
 const showCard=(index:number)=>{const node=ref.current,item=items[index];if(!node||!item)return;
  const box=masonry?.byIndex[index]??fixedBox(index);
  if(box.top<node.scrollTop)node.scrollTop=box.top;else if(box.top+box.height>node.scrollTop+node.clientHeight)node.scrollTop=box.top+box.height-node.clientHeight+30;
  syncScroll(node);requestAnimationFrame(()=>node.querySelector<HTMLElement>('[data-item-id="'+CSS.escape(item.id)+'"]')?.focus());};
 useLayoutEffect(()=>{
  const node=ref.current,previous=leading.current;
  leading.current={id:items[0]?.id,version:prependVersion};
  if(!node||previous.version===prependVersion||!previous.id||previous.id===items[0]?.id)return;
  const retained=items.findIndex(i=>i.id===previous.id);
  if(retained<=0)return;
  const offset=(masonry?.byIndex[retained]??fixedBox(retained)).top;
  node.scrollTop=view.top+offset;
  syncScroll(node);
  const pending=edgeMove.current;edgeMove.current=null;
  if(pending){
   const before=items.findIndex(i=>i.id===pending.id)+pending.offset;
   if(before>=0&&items[before]){onSelect(items[before].id,pending.toggle,pending.range);showCard(before)}
  }
 },[items,prependVersion]);
 useLayoutEffect(()=>{
  if(!focusTarget||focusTarget.serial===focusApplied.current)return;
  const index=items.findIndex(i=>i.id===focusTarget.id);if(index<0)return;
  focusApplied.current=focusTarget.serial;edgeMove.current=null;showCard(index);
 },[focusTarget,items]);
 useEffect(()=>{
  if(hasPrevious&&!loadingMore&&view.top<220&&(!focusTarget||focusApplied.current===focusTarget.serial)&&
     (ref.current?.scrollTop??view.top)<220)onPrevious();
 },[hasPrevious,loadingMore,view.top,items[0]?.id,onPrevious,focusTarget]);
 const move=(ev:React.KeyboardEvent,i:number)=>{
  const change:Record<string,number>={ArrowLeft:-1,ArrowRight:1,ArrowUp:-columns,ArrowDown:columns};
  if(ev.key in change||ev.key==='Home'||ev.key==='End'){
   ev.preventDefault();
   const edge=ev.key==='Home'?'first':ev.key==='End'?'last':null;
   if(edge&&(ev.shiftKey||(edge==='first'?hasPrevious:hasMore))){
    onBoundary(edge,ev.shiftKey,items[i].id);return;
   }
   if(!edge&&hasPrevious&&i+change[ev.key]<0){
    edgeMove.current={id:items[i].id,offset:change[ev.key],toggle:ev.ctrlKey,range:ev.shiftKey};
    onPrevious();return;
   }
   const ix=edge==='first'?0:edge==='last'?items.length-1:Math.max(0,Math.min(items.length-1,i+change[ev.key]));
   onSelect(items[ix].id,ev.ctrlKey,ev.shiftKey);showCard(ix);
  }
  else if(ev.key==='Enter'||ev.key===' '){ev.preventDefault();if(ev.shiftKey&&ev.key==='Enter')onSelect(items[i].id,true,false);else onOpen(items[i])}
  else if((ev.key==='F10'&&ev.shiftKey)||ev.key==='ContextMenu'){ev.preventDefault();onMenu(ev,items[i])}
 };
 return <div ref={ref} className="gallery-scroll" onPointerDownCapture={e=>{cardDrag.current=false;if(e.isTrusted)controlHeld.current=e.ctrlKey}} onScroll={ev=>{const node=ev.currentTarget;if(!scrollFrame.current)scrollFrame.current=requestAnimationFrame(()=>{scrollFrame.current=0;syncScroll(node)})}}>
  <div ref={gridRef} className="gallery rs-virtual" role="listbox" aria-label="Сетка медиафайлов" aria-multiselectable="true" style={{height:Math.max(0,total)}}>
   {shown.map(({index,top,left,height})=>{const item=items[index];
    // Card coordinates are relative to the inner grid. Raise demand only for
    // intersecting thumbnail pixels, not overscan captions or adjacent rows.
    const thumbnailTop=top+view.inset,thumbnailBottom=thumbnailTop+Math.max(1,height-25);
    const bottom=view.top+view.height;
    const visible=thumbnailBottom>view.top&&thumbnailTop<bottom;
    const ahead=!view.rapid&&thumbnailBottom>=view.top-(view.direction<0?370:96)&&thumbnailTop<=bottom+(view.direction>0?370:96);
    const demand:ThumbnailDemand=visible?2:ahead?1:0;
    return <div key={item.id} data-item-id={item.id} data-rs-export-card title="Перетащите в другую программу. Удерживайте Ctrl, чтобы перетащить в ручную коллекцию." role="option" aria-selected={selection.has(item.id)} aria-label={item.name} tabIndex={active===item.id||(!active&&index===0)?0:-1}
     className={'media-card rs-positioned'+(selection.has(item.id)?' selected':'')} style={{top,left,width:colWidth,height}} onClick={e=>{if(!cardDrag.current)onSelect(item.id,e.ctrlKey||e.metaKey,e.shiftKey)}} onDoubleClick={()=>onOpen(item)} onKeyDown={e=>{if(e.target===e.currentTarget)move(e,index)}} onContextMenu={e=>onMenu(e,item)}
     draggable onPointerEnter={e=>{stopHover();if(e.isTrusted&&e.pointerType==='mouse'&&!e.ctrlKey)hoverPrepare.current=window.setTimeout(()=>onPrepareExport(item.id),100)}}
     onPointerLeave={stopHover} onPointerDown={e=>{stopHover();if(e.isTrusted&&e.pointerType==='mouse'&&e.button===0&&!e.ctrlKey)onPrepareExport(item.id)}}
     onDragStart={e=>{stopHover();cardDrag.current=true;e.stopPropagation();
      if(!e.isTrusted){e.preventDefault();return}
      if(e.ctrlKey||controlHeld.current){e.dataTransfer.effectAllowed='copy';e.dataTransfer.setData('application/x-refshelf-card',item.id);return}
      e.preventDefault();onStartExport(item.id);
     }}>
     <div className="thumb"><Media item={item} revision={revision} tier={tier} demand={demand} onRatio={ratio=>learn(item.id,ratio)}/>{(domainKind(item.media_type)==='gif'||domainKind(item.media_type)==='video')&&<span className="format-badge">{formatKind(item.media_type)}</span>}{item.favorite&&<span className="star-mark"><Icon name="star"/></span>}</div>
     <IconButton name="more" label={'Меню файла '+item.name} extra="card-more" onClick={e=>{e.stopPropagation();onMenu(e,item)}}/>
     <div className="media-caption"><span className="media-name">{item.name}</span>{unreadIds.has(item.id)&&<span className="rs-rediscovered" title="Повторно найден">●</span>}{item.state!=='available'&&<span className="rs-mini">Недоступен</span>}{item.tags.length>0&&<span className="tag-dot" title="Есть теги"/>}</div>
    </div>})}
  </div>
  {hasMore&&<button className="btn rs-load-more" type="button" onClick={onMore} disabled={loadingMore}>{loadingMore?'Загрузка…':'Загрузить ещё'}</button>}
 </div>
}
