//! Short visible reactions. Each native expression selects a pose on the same vector portrait.
use crate::pet::PetState;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Expression { Wink, Smug, Blush, Delighted, SideGlance, Praised, Heart, Giggle, ShyPeek, Scan, Peek, Search }

impl Expression {
    pub const ALL: [Self; 12] = {
        use Expression::*;
        [Wink, Smug, Blush, Delighted, SideGlance, Praised, Heart, Giggle, ShyPeek, Scan, Peek, Search]
    };
    pub const fn face(self) -> usize {
        use Expression::*;
        match self {
            Wink => 3, Smug => 19, Blush => 2, Delighted => 1, SideGlance => 26, Praised => 22,
            Heart => 20, Giggle => 16, ShyPeek => 18, Scan => 5, Peek => 9, Search => 10,
        }
    }
    pub const fn duration(self) -> f32 {
        match self { Self::Scan | Self::Peek | Self::Search => 3.46, _ => 2.92 }
    }
}


pub(crate) struct Expressions {
    clip: Option<(Expression, f32)>,
    idle_after: f32,
    hover_after: f32,
    inside: bool,
    sequence: [usize; 4],
}

impl Default for Expressions {
    fn default() -> Self {
        Self { clip: None, idle_after: 8., hover_after: 0., inside: false, sequence: [0; 4],
             }
    }
}

impl Expressions {
    pub fn current(&self) -> Option<Expression> { self.clip.map(|(event, _)| event) }
    pub fn play(&mut self, event: Expression) { self.play_at(event, 0.); }
    pub fn play_at(&mut self, event: Expression, age: f32) { self.clip = Some((event, age)); }
    pub fn clear(&mut self) {
        self.clip = None;
        self.idle_after = 8.;
        self.hover_after = 0.;
        self.inside = false;
    }
    fn cycle(&mut self, group: usize, choices: &[Expression]) -> Expression {
        let at = &mut self.sequence[group];
        let chosen = choices[*at % choices.len()];
        *at = at.wrapping_add(1);
        self.play(chosen);
        chosen
    }
    pub fn react(&mut self, state: PetState) -> f32 {
        use Expression::*;
        match state {
            PetState::Happy => self.cycle(2, &[Praised, Smug, Delighted, Giggle]).duration(),
            PetState::Satisfied => self.cycle(3, &[Heart, Delighted]).duration(),
            _ => 2.6,
        }
    }
    pub fn step(&mut self, state: PetState, delta: f32, visible: bool) {
        use Expression::*;
        if !visible { return; }
        if !matches!(state, PetState::Awake | PetState::Curious | PetState::Happy | PetState::Satisfied) {
            if self.clip.is_some() || self.inside { self.clear(); }
            return;
        }
        self.hover_after = (self.hover_after - delta).max(0.);
        let entering = !self.inside && state == PetState::Curious;
        self.inside = state == PetState::Curious;
        if let Some((kind, age)) = self.clip.as_mut() {
            *age += delta;
            if *age < kind.duration() { return; }
            self.clip = None;
            self.idle_after = 22. + 3. * (self.sequence[0] % 4) as f32;
        }
        if entering && self.hover_after == 0. {
            self.cycle(1, &[Wink, Blush, SideGlance, ShyPeek]);
            self.hover_after = 18.;
        } else if state == PetState::Awake && crate::bar_layout::animations_enabled() {
            self.idle_after -= delta;
            if self.idle_after <= 0. { self.cycle(0, &[Scan, Delighted, Peek, Smug, Search, Giggle, Praised, ShyPeek]); }
        }
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn expressions_follow_real_scenarios_and_system_animation_setting(){
        let mut expressions=Expressions::default();let mut seen=std::collections::HashSet::new();
        let idle_animations=crate::bar_layout::animations_enabled();
        if idle_animations {
            for _ in 0..8 {
                for _ in 0..400 {
                    expressions.step(PetState::Awake,0.1,true);
                    if expressions.current().is_some(){break;}
                }
                seen.insert(expressions.current().expect("日常表情应在等待时间内触发") as usize);
                for _ in 0..100 {
                    expressions.step(PetState::Awake,0.1,true);
                    if expressions.current().is_none(){break;}
                }
                assert!(expressions.current().is_none(),"日常表情应按时结束");
                for _ in 0..210 {expressions.step(PetState::Awake,0.1,true);assert!(expressions.current().is_none(),"日常动作之间应有安静间隔");}
            }
        }else{
            for _ in 0..400 {
                expressions.step(PetState::Awake,0.1,true);
                assert!(expressions.current().is_none(),"系统关闭动画时应保持安静待机");
            }
        }
        for _ in 0..4 {
            expressions.clear();expressions.step(PetState::Curious,0.1,true);seen.insert(expressions.current().unwrap() as usize);
        }
        for state in [PetState::Happy,PetState::Happy,PetState::Happy,PetState::Happy,PetState::Satisfied,PetState::Satisfied] {
            expressions.react(state);seen.insert(expressions.current().unwrap() as usize);
        }
        let expected=Expression::ALL.into_iter().filter(|expression|idle_animations || !matches!(expression,Expression::Scan|Expression::Peek|Expression::Search))
            .map(|expression|expression as usize).collect::<std::collections::HashSet<_>>();
        assert_eq!(seen,expected,"应覆盖当前系统动画设置下可触发的全部表情");
    }
    #[test]
    fn hidden_feedback_pauses_and_hover_has_a_cooldown(){
        let mut expressions=Expressions::default();expressions.react(PetState::Happy);
        expressions.step(PetState::Happy,30.0,false);assert_eq!(expressions.clip.unwrap().1,0.0);
        expressions.step(PetState::Happy,1.0,true);assert_eq!(expressions.clip.unwrap().1,1.0);
        expressions.clear();expressions.step(PetState::Curious,0.1,true);let first=expressions.current().unwrap();
        for _ in 0..50 {expressions.step(PetState::Curious,0.1,true);}
        expressions.step(PetState::Awake,0.1,true);expressions.step(PetState::Curious,0.1,true);
        assert!(expressions.current().is_none(),"快速反复经过不能一直重播互动");
        for _ in 0..180 {expressions.step(PetState::Curious,0.1,true);}
        expressions.step(PetState::Awake,0.1,true);expressions.step(PetState::Curious,0.1,true);
        assert_ne!(expressions.current().unwrap(),first);
    }
    #[test]
    fn focus_music_sleep_and_warning_keep_priority(){
        let mut expressions=Expressions::default();
        for state in [PetState::Focused,PetState::Music,PetState::Worried,PetState::Waking,PetState::Dozing,PetState::Sleeping] {
            expressions.play(Expression::Wink);expressions.step(state,0.1,true);assert!(expressions.current().is_none());
        }
    }
    #[test]
    fn every_feedback_has_a_distinct_scalable_face() {
        let faces: std::collections::HashSet<_> = Expression::ALL.iter().map(|event| event.face()).collect();
        assert_eq!(faces.len(), Expression::ALL.len());
        assert!(faces.iter().all(|&id| id < crate::dabai_face::NAMES.len()));
    }
}
