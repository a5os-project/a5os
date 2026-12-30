//! Translate the two tray wire formats into bounded, presentation-only data.
use gdk_pixbuf::{Colorspace, InterpType, Pixbuf};
use gio::glib::{self, Variant};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::Path;

pub type Properties = HashMap<String, Variant>;

pub fn string<'a>(p: &'a Properties, key: &str) -> &'a str {
    p.get(key).and_then(Variant::str).unwrap_or_default()
}

fn pixmap(value: &Variant) -> Option<String> {
    if value.type_().as_str() != "a(iiay)" {
        return None;
    }
    let (w, h, bytes) = value
        .iter()
        .take(32)
        .filter_map(|v| {
            let w = v.child_get::<i32>(0);
            let h = v.child_get::<i32>(1);
            let bytes = v.child_value(2);
            ((1..=512).contains(&w)
                && (1..=512).contains(&h)
                && bytes.size() == (w * h * 4) as usize)
                .then_some((w, h, bytes))
        })
        .min_by_key(|(w, h, _)| (w.max(h) - 32).abs())?;
    // SNI pixmaps are network-order ARGB. GdkPixbuf expects RGBA.
    let mut rgba = bytes.data().to_vec();
    for pixel in rgba.chunks_exact_mut(4) {
        pixel.rotate_left(1);
    }
    let mut image = Pixbuf::from_bytes(
        &glib::Bytes::from_owned(rgba),
        Colorspace::Rgb,
        true,
        8,
        w,
        h,
        4 * w,
    );
    if w.max(h) > 64 {
        image = image.scale_simple(
            (64 * w / w.max(h)).max(1),
            (64 * h / w.max(h)).max(1),
            InterpType::Bilinear,
        )?;
    }
    Some(glib::base64_encode(&image.save_to_bufferv("png", &[]).ok()?).to_string())
}

fn icon(p: &Properties, prefix: &str) -> Option<Value> {
    let name = string(p, &format!("{prefix}IconName"));
    if let Some(data) = p.get(&format!("{prefix}IconPixmap")).and_then(pixmap) {
        return Some(json!({"png":data}));
    }
    if name.is_empty() || name.len() > 1024 {
        return None;
    }
    // Electron and Ayatana can ship icons beside the application, outside
    // the desktop theme. Never add those directories to Shell's search path.
    let dir = Path::new(string(p, "IconThemePath"));
    if Path::new(name).is_absolute() {
        return Some(json!({"file":name}));
    }
    if name.contains('/') {
        return None;
    }
    if dir.is_absolute() {
        for suffix in ["", ".png", ".svg", ".xpm"] {
            let path = dir.join(format!("{name}{suffix}"));
            if path.is_file() {
                return Some(json!({"file":path}));
            }
        }
    }
    Some(json!({"name":name}))
}

pub fn item(id: u32, p: &Properties) -> Value {
    let status = string(p, "Status");
    let attention = status == "NeedsAttention";
    let icon = if attention {
        icon(p, "Attention")
    } else {
        None
    }
    .or_else(|| icon(p, ""));
    let title = ["Title", "IconAccessibleDesc", "Id"]
        .iter()
        .map(|k| string(p, k))
        .find(|s| !s.is_empty())
        .unwrap_or("Application")
        .chars()
        .take(160)
        .collect::<String>();
    // The watcher handle changes at registration and titles may contain private content.
    let app_id = string(p, "Id").chars().take(160).collect::<String>();
    json!({"id":id,"appId":app_id,"title":title,"hidden":status=="Passive","icon":icon,
        "overlay":self::icon(p,"Overlay"), "attention":attention,
        "hasMenu":menu_path(p).is_some(),"menuOnly":p.get("ItemIsMenu").and_then(Variant::get::<bool>).unwrap_or(true)})
}

pub fn menu_path(p: &Properties) -> Option<String> {
    let path = string(p, "Menu");
    (path != "/" && path != "/NO_DBUSMENU" && Variant::is_object_path(path))
        .then(|| path.to_owned())
}

pub type Layout = (i32, Properties, Vec<Variant>);
pub fn entries(children: Vec<Variant>, depth: usize, left: &mut usize) -> Vec<Value> {
    let mut rows = Vec::new();
    if depth >= 6 {
        return rows;
    }
    for child in children {
        if *left == 0 {
            break;
        }
        *left -= 1;
        let Some((id, p, sub)) = child.get::<Layout>() else {
            continue;
        };
        if p.get("visible").and_then(Variant::get::<bool>) == Some(false) {
            continue;
        }
        let label = string(&p, "label")
            .chars()
            .take(160)
            .collect::<String>()
            .replace("__", "\0")
            .replace('_', "")
            .replace('\0', "_");
        let separator = string(&p, "type") == "separator";
        let submenu = !sub.is_empty() || string(&p, "children-display") == "submenu";
        let toggle = string(&p, "toggle-type");
        let checked = p.get("toggle-state").and_then(Variant::get::<i32>) == Some(1);
        let enabled = p.get("enabled").and_then(Variant::get::<bool>) != Some(false);
        rows.push(json!({"key":id,"label":label,"separator":separator,"enabled":enabled,
            "toggle":toggle,"checked":checked,"submenu":submenu,"children":entries(sub,depth+1,left)}));
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use gio::prelude::*;
    #[test]
    fn stable_identity() {
        let mut p = Properties::from([("Title".into(), "Private document".to_variant())]);
        assert_eq!(item(1, &p)["appId"], "");
        p.insert("Id".into(), "editor".to_variant());
        assert_eq!(item(2, &p)["appId"], "editor");
    }

    #[test]
    fn bounded_menu() {
        let p = Properties::from([("label".into(), "_Open __Tab".to_variant())]);
        let child = (5, p, Vec::<Variant>::new()).to_variant();
        let rows = entries(vec![child.clone(), child], 0, &mut 1);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["label"], "Open _Tab");
    }
    #[test]
    fn validate_pixmaps() {
        assert!(pixmap(&vec![(99, 99, vec![1u8])].to_variant()).is_none());
        let data = pixmap(&vec![(1, 1, vec![255u8, 100, 20, 5])].to_variant()).unwrap();
        assert!(data.starts_with("iVBOR"));
    }
}
