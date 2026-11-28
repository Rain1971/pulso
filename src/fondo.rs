//! Fondo de cristal: captura la pantalla enfocada (grim) y prepara dos versiones
//! desenfocadas, una suave para el fondo atenuado y otra fuerte para el panel.
use gtk::prelude::*;
use gtk::{gdk, glib};
use std::process::Command;

pub struct Fondo {
    pub suave: gdk::Texture,
    pub fuerte: gdk::Texture,
}

fn grim(nombre: &str) -> Option<(usize, usize, Vec<u8>)> {
    let out = Command::new("grim").args(["-o", nombre, "-t", "ppm", "-"]).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let d = out.stdout;
    let mut campos = vec![];
    let mut i = 0;
    while campos.len() < 4 && i < d.len() {
        while i < d.len() && d[i].is_ascii_whitespace() {
            i += 1;
        }
        let ini = i;
        while i < d.len() && !d[i].is_ascii_whitespace() {
            i += 1;
        }
        campos.push(String::from_utf8_lossy(&d[ini..i]).to_string());
    }
    i += 1;
    if campos.first().map(|s| s.as_str()) != Some("P6") {
        return None;
    }
    let w: usize = campos[1].parse().ok()?;
    let h: usize = campos[2].parse().ok()?;
    let rgb = d.get(i..i + w * h * 3)?.to_vec();
    Some((w, h, rgb))
}

/// Reduce `f` veces promediando y aplica `pasadas` de desenfoque de caja de radio `rad`
fn desenfocar(rgb: &[u8], pw: usize, ph: usize, f: usize, rad: i32, pasadas: usize) -> gdk::Texture {
    let (w, h) = ((pw / f).max(1), (ph / f).max(1));
    let mut a = vec![0f32; w * h * 3];
    for y in 0..h {
        for x in 0..w {
            let mut s = [0f32; 3];
            for dy in 0..f {
                let fila = (y * f + dy).min(ph - 1) * pw;
                for dx in 0..f {
                    let i = (fila + (x * f + dx).min(pw - 1)) * 3;
                    s[0] += rgb[i] as f32;
                    s[1] += rgb[i + 1] as f32;
                    s[2] += rgb[i + 2] as f32;
                }
            }
            let n = (f * f) as f32;
            let o = (y * w + x) * 3;
            a[o] = s[0] / n;
            a[o + 1] = s[1] / n;
            a[o + 2] = s[2] / n;
        }
    }
    let mut b = a.clone();
    let n = (2 * rad + 1) as f32;
    for _ in 0..pasadas {
        for y in 0..h {
            for x in 0..w {
                let mut s = [0f32; 3];
                for k in -rad..=rad {
                    let xx = (x as i32 + k).clamp(0, w as i32 - 1) as usize;
                    let i = (y * w + xx) * 3;
                    s[0] += a[i];
                    s[1] += a[i + 1];
                    s[2] += a[i + 2];
                }
                let o = (y * w + x) * 3;
                b[o] = s[0] / n;
                b[o + 1] = s[1] / n;
                b[o + 2] = s[2] / n;
            }
        }
        for y in 0..h {
            for x in 0..w {
                let mut s = [0f32; 3];
                for k in -rad..=rad {
                    let yy = (y as i32 + k).clamp(0, h as i32 - 1) as usize;
                    let i = (yy * w + x) * 3;
                    s[0] += b[i];
                    s[1] += b[i + 1];
                    s[2] += b[i + 2];
                }
                let o = (y * w + x) * 3;
                a[o] = s[0] / n;
                a[o + 1] = s[1] / n;
                a[o + 2] = s[2] / n;
            }
        }
    }
    let bytes: Vec<u8> = a.iter().map(|v| v.round().clamp(0.0, 255.0) as u8).collect();
    gdk::MemoryTexture::new(w as i32, h as i32, gdk::MemoryFormat::R8g8b8, &glib::Bytes::from_owned(bytes), w * 3).upcast()
}

pub fn capturar(monitor: &str) -> Option<Fondo> {
    let (w, h, rgb) = grim(monitor)?;
    // Trabaja sobre una copia reducida a la mitad si la pantalla es muy grande (4K)
    let (rgb, w, h) = if w > 3000 {
        let (w2, h2) = (w / 2, h / 2);
        let mut v = vec![0u8; w2 * h2 * 3];
        for y in 0..h2 {
            for x in 0..w2 {
                let i = ((y * 2) * w + x * 2) * 3;
                let o = (y * w2 + x) * 3;
                v[o..o + 3].copy_from_slice(&rgb[i..i + 3]);
            }
        }
        (v, w2, h2)
    } else {
        (rgb, w, h)
    };
    let suave = desenfocar(&rgb, w, h, 4, 2, 2);
    let fuerte = desenfocar(&rgb, w, h, 8, 3, 3);
    Some(Fondo { suave, fuerte })
}
