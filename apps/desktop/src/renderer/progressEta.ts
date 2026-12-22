// Progress timestamps are delivery times from a monotonic clock. The estimator
// never advances by itself and never extrapolates without a measured denominator.
const MIN_SAMPLE_MS=250,MIN_ELAPSED_MS=1_000,SMOOTHING=.28;

type Rate={scope:string;total:number;started:number;last:number;lastTime:number;
 anchor:number;anchorTime:number;samples:number;perSecond:number;estimate:number|null};

export function makeProgressEta(){
 let rate:Rate|undefined;
 return {
  clear(){rate=undefined},
  sample(scope:string,done:number|undefined,total:number|undefined,at:number):number|null{
   if(done===undefined||total===undefined||!Number.isSafeInteger(done)||!Number.isSafeInteger(total)||
      !Number.isFinite(at)||done<0||total<=0||done>=total){
    rate=undefined;return null;
   }
   if(!rate||rate.scope!==scope||rate.total!==total||done<rate.last||at<rate.lastTime){
    rate={scope,total,started:at,last:done,lastTime:at,anchor:done,anchorTime:at,samples:0,perSecond:0,estimate:null};
    return null;
   }
   if(done===rate.last)return rate.estimate;
   rate.last=done;rate.lastTime=at;
   const elapsed=at-rate.anchorTime;
   if(elapsed>=MIN_SAMPLE_MS&&done>rate.anchor){
    const measured=(done-rate.anchor)*1_000/elapsed;
    rate.perSecond=rate.samples?rate.perSecond*(1-SMOOTHING)+measured*SMOOTHING:measured;
    rate.samples++;rate.anchor=done;rate.anchorTime=at;
   }
   if(rate.samples<2||at-rate.started<MIN_ELAPSED_MS||rate.perSecond<=0)return null;
   rate.estimate=(total-done)/rate.perSecond;
   return rate.estimate;
  }
 };
}

export function formatProgressEta(seconds:number){
 const roundedSeconds=Math.max(5,Math.ceil(seconds/5)*5);
 if(roundedSeconds<60)return '≈ '+roundedSeconds+' с';
 const minutes=Math.ceil(seconds/60);
 if(minutes<60)return '≈ '+minutes+' мин';
 const coarseMinutes=Math.max(60,Math.round(seconds/900)*15);
 const extra=coarseMinutes%60;
 return '≈ '+Math.floor(coarseMinutes/60)+' ч'+(extra?' '+extra+' мин':'');
}
