import type {Smart} from './model';
/** The exact saved rule snapshots the user is about to acknowledge. */
export function tagDeletionPlan(rows:Smart[],tagId:string):Smart[] {
 return rows.filter(s=>s.query.include.includes(tagId)||s.query.exclude.includes(tagId));
}
