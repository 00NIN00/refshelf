import type {ImportProgress} from './model';
import {size} from './model';

const phases:Record<ImportProgress['phase'],string>={
 starting:'Начинаем обработку',
 hashing:'Проверяем содержимое',
 copying:'Копируем файл',
 verifying:'Сверяем копию',
 validating:'Проверяем формат',
 saving:'Сохраняем карточку',
 finished:'Файл обработан',
};

export type ImportRun={names:string[];progress:ImportProgress|null};

export function ImportProgressPanel({run}:{run:ImportRun}) {
 const total=run.names.length,p=run.progress;
 const completed=p?.completed_files??0,settling=completed>=total;
 const stage=!p?'Готовим импорт…':settling?'Завершаем импорт…':phases[p.phase];
 const name=p&&run.names[p.file_index];
 const bytes=p?.bytes_done!==undefined&&p.bytes_total!==undefined&&p.bytes_total>0
  ?{done:p.bytes_done,total:p.bytes_total}:null;
 return <section className="rs-import-progress" aria-label="Ход импорта">
  <div className="rs-import-progress-status" role="status" aria-atomic="true">
   <strong>{stage}</strong>{!settling&&<span>Обработано: {completed} из {total}</span>}
  </div>
  <progress aria-label="Обработанные файлы" max={total} value={settling?undefined:completed}/>
  {(name||bytes)&&<div className="rs-import-progress-detail">
   {name&&<span className="rs-import-progress-file" title={name}>{name}</span>}
   {bytes&&<span className="rs-import-progress-bytes">{size(bytes.done)} из {size(bytes.total)}</span>}
  </div>}
  {bytes&&bytes.done<bytes.total&&<div className="rs-import-progress-stage"><span>Текущий этап</span><progress aria-label="Текущий этап" max={bytes.total} value={bytes.done}/></div>}
 </section>;
}
