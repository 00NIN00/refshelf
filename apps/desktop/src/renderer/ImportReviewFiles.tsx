import {useEffect,useRef,useState} from 'react';
import {Icon} from './Gallery';
import type {Pick} from './model';

/** Import review uses short-lived grants for original media. Only the rows
 * visible in the scroller should open them on a potentially slow device. */
export function ImportReviewFiles({files,paused}:{files?:Pick[];paused:boolean}){
 const root=useRef<HTMLDivElement>(null);
 const [visible,setVisible]=useState<ReadonlySet<string>>(()=>new Set());
 useEffect(()=>{
  if(paused){setVisible(previous=>previous.size?new Set():previous);return;}
  const list=root.current;if(!list||!files?.length)return;
  if(typeof IntersectionObserver==='undefined'){
   const first=files.find(file=>file.previewUrl);
   if(first)setVisible(new Set([first.handle]));
   return;
  }
  let live=true;
  const observer=new IntersectionObserver(entries=>{
   if(!live)return;
   setVisible(previous=>{
    const next=new Set(previous);let changed=false;
    for(const entry of entries){
     const key=(entry.target as HTMLElement).dataset.reviewPreview;
     if(!key)continue;
     const show=entry.isIntersecting&&entry.intersectionRatio>0;
     if(show&&!next.has(key)){next.add(key);changed=true}
     if(!show&&next.delete(key))changed=true;
    }
    return changed?next:previous;
   });
  },{root:list,rootMargin:'0px'});
  list.querySelectorAll<HTMLElement>('[data-review-preview]').forEach(element=>observer.observe(element));
  return()=>{live=false;observer.disconnect()};
 },[files,paused]);
 return <div ref={root} className="import-files">{files?.map(file=><div className="import-file" key={file.handle}>
  <div className="thumb" data-review-preview={file.previewUrl?file.handle:undefined}>
   {!paused&&file.previewUrl&&visible.has(file.handle)?(file.media_type==='video'
    ?<video className="rs-prep-media" src={file.previewUrl} preload="metadata" muted aria-label={file.name}/>
    :<img className="rs-prep-media" src={file.previewUrl} alt={file.name} draggable={false}/>):<Icon name="image"/>}
  </div>
  <div className="import-file-name">{file.name}</div>
 </div>)}</div>;
}
