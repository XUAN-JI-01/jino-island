//! A small contextual bandit for incidental expressions. Per-session interaction
//! counts never leave this process; strong event cues retain display priority.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Context { Quiet, Near, Music, Focus }
const FACES:[[usize;3];4] = [[62,66,64],[67,63,64],[66,61,60],[65,63,26]];

#[derive(Default)]
pub(super) struct Director {
    context:Option<Context>,
    due:f64,
    beat:Option<(usize,f64)>,
    plays:[[u32;3];4],
    taps:[[u32;3];4],
}

impl Director {
    pub fn tick(&mut self, now:f64, context:Option<Context>) {
        if self.context!=context {
            self.context=context;
            self.due=now+if context==Some(Context::Quiet) {3.0} else {8.0};
            self.beat=None;
        }
        let Some(context)=context else{return};
        if now<self.due { return; }
        let k=context as usize;
        let plays=&mut self.plays[k];
        let total=plays.iter().map(|&n|f64::from(n)).sum::<f64>();
        let score=|i:usize| if plays[i]==0 { f64::INFINITY } else {
            let n=f64::from(plays[i]);
            f64::from(self.taps[k][i])/n + (2.*(total+1.).ln()/n).sqrt()
        };
        let mut arm=0;
        for i in 1..3 { if score(i)>score(arm){arm=i;} }
        plays[arm]=plays[arm].saturating_add(1);
        self.beat=Some((arm,now+2.2));
        self.due=now+if context==Context::Quiet { 3.6+(total as u32%4) as f64*0.46 } else { 10.+(total as u32%5) as f64 };
    }
    pub fn face(&self,now:f64,context:Context)->Option<usize>{
        let (arm,until)=self.beat?;
        (self.context==Some(context) && now<until).then_some(FACES[context as usize][arm])
    }
    pub fn ambient(&self,now:f64)->Option<usize>{
        self.face(now,Context::Near).or_else(||self.face(now,Context::Quiet))
    }
    pub fn reward(&mut self,now:f64,shown:usize) {
        if let Some(ctx)=self.context {
            if self.face(now,ctx)==Some(shown) {
                if let Some((arm,_))=self.beat.take() {
                    let taps=&mut self.taps[ctx as usize][arm];
                    *taps=taps.saturating_add(1);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn learns_visible_taps_and_restarts_quietly_after_suspension() {
        let mut d=Director::default(); let mut now=0.;
        for _ in 0..50 {
            d.tick(now,Some(Context::Near));
            if d.ambient(now)==Some(67){d.reward(now,67);}
            now+=1.;
        }
        assert!(d.taps[1][0]>0);
        d.tick(now,None);
        assert_eq!(d.ambient(now),None);
        d.tick(now+3600.,Some(Context::Near));
        assert_eq!(d.ambient(now+3600.),None);
    }
}
