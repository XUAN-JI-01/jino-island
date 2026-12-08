use super::*;
use crate::app::ShiftOccasion;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct SceneSettings {
    selected: [u8; 4],
    next: [u8; 4],
    pub(crate) focus_fullscreen: bool,
    pub(crate) health_fullscreen: [bool; 2],
    pub(crate) show_wages: bool,
}

impl Default for SceneSettings {
    fn default() -> Self {
        Self { focus_fullscreen: false, selected: [0; 4], next: [0; 4], health_fullscreen: [false; 2], show_wages: true }
    }
}
impl ShiftOccasion {
    fn styles(self) -> &'static [(&'static str, &'static str)] {
        use ShiftOccasion::*;
        match self {
            FocusComplete | BreakComplete => &[],
            OffWork => &[("繁星牡丹","Peonies"),("金丝垂柳","Golden willow"),("双环同心","Twin rings"),("旋转星河","Spiral stars"),("心形礼花","Hearts"),("彩扇谢幕","Fanfare")],
            Lunch => &[("热汤上桌","Hot soup"),("便当时光","Bento box"),("一碗拉面","Ramen"),("野餐格纹","Picnic"),("饭团小憩","Rice balls"),("午后茶杯","Tea break")],
            Water => &[("湖面涟漪","Ripples"),("窗边雨滴","Raindrops"),("气泡上浮","Bubbles")],
            Stand => &[("伸展弧线","Stretch"),("漫步足迹","Footsteps"),("日出律动","Sunrise")],
        }
    }
}

impl SceneSettings {
    pub(crate) fn selector(&mut self, ui: &mut egui::Ui, kind: ShiftOccasion) {
        let styles = kind.styles();
        if styles.is_empty() { return; }
        let choice = &mut self.selected[kind as usize];
        let label = |i: u8| i.checked_sub(1).and_then(|v|styles.get(v as usize))
            .map_or(crate::tr!("自动轮播", "Rotate automatically"), |&(zh,en)| crate::locale::wording(zh,en));
        egui::ComboBox::from_id_salt(("scene-style",kind as usize))
            .selected_text(label(*choice)).show_ui(ui, |ui| {
                for i in 0..=styles.len() as u8 {
                    ui.selectable_value(choice, i, label(i));
                }
            });
    }
    pub(super) fn choose(&mut self, kind: ShiftOccasion, preview: Option<&mut [u8; 4]>) -> u8 {
        let count = kind.styles().len() as u8;
        if count == 0 { return 0; }
        let k = kind as usize;
        if (1..=count).contains(&self.selected[k]) { return self.selected[k] - 1; }
        let cursor = &mut preview.unwrap_or(&mut self.next)[k];
        let style = *cursor % count;
        *cursor = (style + 1) % count;
        style
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rotations_survive_restart_and_previews_are_independent() {
        for kind in [ShiftOccasion::OffWork,ShiftOccasion::Lunch,ShiftOccasion::Stand,ShiftOccasion::Water] {
            let mut s = SceneSettings::default();
            let mut preview = [0;4];
            for i in 0..kind.styles().len() as u8 {
                assert_eq!(s.choose(kind,Some(&mut preview)), i);
                assert_eq!(s.choose(kind,None), i);
                s=serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
            }
            assert_eq!(s.choose(kind,None),0);
            s.selected[kind as usize]=3;
            assert_eq!(s.choose(kind,None),2);
            assert_eq!(s.choose(kind,None),2);
        }
    }
}
