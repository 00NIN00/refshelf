import {useSyncExternalStore} from 'react';
import {size,type ImportProgress} from './model';
import {formatProgressEta,makeProgressEta} from './progressEta';

const phases:Record<ImportProgress['phase'],string>={
 starting:'Начинаем обработку',
 hashing:'Проверяем содержимое',
 copying:'Копируем файл',
 verifying:'Сверяем копию',
 validating:'Проверяем формат',
 saving:'Сохраняем карточку',
 finished:'Файл обработан',
};

type Snapshot={progress:ImportProgress|null;lastIncomplete:number;eta:string};

// Progress can arrive before the first React commit. Keep a per-attempt snapshot;
// only the progress panel subscribes, not the gallery or import preparation rows.
export function makeImportRun(names:string[]){
 const listeners=new Set<()=>void>();
 const batchEta=makeProgressEta(),stageEta=makeProgressEta();
 let snapshot:Snapshot={progress:null,lastIncomplete:0,eta:'Оцениваем время…'},closed=false;
 return {
  names,
  getSnapshot:()=>snapshot,
  subscribe(listener:()=>void){listeners.add(listener);return()=>{listeners.delete(listener)}},
  push(progress:ImportProgress){
   if(closed||progress.total_files!==names.length)return;
   const now=performance.now(),settling=progress.completed_files>=names.length;
   const batch=batchEta.sample('import',progress.completed_files,progress.total_files,now);
   const stage=stageEta.sample(progress.file_index+':'+progress.phase,progress.bytes_done,progress.bytes_total,now);
   const eta=settling?'':batch!==null?'До конца импорта: '+formatProgressEta(batch):
    stage!==null?'До конца этапа: '+formatProgressEta(stage):'Оцениваем время…';
   snapshot={progress,eta,lastIncomplete:settling?snapshot.lastIncomplete:progress.completed_files};
   listeners.forEach(listener=>listener());
  },
  close(){closed=true;batchEta.clear();stageEta.clear();listeners.clear()},
 };
}
export type ImportRun=ReturnType<typeof makeImportRun>;

export function ImportProgressPanel({run}:{run:ImportRun}) {
 const {progress:p,lastIncomplete,eta}=useSyncExternalStore(run.subscribe,run.getSnapshot);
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
  <span className="rs-progress-eta">{eta}</span>
 </section>;
}
