use super::*;
use std::collections::HashMap;

const LIMIT: usize = 64;
struct Texture {
    image: egui::TextureHandle,
    pass: u64,
    use_order: u64,
}

#[derive(Default)]
struct Cache {
    textures: HashMap<String, Texture>,
    deferred: Vec<egui::TextureHandle>,
    serial: u64,
}

fn in_viewport(ctx: &egui::Context) -> Arc<Mutex<Cache>> {
    let id = egui::Id::new("resource-process-icons");
    let (cache, fresh) = ctx.data_mut(|data| {
        if let Some(existing) = data.get_temp::<Arc<Mutex<Cache>>>(id) {
            return (existing, false);
        }
        let cache = Arc::new(Mutex::new(Cache::default()));
        data.insert_temp(id, cache.clone());
        (cache, true)
    });
    if fresh {
        let weak = Arc::downgrade(&cache);
        ctx.on_begin_pass(
            "release retired process icons",
            Arc::new(move |ctx| {
                if ctx.viewport_id() == egui::ViewportId::ROOT {
                    if let Some(cache) = weak.upgrade() {
                        cache
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .deferred
                            .clear();
                    }
                }
            }),
        );
    }
    cache
}

pub(super) fn program_icon_texture(
    ctx: &egui::Context,
    name: &str,
    image: &egui::ColorImage,
) -> egui::TextureId {
    let pass = ctx.cumulative_pass_nr_for(egui::ViewportId::ROOT);
    let cache = in_viewport(ctx);
    let mut cache = cache.lock().unwrap_or_else(|e| e.into_inner());
    let key = if name.chars().any(char::is_uppercase) {
        std::borrow::Cow::Owned(name.to_lowercase())
    } else {
        std::borrow::Cow::Borrowed(name)
    };
    cache.serial = cache.serial.wrapping_add(1);
    let serial = cache.serial;
    if let Some(current) = cache.textures.get_mut(key.as_ref()) {
        current.pass = pass;
        current.use_order = serial;
        return current.image.id();
    }
    if cache.textures.len() >= LIMIT {
        let oldest = cache
            .textures
            .iter()
            .min_by_key(|(_, v)| v.use_order)
            .map(|(key, _)| key.clone());
        if let Some(old) = oldest.and_then(|k| cache.textures.remove(&k)) {
            if old.pass == pass {
                cache.deferred.push(old.image);
            }
        }
    }
    let image = ctx.load_texture(
        format!("performance-icon-{key}"),
        image.clone(),
        egui::TextureOptions::LINEAR,
    );
    let tex = image.id();
    cache.textures.insert(
        key.into_owned(),
        Texture {
            image,
            pass,
            use_order: serial,
        },
    );
    tex
}

pub(super) fn program_icon(c: &Card, x: f32, y: f32, size: f32, p: &Process, hue: Color32) {
    let rect = c.rect(x, y, size, size);
    if let Some(bitmap) = p.icon.as_deref() {
        c.painter.image(
            program_icon_texture(c.ui.ctx(), &p.name, bitmap),
            rect,
            egui::Rect::from_min_max(Pos2::ZERO, egui::pos2(1., 1.)),
            Color32::WHITE,
        );
    } else {
        c.fill(x, y, size, size, 3., alpha(hue, 0.21));
        if let Some(initial) = p.name.chars().next() {
            let mut utf8 = [0; 4];
            let ch = initial.to_uppercase().next().unwrap_or(initial);
            c.centered_text(
                x + 0.5 * size,
                y + 0.5 * size,
                ch.encode_utf8(&mut utf8),
                size * 0.62,
                W::Bold,
                hue,
                H::Center,
            );
        }
    }
}
