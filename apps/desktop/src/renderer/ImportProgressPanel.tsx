import {useSyncExternalStore} from 'react';
import {size,type ImportProgress} from './model';

const phases:Record<ImportProgress['phase'],string>={
 starting:'Начинаем обработку',
 hashing:'Проверяем содержимое',
 copying:'Копируем файл',
 verifying:'Сверяем копию',
 validating:'Проверяем формат',
 saving:'Сохраняем карточку',
 finished:'Файл обработан',
};

type Snapshot={progress:ImportProgress|null;lastIncomplete:number};

// Progress can arrive before the first React commit. Keep a per-attempt snapshot;
// only the progress panel subscribes, not the gallery or import preparation rows.
export function makeImportRun(names:string[]){
 const listeners=new Set<()=>void>();
 let snapshot:Snapshot={progress:null,lastIncomplete:0},closed=false;
 return {
  names,
  getSnapshot:()=>snapshot,
  subscribe(listener:()=>void){listeners.add(listener);return()=>{listeners.delete(listener)}},
  push(progress:ImportProgress){
   if(closed||progress.total_files!==names.length)return;
   snapshot={progress,lastIncomplete:progress.completed_files<names.length?progress.completed_files:snapshot.lastIncomplete};
   listeners.forEach(listener=>listener());
  },
  close(){closed=true;listeners.clear()},
 };
}
export type ImportRun=ReturnType<typeof makeImportRun>;

export function ImportProgressPanel({run}:{run:ImportRun}) {
 const {progress:p,lastIncomplete}=useSyncExternalStore(run.subscribe,run.getSnapshot);
 const total=run.names.length,completed=p?.completed_files??0,settling=completed>=total;
 const stage=!p?'Готовим импорт…':settling?'Завершаем импорт…':phases[p.phase];
 const name=p?run.names[p.file_index]:undefined;
 const bytes=p?.bytes_done!==undefined&&p.bytes_total!==undefined&&p.bytes_total>0
  ?{done:p.bytes_done,total:p.bytes_total}:null;
 const showStage=!!bytes&&bytes.done<bytes.total;
 return <section className="rs-import-progress" aria-label="Ход импорта">
  <div className="rs-import-progress-status" role="status" aria-atomic="true">
   <strong title={stage}>{stage}</strong><span>Обработано: {completed} из {total}</span>
  </div>
  <progress aria-label="Обработанные файлы" aria-valuetext={settling?'Все файлы обработаны, сохраняем результат':undefined}
   max={total} value={settling?lastIncomplete:completed}/>
  <div className="rs-import-progress-detail">
   <span className="rs-import-progress-file" title={name}>{name}</span>
   <span className="rs-import-progress-bytes">{bytes?size(bytes.done)+' из '+size(bytes.total):''}</span>
  </div>
  <div className="rs-import-progress-stage" data-visible={showStage} aria-hidden={!showStage}>
   <span>Текущий этап</span><progress aria-label="Текущий этап" max={bytes?.total??1} value={bytes?.done??0}/>
  </div>
 </section>;
}
