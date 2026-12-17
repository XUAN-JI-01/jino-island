//! A pair of premultiplied, low-pass filtered levels per launcher. Small shell
//! icons stay at native resolution until the final draw, never enlarged then reduced.
use super::*;
use egui::ColorImage;

#[derive(Default)]
pub(crate) struct Icons {
    // Settings preview and the live dock can have different monitor scales.
    levels: Vec<((usize,bool), crate::icons::Cache)>,
}
impl Icons {
    pub(crate) fn retain(&mut self, paths: &[PathBuf]) {
        for (_, cache) in &mut self.levels {
            cache.retain(paths);
        }
    }
    pub(crate) fn paint(
        &mut self,
        ui: &Ui,
        path: &Path,
        rect: Rect,
        base: f32,
        rest: bool,
    ) -> bool {
        self.draw(ui,path,rect,base,rest,false)
    }
    pub(crate) fn paint_dock(&mut self,ui:&Ui,path:&Path,rect:Rect,base:f32,rest:bool)->bool{
        self.draw(ui,path,rect,base,rest,true)
    }
    fn draw(&mut self,ui:&Ui,path:&Path,rect:Rect,base:f32,rest:bool,shadow:bool)->bool{
        // Scrolled-off rows should not queue shell I/O or churn the LRU.
        if !ui.is_rect_visible(rect){return true;}
        let scale = ui.painter().pixels_per_point();
        let px = (base * scale).round().clamp(8., 192.) as usize;
        if let Some(index) = self.levels.iter().position(|(s, _)| *s == (px,shadow)) {
            self.levels.swap(0, index);
        } else {
            self.levels.truncate(1);
            self.levels.insert(0, ((px,shadow), Default::default()));
        }
        let Some(tex) = self.levels[0]
            .1
            .prepared(ui.ctx(), path, move |src| atlas(src, px, shadow))
        else {
            return false;
        };
        let [w, height] = tex.size();
        let side=px.min((w-2)/2);
        let h=w-side-2;
        let (x, d) = if rect.width() * scale > px as f32 * 1.13 {
            (side + 2, h)
        } else {
            (0, side)
        };
        let uv = Rect::from_min_max(
            pos2(x as f32 / w as f32, 0.),
            pos2((x + d) as f32 / w as f32, d as f32 / height as f32),
        );
        // Stable texel centers at rest, continuous motion during spring travel.
        let target = if rest { snap(rect, scale) } else { rect };
        if shadow {
            let pad=h.div_ceil(8);
            let span=(h+2*pad) as f32;
            let bounds=Rect::from_min_size(pos2(0.,(h+2) as f32/height as f32),
                vec2(span/w as f32,span/height as f32));
            let shadow_rect=target.expand(target.width()*pad as f32/h as f32)
                .translate(vec2(0.,target.height()*0.044));
            ui.painter().image(tex.id(),shadow_rect,bounds,Color32::WHITE);
        }
        ui.painter().image(tex.id(), target, uv, Color32::WHITE);
        true
    }
}

fn snap(rect: Rect, scale: f32) -> Rect {
    let size = (rect.size() * scale).round();
    Rect::from_min_size(
        (rect.center() * scale - size * 0.5).round() / scale,
        size / scale,
    )
}

fn atlas(src: ColorImage, px: usize, shadow:bool) -> ColorImage {
    use image::{
        imageops::{resize, FilterType},
        RgbaImage,
    };
    let [w, h] = src.size;
    let max = w.max(h);
    let small = px.min(max).max(2);
    let large = (px * 3).div_ceil(2).min(max).max(2);
    let pad=large.div_ceil(8);
    let span=large+2*pad;
    // Only live dock icons need the mask. Do not allocate a blank third
    // row, or blur a shadow for settings, the tray or the file stack.
    let height=if shadow{large+2+span}else{large};
    let mut out=ColorImage::new([small+2+large,height],Color32::TRANSPARENT);
    let source = RgbaImage::from_fn(w as u32, h as u32, |x, y| {
        image::Rgba(src.pixels[y as usize * w + x as usize].to_array())
    });
    for (offset, d) in [(0, small), (small + 2, large)] {
        let fit = |n: usize| ((n * d + max / 2) / max).max(1);
        let (x, y) = (fit(w), fit(h));
        let img = resize(&source, x as u32, y as u32, FilterType::Lanczos3);
        for (i, j, c) in img.enumerate_pixels() {
            let [r, g, b, a] = c.0;
            out[(offset + (d - x) / 2 + i as usize, (d - y) / 2 + j as usize)] =
                Color32::from_rgba_premultiplied(r.min(a), g.min(a), b.min(a), a);
        }
    }
    // Bake one padded, soft alpha mask on the icon worker. A single
    // image quad can then follow outline, holes and scale without CPU blur.
    if !shadow{return out;}
    let mask=image::GrayImage::from_fn(span as u32,span as u32,|x,y|{
        let (x,y)=(x as usize,y as usize);
        let inside=(pad..pad+large).contains(&x) && (pad..pad+large).contains(&y);
        image::Luma([if inside{out[(small+2+x-pad,y-pad)].a()}else{0}])
    });
    let mask=image::imageops::blur(&mask,(large as f32*0.042).max(0.55));
    for (x,y,a) in mask.enumerate_pixels(){
        out[(x as usize,large+2+y as usize)]=Color32::from_black_alpha((a.0[0] as f32*0.29).round() as u8);
    }
    out
}
#[test]
fn alpha_edges_are_filtered_and_origins_follow_monitor_pixels() {
    let mut src = ColorImage::new([96, 96], Color32::TRANSPARENT);
    for y in 0..96 {
        for x in 0..=y {
            src[(x, y)] = Color32::WHITE;
        }
    }
    for k in [1., 1.25, 1.5, 1.75, 2.] {
        let rect = snap(
            Rect::from_center_size(pos2(102.5, 32.5), Vec2::splat(32.)),
            k,
        );
        assert_eq!(rect.min * k, (rect.min * k).round());
        assert_eq!(rect.max * k, (rect.max * k).round());
        let side = (k * 32.) as usize;
        let pair = atlas(src.clone(), side,true);
        let plain=atlas(src.clone(),side,false);
        let large=(side*3).div_ceil(2).min(96);
        assert_eq!(plain.size,[pair.size[0],large]);
        assert_eq!(&pair.pixels[..plain.pixels.len()],plain.pixels.as_slice());
        assert!(pair.size[1]<3*large+2);
        assert!((1..side - 1).all(|i| (50..=225).contains(&pair[(i, i)].a())));
        assert!(pair
            .pixels
            .iter()
            .all(|c| c.r() <= c.a() && c.g() <= c.a() && c.b() <= c.a()));
    }
}

#[test]
fn dock_shadow_respects_transparent_corners_and_cutouts(){
    for size in [1,8,24,30,45,60,128] {
        let mut icon=ColorImage::new([size,size],Color32::TRANSPARENT);
        for y in 0..size { for x in 0..size {
            let r=(vec2(x as f32+0.5,y as f32+0.5)-Vec2::splat(size as f32*0.5)).length()/size as f32;
            if (0.22..0.46).contains(&r){icon[(x,y)]=Color32::WHITE;}
        }}
        let img=atlas(icon,60,true);
        let h=img.size[0]-2-60.min((img.size[0]-2)/2);
        let origin=h.div_ceil(8);
        let alpha=|x:usize,y:usize|img[(origin+x,origin+h+2+y)].a();
        if size>=24 {
            assert!(alpha(h/2,h/2)<3 && alpha(0,0)==0);
            assert!(alpha(h/2,h/6)>55);
        }
    }
}
