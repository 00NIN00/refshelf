// Linux can physically move only catalog-owned, available files. Unknown or
// not-yet-loaded selection rows are not permission to move external originals.
export type MoveCard={id:string;own_path?:string|null;state?:string};
export function physicalMoveAllowed(platform:string|undefined,card:MoveCard|undefined){
 return platform!=='linux'||(card?.state==='available'&&typeof card.own_path==='string'&&card.own_path.length>0);
}
export function physicalSelectionAllowed(platform:string|undefined,ids:string[],cards:MoveCard[]){
 if(platform!=='linux')return ids.length>0;
 const byId=new Map(cards.map(card=>[card.id,card]));
 return ids.length>0&&ids.every(id=>physicalMoveAllowed(platform,byId.get(id)));
}
