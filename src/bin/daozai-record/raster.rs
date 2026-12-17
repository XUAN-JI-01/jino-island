//! Software preview of the same premultiplied sRGBA meshes used by the native view.
use eframe::egui::{epaint, Color32, ImageData, Pos2, Rect, TextureId, TexturesDelta};
use std::collections::HashMap;

type Pixel = [f32; 4];

struct Atlas {
    size: [usize; 2],
    texels: Vec<Color32>,
}

impl Atlas {
    fn upload(&mut self, offset: [usize; 2], size: [usize; 2], pixels: impl Iterator<Item=Color32>) {
        let [x,y] = offset;
        let [width,height] = size;
        if width == 0 || height == 0 || width > self.size[0].saturating_sub(x) || height > self.size[1].saturating_sub(y) { return; }
        let mut source = pixels;
        for row in self.texels.chunks_exact_mut(self.size[0]).skip(y).take(height) {
            for (dst,color) in row[x..x+width].iter_mut().zip(source.by_ref()) { *dst = color; }
        }
    }

    fn sample(&self, uv: Pos2) -> Pixel {
        fn axis(value: f32, size: usize) -> (usize,usize,f32) {
            let last = size-1;
            let pos = (value*size as f32-0.5).clamp(0., last as f32);
            let index = pos as usize;
            (index,(index+1).min(last),pos-index as f32)
        }
        let (x,x1,fx)=axis(uv.x,self.size[0]);
        let (y,y1,fy)=axis(uv.y,self.size[1]);
        let at = |row:usize,col:usize| self.texels[row*self.size[0]+col].to_array();
        let [tl,tr,bl,br] = [at(y,x),at(y,x1),at(y1,x),at(y1,x1)];
        std::array::from_fn(|i| {
            let top = f32::from(tl[i])*(1.-fx) + f32::from(tr[i])*fx;
            let bottom = f32::from(bl[i])*(1.-fx) + f32::from(br[i])*fx;
            (top*(1.-fy)+bottom*fy)/255.
        })
    }
}

pub struct Raster {
    pub w: usize,
    pub h: usize,
    pub buf: Vec<Pixel>,
    textures: HashMap<TextureId,Atlas>,
}

impl Raster {
    pub fn new(w: usize,h: usize) -> Self {
        Self { w,h,buf:vec![[0.;4]; w*h], textures:HashMap::default() }
    }

    pub fn update_textures(&mut self,delta:&TexturesDelta) {
        for (id,change) in &delta.set {
            let size=change.image.size();
            if size.contains(&0) {continue;}
            let offset=change.pos.unwrap_or([0,0]);
            if change.pos.is_none() {
                self.textures.insert(*id, Atlas {size,texels:vec![Color32::TRANSPARENT;size[0]*size[1]]});
            }
            if let Some(atlas)=self.textures.get_mut(id) {
                match &change.image {
                    ImageData::Color(image) => atlas.upload(offset,size,image.pixels.iter().copied()),
                    ImageData::Font(image) => atlas.upload(offset,size,image.srgba_pixels(None)),
                }
            }
        }
    }

    pub fn free_textures(&mut self,delta:&TexturesDelta) {
        for id in &delta.free {self.textures.remove(id);}
    }

    pub fn draw(&mut self, primitives:&[epaint::ClippedPrimitive], pixels_per_point:f32) {
        if self.w==0 || self.h==0 || !(pixels_per_point>0.) {return;}
        for layer in primitives {
            let epaint::Primitive::Mesh(mesh)=&layer.primitive else {continue};
            let scale=|p:Pos2| Pos2::new((p.x*pixels_per_point).round(),(p.y*pixels_per_point).round());
            let clip=Rect::from_min_max(scale(layer.clip_rect.min),scale(layer.clip_rect.max))
                .intersect(Rect::from_min_max(Pos2::ZERO,Pos2::new(self.w as f32,self.h as f32)));
            if !clip.is_positive() {continue;}
            let atlas=self.textures.get(&mesh.texture_id);
            for face in mesh.indices.chunks_exact(3) {
                if let [Some(a),Some(b),Some(c)]=[face[0],face[1],face[2]].map(|i|mesh.vertices.get(i as usize)) {
                    paint_triangle(&mut self.buf,self.w,[a,b,c],pixels_per_point,clip,atlas);
                }
            }
        }
    }

    pub fn to_rgba8(&self, output:&mut Vec<u8>) {
        output.clear();
        output.reserve(self.buf.len()*4);
        for &[r,g,b,_] in &self.buf {
            output.extend([r,g,b].map(|v|(v.clamp(0.,1.)*255.).round() as u8));
            output.push(255);
        }
    }
}

fn orient(from: Pos2,to: Pos2,at: Pos2) -> f32 {
    // Evaluate a shared edge from the sample, so reversing the endpoints
    // exactly negates the result even at fractional DPI. The top-left rule
    // then blends every translucent pixel exactly once.
    let ax=f64::from(from.x)-f64::from(at.x);
    let ay=f64::from(from.y)-f64::from(at.y);
    let bx=f64::from(to.x)-f64::from(at.x);
    let by=f64::from(to.y)-f64::from(at.y);
    (ax*by-ay*bx) as f32
}

fn paint_triangle(pixels:&mut [Pixel], stride:usize, mut vertices:[&epaint::Vertex;3],
                  scale:f32, clip:Rect, atlas:Option<&Atlas>) {
    let mut points=vertices.map(|v|Pos2::new(v.pos.x*scale,v.pos.y*scale));
    let area=orient(points[0],points[1],points[2]);
    if !area.is_finite() || area.abs()<1e-8 {return;}
    if area<0. {
        vertices.swap(1,2);
        points.swap(1,2);
    }
    let rect=Rect::from_points(&points).intersect(clip);
    if !rect.is_positive() {return;}
    let x0=rect.left().floor() as usize;
    let x1=rect.right().ceil() as usize;
    let y0=rect.top().floor() as usize;
    let y1=rect.bottom().ceil() as usize;
    let edges=[(points[1],points[2]),(points[2],points[0]),(points[0],points[1])];
    // A shared edge belongs to exactly one triangle, including axis-aligned edges.
    let inclusive=edges.map(|(a,b)|b.y<a.y || (b.y==a.y && b.x>a.x));
    let colors=vertices.map(|v|v.color.to_array().map(|ch|f32::from(ch)/255.));
    let uv=vertices.map(|v|v.uv);
    let flat=if uv[0]==uv[1] && uv[0]==uv[2] { atlas.map(|texture|texture.sample(uv[0])) } else {None};
    for y in y0..y1 {
        let row=&mut pixels[y*stride+x0..y*stride+x1];
        for (col,dst) in row.iter_mut().enumerate() {
            let center=Pos2::new((x0+col) as f32+0.5,y as f32+0.5);
            let e=edges.map(|(a,b)|orient(a,b,center));
            if (0..3).any(|i|e[i]<0. || (e[i]==0. && !inclusive[i])) {continue;}
            let [a,b,c]=e.map(|v|v/area.abs());
            let sample=flat.unwrap_or_else(||atlas.map_or([1.;4],|t|t.sample(Pos2::new(
                a*uv[0].x+b*uv[1].x+c*uv[2].x,a*uv[0].y+b*uv[1].y+c*uv[2].y))));
            let src:Pixel=std::array::from_fn(|i| sample[i]*(a*colors[0][i]+b*colors[1][i]+c*colors[2][i]));
            let remain=1.-src[3];
            for (d,s) in dst.iter_mut().zip(src) { *d=s+*d*remain; }
        }
    }
}
