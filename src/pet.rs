//! Resident portrait state, event timing and pointer interaction.
use crate::{paint::Card, pet_expressions::Expression};
use eframe::egui;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PetState {
    Awake,
    Curious,
    Waking,
    Happy,
    Satisfied,
    Music,
    Worried,
    Focused,
    Dozing,
    Sleeping,
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn listening_uses_all_twelve_new_expressions_between_singing_poses(){
        let mut pet=Pet::default();let mut seen=std::collections::HashSet::new();
        for _ in 0..15000 {
            pet.step(PetState::Music,1.0/60.0,true);
            if let Some(expression)=pet.expressions.current(){seen.insert(expression as usize);}
        }
        assert_eq!(seen.len(),12,"连续听歌应能轮换到十二组新表情");
    }
    #[test]
    fn listening_resumes_the_same_place_after_a_notice_or_pause(){
        let mut pet=Pet::default();
        for _ in 0..1080 {pet.step(PetState::Music,1.0/60.0,true);}
        let expression=pet.expressions.current().expect("演唱一段后应穿插新表情");
        pet.step(PetState::Music,20.0,false);
        assert_eq!(pet.expressions.current(),Some(expression),"展开面板应暂停轮换");
        for state in [PetState::Awake,PetState::Focused,PetState::Worried] {
            pet.step(state,1.0,true);assert!(pet.expressions.current().is_none());
            pet.step(PetState::Music,0.0,true);
            assert_eq!(pet.expressions.current(),Some(expression),"恢复听歌应从暂停处继续");
        }
        pet.react(PetState::Satisfied);pet.step(PetState::Satisfied,0.1,true);
        assert_eq!(pet.expressions.current(),Some(crate::pet_expressions::Expression::Heart),"喝水反馈应保留优先级");
    }
    #[test]
    fn singing_keeps_each_expression_for_fifteen_seconds_after_the_transition() {
        let mut pet=Pet::default();
        pet.step(PetState::Music,0.0,true);
        let pose=pet.music_pose();
        for _ in 1..960 {
            pet.step(PetState::Music,1.0/60.0,true);
            assert_eq!(pet.music_pose(),pose,"一秒过渡和十五秒停留期间不能频繁换表情");
        }
        pet.step(PetState::Music,0.2,true);
        assert_eq!(pet.expressions.current(),Some(Expression::Wink),"完整演唱一段后再穿插新表情");
        pet.step(PetState::Music,3.3,true);
        assert_ne!(pet.music_pose(),pose);
    }
    #[test]
    fn singing_rotates_expressions_and_starts_with_the_microphone() {
        let mut pet=Pet::default();let mut poses=Vec::new();let mut eyes=Vec::new();
        let mut start=0.0;
        for expression in MUSIC_EXPRESSIONS.into_iter().take(7) {
            pet.music_age=start;
            for _ in 0..60 {pet.step(PetState::Music,1.0/60.0,true);}
            poses.push(pet.music_pose());eyes.push(pet.music_eyes().unwrap().to);
            start+=MUSIC_PERIOD+expression.duration();
        }
        assert_eq!(poses,vec![MusicPose::Microphone,MusicPose::Hum,MusicPose::SideSing,MusicPose::Squint,MusicPose::HighNote,MusicPose::Smile,MusicPose::Microphone]);
        assert_ne!(eyes[0],eyes[2]);assert_ne!(eyes[2],eyes[3]);assert_ne!(eyes[3],eyes[4]);
        let age=pet.age;
        let music_age=pet.music_age;
        pet.step(PetState::Music,20.0,false);
        assert_eq!(pet.age,age,"展开面板时不应跳过演唱表情");
        assert_eq!(pet.music_age,music_age);
        pet.step(PetState::Awake,0.1,true);
        pet.step(PetState::Music,0.1,true);
        assert!((pet.music_age-music_age-0.1).abs()<0.001,"恢复听歌后继续轮换");
    }
    #[test]
    fn music_eyes_blend_without_moving_the_headphone_anchor() {
        let mut pet = Pet::default();
        pet.step(PetState::Music, 16.+crate::dabai_face::morph_seconds(Expression::Wink.face()) as f32/2.,true);
        let mix = pet.music_eyes().unwrap();
        assert_eq!((mix.from, mix.to), (13, Expression::Wink.face()));
        assert!((0.45..0.55).contains(&mix.amount));
        pet.step(PetState::Music, 0.3,true);
        assert_eq!(pet.music_eyes().unwrap().amount, 1.);
    }
    #[test]
    #[ignore="按需导出听歌状态的实际界面动图"]
    fn listening_expression_gallery(){
        use eframe::egui::{self,Pos2,Rect,Vec2};
        use crate::app::{App,Env,Options,WIN_W,WIN_H};
        let dest=std::path::PathBuf::from(std::env::var_os("DAOZAI_LISTENING_PREVIEW").expect("需指定预览目录"));
        std::fs::create_dir_all(&dest).unwrap();
        std::env::set_var("DAOZAI_DATA_DIR",std::env::temp_dir().join(format!("daozai-listening-{}",std::process::id())));
        let ctx=egui::Context::default();let mut app=App::new(&ctx,Options{fetch_lyrics:false,pet_idle:1e9});
        app.settings.pet=true;app.settings.minimal=false;app.settings.island_lyrics=false;
        let mut scenes=Vec::new();let mut start=0.0;
        for (index,expression) in MUSIC_EXPRESSIONS.into_iter().enumerate() {
            if [0,2].contains(&index) {scenes.push((format!("演唱动作 {}",index+1),start));}
            if [0,1,3,4,5,11].contains(&index) {
                let name=match expression {Expression::Wink=>"调皮眨眼",Expression::Delighted=>"偷偷开心",Expression::Blush=>"害羞脸红",
                    Expression::Heart=>"悄悄比心",Expression::Scan=>"慢慢巡视",_=>"左右张望"};
                scenes.push((name.to_owned(),start+MUSIC_PERIOD));
            }
            start+=MUSIC_PERIOD+expression.duration();
        }
        let mut raster=crate::preview_raster::Raster::new(1280,540);let mut sequence=0;
        for (index,(_,at)) in scenes.iter().enumerate() {
            app.pet.music_age=*at;
            for frame in 0..32 {
                let t=sequence as f64/10.0;sequence+=1;
                let env=Env{t,clock:"09:41:00".into(),today:"2026-11-07".into(),date:"11月7日 周六".into(),idle_seconds:Some(0.0),
                    media:crate::smtc::NowPlaying{title:"晚风与星光".into(),artist:"示例歌手".into(),playing:true,duration:240.0,..Default::default()},..Default::default()};
                let input=egui::RawInput{screen_rect:Some(Rect::from_min_size(Pos2::ZERO,Vec2::new(WIN_W,WIN_H))),time:Some(t),
                    viewports:std::iter::once((egui::ViewportId::ROOT,egui::ViewportInfo{native_pixels_per_point:Some(2.0),..Default::default()})).collect(),..Default::default()};
                let output=ctx.run(input,|ctx|{egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx,|ui|{app.frame(ui,ui.max_rect(),&env);});});
                raster.update_textures(&output.textures_delta);raster.buf.fill([0.95,0.96,0.98,1.0]);
                raster.draw(&ctx.tessellate(output.shapes,output.pixels_per_point),output.pixels_per_point);
                let mut rgba=Vec::new();raster.to_rgba8(&mut rgba);let image=image::RgbaImage::from_raw(1280,540,rgba).unwrap();
                image::imageops::crop_imm(&image,420,0,440,100).to_image().save(dest.join(format!("music-{index:02}-{frame:03}.png"))).unwrap();
                raster.free_textures(&output.textures_delta);
            }
        }
        std::fs::write(dest.join("scenes.json"),serde_json::to_string(&scenes).unwrap()).unwrap();
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MusicPose { Microphone, Hum, SideSing, Squint, HighNote, Smile }

const MUSIC_PERIOD: f32 = 16.;
const MUSIC_EXPRESSIONS: [Expression; 12] = {
    use Expression::*;
    [Wink, Delighted, Smug, Blush, Heart, Scan, SideGlance, Giggle, Praised, Peek, ShyPeek, Search]
};
const POSES: [MusicPose; 6] = {
    use MusicPose::*;
    [Microphone, Hum, SideSing, Squint, HighNote, Smile]
};
const ENDS: [f32; MUSIC_EXPRESSIONS.len()] = {
    let mut ends = [0.; MUSIC_EXPRESSIONS.len()];
    let (mut i, mut tail) = (0, 0.);
    while i < ends.len() {
        tail += MUSIC_PERIOD + MUSIC_EXPRESSIONS[i].duration();
        ends[i] = tail;
        i += 1;
    }
    ends
};

#[derive(Clone, Copy, Debug)]
pub(crate) struct MusicEyes { pub from: usize, pub to: usize, pub amount: f32 }

fn segment(age: f32) -> (usize, f32) {
    let cursor = age.rem_euclid(ENDS[ENDS.len() - 1]);
    let index = ENDS.partition_point(|&end| end <= cursor).min(ENDS.len() - 1);
    (index, cursor - if index == 0 { 0. } else { ENDS[index - 1] })
}

impl MusicPose {
    fn eyes(self) -> usize {
        use MusicPose::*;
        match self { Microphone => 13, Hum => 1, SideSing => 26, Squint => 12, HighNote => 9, Smile => 16 }
    }
}

pub(crate) struct Pet {
    pub state: PetState,
    pub(crate) dabai_face: usize,
    portrait: crate::dabai_gestures::Portrait,
    pub reaction: Option<(PetState, f32)>,
    pub waking_until: f64,
    pub last_idle: f64,
    pub hovered: bool,
    pub worried: bool,
    pub expressions: crate::pet_expressions::Expressions,
    age: f32,
    music_age: f32,
}

impl Default for Pet {
    fn default() -> Self {
        Self { state: PetState::Awake, dabai_face: 0, portrait: Default::default(), reaction: None,
            waking_until: 0., last_idle: 0., hovered: false, worried: false, expressions: Default::default(),
            age: 0., music_age: 0. }
    }
}

impl Pet {

    pub fn react(&mut self, mood: PetState) {
        self.age = 0.;
        let duration = self.expressions.react(mood);
        self.reaction = Some((mood, duration));
    }
    pub fn advance(&mut self, dt: f32, visible: bool) {
        if visible {
            self.reaction = self.reaction.and_then(|(state, left)| (dt < left).then_some((state, left - dt)));
        }
    }
    #[cfg(test)]
    pub fn music_pose(&self) -> MusicPose { POSES[segment(self.music_age).0 % POSES.len()] }

    pub fn music_eyes(&self) -> Option<MusicEyes> {
        if self.state != PetState::Music { return None; }
        let (index, age) = segment(self.music_age);
        let singing = 13; // The music pose shares the note from the 15×10 artwork.
        let expression = MUSIC_EXPRESSIONS[index].face();
        let (from, to, phase) = if age >= MUSIC_PERIOD {
            (singing, expression, age - MUSIC_PERIOD)
        } else {
            let previous = if self.music_age < 1. { singing } else { MUSIC_EXPRESSIONS[(index + ENDS.len() - 1) % ENDS.len()].face() };
            (previous, singing, age)
        };
        Some(MusicEyes { from, to, amount: crate::anim::smoothstep(0., crate::dabai_face::morph_seconds(to) as f32, phase) })
    }

    pub fn step(&mut self, state: PetState, dt: f32, visible: bool) {
        if self.state != state {
            if self.state == PetState::Music && matches!(state, PetState::Awake | PetState::Curious) { self.expressions.clear(); }
            self.age = 0.;
            self.state = state;
        }
        if !visible { return; }
        self.age += dt;
        self.expressions.step(state, dt, true);
        if state == PetState::Music {
            self.music_age = (self.music_age + dt).rem_euclid(ENDS[ENDS.len() - 1]);
            let (index, elapsed) = segment(self.music_age);
            if elapsed >= MUSIC_PERIOD { self.expressions.play_at(MUSIC_EXPRESSIONS[index], elapsed - MUSIC_PERIOD); }
        }
    }


    pub(crate) fn draw_listening(&mut self,c:&Card,rect:egui::Rect,time:f64) {
        let animate=crate::bar_layout::animations_enabled() && c.ui.style().animation_time>0.;
        let gaze=crate::dabai_gestures::look_at(c,rect);
        let pose=self.portrait.sample(time,13,gaze,false,animate);
        crate::dabai_face::in_rect(c,rect,pose.from,pose.face,pose.mix,time,
            crate::dabai_face::FaceStyle::Eyes{dark:false},pose.gaze,0.,None);
        if pose.moving {crate::dabai_gestures::repaint_motion(c);}
    }

    pub fn draw(&mut self, c: &Card, cx: f32, time: f64, palette: Option<crate::skin_paint::Palette>) {
        let ink = palette.is_some_and(|p| p.ink[0] < 128);
        if !c.live {
            crate::dabai_face::paint(c, cx, self.dabai_face, time, ink);
            return;
        }
        let rect = c.rect(cx - 23.5, 1., 47., 28.);
        let animate = crate::bar_layout::animations_enabled() && c.ui.style().animation_time > 0.;
        let (pressed, held) = c.ui.input(|input| {
            let ptr = &input.pointer;
            let started_here = ptr.primary_down() && ptr.press_origin().is_some_and(|p| rect.contains(p));
            (started_here, started_here && (!animate || ptr.press_start_time().is_some_and(|at| input.time - at >= 0.14)))
        });
        // Register even sleeping eyes so entering the hit region can wake the native watcher.
        let cursor = crate::dabai_gestures::look_at(c, rect);
        let look = if self.dabai_face == 14 { egui::Vec2::ZERO } else { cursor };
        let pose = self.portrait.sample(time, if held { 17 } else { self.dabai_face }, look, pressed, animate);
        crate::dabai_face::in_rect(c, rect, pose.from, pose.face, pose.mix, time, crate::dabai_face::FaceStyle::Eyes { dark: ink }, pose.gaze, pose.press, self.music_eyes());
        if pose.moving { crate::dabai_gestures::repaint_motion(c); }
    }
}
