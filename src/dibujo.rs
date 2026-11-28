//! Dibujo del panel: cristal, cabecera, tarjetas, procesos, gráficas e historial.
use crate::datos::{self, Grupo, Proc, Seccion};
use crate::{AccSes, Col, Estado, Fila, Lienzo, METRICAS, Metrica, PERFILES, R, Tab, Zona};
use gtk::prelude::*;
use gtk::{cairo, gdk, glib, graphene, gsk, pango};
use std::collections::HashMap;

type C = (f64, f64, f64);
pub const ACENTO: C = (0.62, 0.49, 0.95);
const ROJO: C = (1.0, 0.33, 0.30);
const VERDE: C = (0.26, 0.84, 0.45);
const FUENTE: &str = "Ubuntu Sans";

fn rgba(c: C, a: f64) -> gdk::RGBA {
    gdk::RGBA::new(c.0 as f32, c.1 as f32, c.2 as f32, a as f32)
}
fn bl(a: f64) -> gdk::RGBA {
    gdk::RGBA::new(1.0, 1.0, 1.0, a as f32)
}
fn rect(r: R) -> graphene::Rect {
    graphene::Rect::new(r.x as f32, r.y as f32, r.w as f32, r.h as f32)
}
fn rr(r: R, radio: f64) -> gsk::RoundedRect {
    gsk::RoundedRect::from_rect(rect(r), radio.min(r.h / 2.0).min(r.w / 2.0) as f32)
}
fn pt(x: f64, y: f64) -> graphene::Point {
    graphene::Point::new(x as f32, y as f32)
}

pub fn color(m: Metrica) -> C {
    match m {
        Metrica::Cpu => (0.35, 0.78, 0.98),
        Metrica::Mem => (0.75, 0.42, 0.98),
        Metrica::Gpu => (0.24, 0.85, 0.44),
        Metrica::Disco => (1.0, 0.64, 0.10),
        Metrica::Red => (0.20, 0.58, 1.0),
        Metrica::Energia => (1.0, 0.84, 0.18),
    }
}
fn color2(m: Metrica) -> C {
    match m {
        Metrica::Gpu => (0.40, 0.85, 1.0),
        Metrica::Disco => (1.0, 0.40, 0.34),
        Metrica::Red => (1.0, 0.42, 0.62),
        Metrica::Energia => (1.0, 0.55, 0.20),
        _ => color(m),
    }
}
fn titulo(m: Metrica) -> &'static str {
    match m {
        Metrica::Cpu => "CPU",
        Metrica::Mem => "Memoria",
        Metrica::Gpu => "GPU",
        Metrica::Disco => "Disco",
        Metrica::Red => "Red",
        Metrica::Energia => "Energía",
    }
}

// ── Formatos ─────────────────────────────────────────────────────────────────

pub fn dec(v: f64, n: usize) -> String {
    format!("{v:.n$}").replace('.', ",")
}
pub fn tam(b: f64) -> String {
    let k = 1024.0;
    if b >= k * k * k * k {
        format!("{} TB", dec(b / (k * k * k * k), 1))
    } else if b >= k * k * k {
        format!("{} GB", dec(b / (k * k * k), 1))
    } else if b >= k * k {
        format!("{} MB", dec(b / (k * k), if b >= 100.0 * k * k { 0 } else { 1 }))
    } else if b >= k {
        format!("{} KB", dec(b / k, 0))
    } else {
        format!("{b:.0} B")
    }
}
pub fn vel(b: f64) -> String {
    format!("{}/s", tam(b))
}
pub fn dur(s: f64) -> String {
    let s = s.max(0.0) as u64;
    let (d, h, m) = (s / 86400, (s % 86400) / 3600, (s % 3600) / 60);
    if d > 0 {
        format!("{d} d {h} h")
    } else if h > 0 {
        format!("{h} h {m:02} min")
    } else if m > 0 {
        format!("{m} min")
    } else {
        format!("{s} s")
    }
}
fn tiempo_cpu(s: f64) -> String {
    let s = s.max(0.0) as u64;
    let (h, m, ss) = (s / 3600, (s % 3600) / 60, s % 60);
    if h > 0 { format!("{h}:{m:02}:{ss:02}") } else { format!("{m}:{ss:02}") }
}
fn pct(v: f64) -> String {
    format!("{} %", dec(v, 0))
}
fn hora(t: f64, fmt: &str) -> String {
    glib::DateTime::from_unix_local(t as i64).ok().and_then(|d| d.format(fmt).ok()).map(|s| s.to_string()).unwrap_or_default()
}
fn esc(s: &str) -> String {
    glib::markup_escape_text(s).to_string()
}
fn tn(s: &str) -> String {
    format!("<span font_features='tnum'>{s}</span>")
}
fn f(tam: f64) -> String {
    format!("{FUENTE} {tam}")
}
fn fm(peso: &str, tam: f64) -> String {
    format!("{FUENTE} {peso} {tam}")
}

// ── Primitivas ───────────────────────────────────────────────────────────────

fn caja(s: &gtk::Snapshot, r: R, radio: f64, relleno: gdk::RGBA, borde: Option<gdk::RGBA>) {
    if r.w <= 0.0 || r.h <= 0.0 {
        return;
    }
    s.push_rounded_clip(&rr(r, radio));
    s.append_color(&relleno, &rect(r));
    s.pop();
    if let Some(b) = borde {
        s.append_border(&rr(r, radio), &[1.0; 4], &[b; 4]);
    }
}

fn capa(w: &Lienzo, markup: &str, fuente: &str, ancho: Option<f64>) -> pango::Layout {
    let l = w.create_pango_layout(None);
    l.set_font_description(Some(&pango::FontDescription::from_string(fuente)));
    l.set_markup(markup);
    if let Some(a) = ancho {
        l.set_width((a.max(1.0) * pango::SCALE as f64) as i32);
        l.set_ellipsize(pango::EllipsizeMode::End);
    }
    l
}
fn medir(w: &Lienzo, markup: &str, fuente: &str) -> (f64, f64) {
    let (a, b) = capa(w, markup, fuente, None).pixel_size();
    (a as f64, b as f64)
}
/// Texto con `alin` 0 = izquierda, 0.5 = centro, 1 = derecha respecto a `x`
fn texto(w: &Lienzo, s: &gtk::Snapshot, x: f64, y: f64, markup: &str, fuente: &str, c: gdk::RGBA, ancho: Option<f64>, alin: f64) -> (f64, f64) {
    let l = capa(w, markup, fuente, ancho);
    let (tw, th) = l.pixel_size();
    let (tw, th) = (tw as f64, th as f64);
    s.save();
    s.translate(&pt((x - tw * alin).round(), y.round()));
    s.append_layout(&l, &c);
    s.restore();
    (tw, th)
}
/// Texto centrado verticalmente en `cy`
fn texto_c(w: &Lienzo, s: &gtk::Snapshot, x: f64, cy: f64, markup: &str, fuente: &str, c: gdk::RGBA, ancho: Option<f64>, alin: f64) -> (f64, f64) {
    let (_, th) = medir(w, "Ág", fuente);
    texto(w, s, x, cy - th / 2.0, markup, fuente, c, ancho, alin)
}

fn simbolo(w: &Lienzo, s: &gtk::Snapshot, nombre: &str, x: f64, y: f64, t: f64, c: gdk::RGBA) {
    if let Some(p) = w.simbolo(nombre, t as i32) {
        s.save();
        s.translate(&pt(x, y));
        p.snapshot_symbolic(s, t, t, &[c]);
        s.restore();
    }
}

fn icono_app(w: &Lienzo, s: &gtk::Snapshot, nombre: &str, respaldo: &str, texto_ini: &str, r: R) {
    let p = w.icono(nombre, r.w as i32).or_else(|| w.icono(&nombre.to_lowercase(), r.w as i32)).or_else(|| w.icono(respaldo, r.w as i32));
    if let Some(p) = p {
        s.save();
        s.translate(&pt(r.x, r.y));
        p.snapshot(s, r.w, r.h);
        s.restore();
    } else {
        let h = texto_ini.bytes().fold(7u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32));
        let c = [(0.62, 0.49, 0.95), (0.35, 0.78, 0.98), (0.24, 0.85, 0.44), (1.0, 0.64, 0.10), (1.0, 0.42, 0.62)][(h % 5) as usize];
        caja(s, r, r.w / 2.0, rgba(c, 0.55), Some(bl(0.2)));
        let ini: String = texto_ini.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
        texto_c(w, s, r.cx(), r.cy(), &format!("<b>{}</b>", esc(&ini)), &f(r.w * 0.36), bl(0.95), None, 0.5);
    }
}

fn zona(st: &Estado, z: Zona, r: R) {
    st.zonas.borrow_mut().push((z, r));
}
fn sobre(st: &Estado, z: &Zona) -> bool {
    st.hover.as_ref() == Some(z)
}

/// Desplazamiento suave hacia el objetivo
fn suavizar(st: &Estado, cur: &std::cell::Cell<f64>, obj: &std::cell::Cell<f64>, max: f64) -> f64 {
    let o = obj.get().clamp(0.0, max.max(0.0));
    obj.set(o);
    let c = cur.get();
    let n = if (o - c).abs() < 0.5 { o } else { c + (o - c) * 0.28 };
    if n != o {
        st.anim.set(true);
    }
    cur.set(n);
    n
}

fn vidrio(s: &gtk::Snapshot, st: &Estado, r: R, radio: f64, pantalla: R) {
    let forma = rr(r, radio);
    s.append_outset_shadow(&forma, &gdk::RGBA::new(0.0, 0.0, 0.02, 0.55), 0.0, 18.0, 0.0, 50.0);
    s.push_rounded_clip(&forma);
    if let Some(fo) = &st.fondo {
        s.append_scaled_texture(&fo.fuerte, gsk::ScalingFilter::Linear, &rect(pantalla));
    }
    s.append_color(&gdk::RGBA::new(0.075, 0.065, 0.12, if st.fondo.is_some() { 0.62 } else { 0.92 }), &rect(r));
    s.append_radial_gradient(
        &rect(r),
        &pt(r.x + r.w * 0.12, r.y),
        (r.w * 0.55) as f32,
        (r.h * 0.75) as f32,
        0.0,
        1.0,
        &[gsk::ColorStop::new(0.0, rgba(ACENTO, 0.16)), gsk::ColorStop::new(1.0, rgba(ACENTO, 0.0))],
    );
    s.append_radial_gradient(
        &rect(r),
        &pt(r.r() - r.w * 0.1, r.b()),
        (r.w * 0.5) as f32,
        (r.h * 0.7) as f32,
        0.0,
        1.0,
        &[gsk::ColorStop::new(0.0, rgba((0.30, 0.65, 1.0), 0.10)), gsk::ColorStop::new(1.0, rgba((0.3, 0.65, 1.0), 0.0))],
    );
    s.append_linear_gradient(
        &rect(r),
        &pt(r.x, r.y),
        &pt(r.x, r.y + 160.0),
        &[gsk::ColorStop::new(0.0, bl(0.09)), gsk::ColorStop::new(1.0, bl(0.0))],
    );
    s.pop();
    s.append_border(&forma, &[1.0; 4], &[bl(0.16); 4]);
}

fn logo(s: &gtk::Snapshot, r: R) {
    s.push_rounded_clip(&rr(r, 12.0));
    s.append_linear_gradient(
        &rect(r),
        &pt(r.x, r.y),
        &pt(r.r(), r.b()),
        &[gsk::ColorStop::new(0.0, rgba(ACENTO, 1.0)), gsk::ColorStop::new(1.0, rgba((0.30, 0.72, 1.0), 1.0))],
    );
    s.append_linear_gradient(&rect(r), &pt(r.x, r.y), &pt(r.x, r.b()), &[gsk::ColorStop::new(0.0, bl(0.30)), gsk::ColorStop::new(0.55, bl(0.0))]);
    s.pop();
    s.append_border(&rr(r, 12.0), &[1.0; 4], &[bl(0.30); 4]);
    let cr = s.append_cairo(&rect(r));
    let (x, y, w, h) = (r.x, r.y, r.w, r.h);
    let p = [(0.16, 0.55), (0.34, 0.55), (0.43, 0.30), (0.55, 0.76), (0.64, 0.45), (0.70, 0.55), (0.84, 0.55)];
    cr.move_to(x + p[0].0 * w, y + p[0].1 * h);
    for q in &p[1..] {
        cr.line_to(x + q.0 * w, y + q.1 * h);
    }
    cr.set_line_width(2.6);
    cr.set_line_cap(cairo::LineCap::Round);
    cr.set_line_join(cairo::LineJoin::Round);
    cr.set_source_rgba(1.0, 1.0, 1.0, 0.97);
    let _ = cr.stroke();
}

// ── Series y gráficas ────────────────────────────────────────────────────────

pub struct Serie {
    pub pts: Vec<(f64, f64)>,
    pub color: C,
    pub nombre: &'static str,
    pub relleno: bool,
    pub escala: f64,
    pub fmt: fn(f64) -> String,
}

const DURACIONES: [f64; 5] = [60.0, 600.0, 3600.0, 86400.0, 604800.0];
const RANGOS: [&str; 5] = ["1 min", "10 min", "1 h", "24 h", "7 días"];

fn puntos(st: &Estado, idx: usize, t0: f64, largo: bool) -> Vec<(f64, f64)> {
    let mut v = vec![];
    let mut desde = t0;
    if largo {
        for m in st.hist.minutos.iter().filter(|m| m.t >= t0) {
            if !m.v[idx].is_nan() {
                v.push((m.t, m.v[idx]));
            }
            desde = m.t + 30.0;
        }
    }
    for m in st.vivo.iter().filter(|m| m.t >= desde) {
        if !m.v[idx].is_nan() {
            v.push((m.t, m.v[idx]));
        }
    }
    v
}

fn fmt_pct(v: f64) -> String {
    pct(v)
}
fn fmt_vel(v: f64) -> String {
    vel(v)
}
fn fmt_w(v: f64) -> String {
    format!("{} W", dec(v, 1))
}

fn series(st: &Estado, m: Metrica, rango: usize, t0: f64) -> (Vec<Serie>, f64) {
    let largo = rango >= 2;
    let c1 = color(m);
    let c2 = color2(m);
    let s = |idx, color, nombre, relleno, fmt: fn(f64) -> String| Serie { pts: puntos(st, idx, t0, largo), color, nombre, relleno, escala: 1.0, fmt };
    let mut v = match m {
        Metrica::Cpu => vec![s(datos::CPU, c1, "Uso", true, fmt_pct)],
        Metrica::Mem => vec![s(datos::MEM, c1, "En uso", true, fmt_pct)],
        Metrica::Gpu => vec![s(datos::GPU, c1, "Uso", true, fmt_pct), s(datos::VRAM, c2, "VRAM", false, fmt_pct)],
        Metrica::Disco => vec![s(datos::DL, c1, "Lectura", true, fmt_vel), s(datos::DE, c2, "Escritura", true, fmt_vel)],
        Metrica::Red => vec![s(datos::RX, c1, "Recibido", true, fmt_vel), s(datos::TX, c2, "Enviado", true, fmt_vel)],
        Metrica::Energia => {
            let mut b = s(datos::BAT, c1, "Batería", true, fmt_pct);
            if largo {
                let up: Vec<(f64, f64)> = st.bat_hist.iter().copied().filter(|p| p.0 >= t0).collect();
                if up.len() >= 2 {
                    let mut up = up;
                    if let Some(u) = st.vivo.back() {
                        if !u.v[datos::BAT].is_nan() {
                            up.push((u.t, u.v[datos::BAT]));
                        }
                    }
                    b.pts = up;
                }
            }
            vec![b, s(datos::VAT, c2, "Consumo", false, fmt_w)]
        }
    };
    let vmax = match m {
        Metrica::Disco | Metrica::Red => {
            let mx = v.iter().flat_map(|s| s.pts.iter().map(|p| p.1)).fold(0.0, f64::max);
            (mx * 1.2).max(100.0 * 1024.0)
        }
        _ => 100.0,
    };
    if m == Metrica::Energia {
        let mx = v[1].pts.iter().map(|p| p.1).fold(0.0, f64::max);
        v[1].escala = 100.0 / (mx * 1.25).max(10.0);
    }
    (v, vmax)
}

/// Agrupa por columnas de píxel si hay más puntos que espacio
fn reducir(pts: &[(f64, f64)], t0: f64, t1: f64, ancho: f64) -> Vec<(f64, f64)> {
    if (pts.len() as f64) < ancho * 1.5 {
        return pts.to_vec();
    }
    let n = ancho.max(1.0) as usize;
    let mut cubos: Vec<(f64, f64, f64)> = vec![(0.0, 0.0, 0.0); n + 1];
    for &(t, v) in pts {
        let i = (((t - t0) / (t1 - t0)).clamp(0.0, 1.0) * n as f64) as usize;
        cubos[i].0 += t;
        cubos[i].1 += v;
        cubos[i].2 += 1.0;
    }
    cubos.into_iter().filter(|c| c.2 > 0.0).map(|c| (c.0 / c.2, c.1 / c.2)).collect()
}

fn trazar(s: &gtk::Snapshot, p: R, serie: &Serie, t0: f64, t1: f64, vmax: f64, grosor: f64, hueco: f64) {
    let pts = reducir(&serie.pts, t0, t1, p.w);
    if pts.is_empty() {
        return;
    }
    let cr = s.append_cairo(&rect(R::n(p.x - 4.0, p.y - 4.0, p.w + 8.0, p.h + 8.0)));
    cr.rectangle(p.x - 2.0, p.y - 3.0, p.w + 4.0, p.h + 4.0);
    cr.clip();
    let x = |t: f64| p.x + (t - t0) / (t1 - t0) * p.w;
    let y = |v: f64| p.b() - (v * serie.escala / vmax).clamp(0.0, 1.0) * p.h;
    let mut tramos: Vec<Vec<(f64, f64)>> = vec![vec![]];
    for w in 0..pts.len() {
        if w > 0 && pts[w].0 - pts[w - 1].0 > hueco {
            tramos.push(vec![]);
        }
        tramos.last_mut().unwrap().push((x(pts[w].0), y(pts[w].1)));
    }
    let (r, g, b) = serie.color;
    for tr in tramos.iter().filter(|t| !t.is_empty()) {
        let camino = |cr: &cairo::Context| {
            cr.move_to(tr[0].0, tr[0].1);
            for q in &tr[1..] {
                cr.line_to(q.0, q.1);
            }
            if tr.len() == 1 {
                cr.line_to(tr[0].0 + 1.5, tr[0].1);
            }
        };
        if serie.relleno {
            camino(&cr);
            cr.line_to(tr.last().unwrap().0, p.b());
            cr.line_to(tr[0].0, p.b());
            cr.close_path();
            let gr = cairo::LinearGradient::new(0.0, p.y, 0.0, p.b());
            gr.add_color_stop_rgba(0.0, r, g, b, 0.34);
            gr.add_color_stop_rgba(1.0, r, g, b, 0.02);
            let _ = cr.set_source(&gr);
            let _ = cr.fill();
        }
        camino(&cr);
        cr.set_source_rgba(r, g, b, 0.95);
        cr.set_line_width(grosor);
        cr.set_line_join(cairo::LineJoin::Round);
        cr.set_line_cap(cairo::LineCap::Round);
        let _ = cr.stroke();
    }
}

fn valor_en(pts: &[(f64, f64)], t: f64) -> Option<(f64, f64)> {
    if pts.is_empty() {
        return None;
    }
    let i = pts.partition_point(|p| p.0 < t);
    let cands = [i.checked_sub(1), Some(i)];
    cands.iter().flatten().filter_map(|&j| pts.get(j)).min_by(|a, b| (a.0 - t).abs().total_cmp(&(b.0 - t).abs())).copied()
}

fn grafica_grande(w: &Lienzo, st: &Estado, s: &gtk::Snapshot, g: R, m: Metrica) {
    caja(s, g, 16.0, bl(0.035), Some(bl(0.07)));
    let dur_r = DURACIONES[st.rango];
    let t1 = datos::ahora();
    let t0 = t1 - dur_r;
    let (ss, vmax) = series(st, m, st.rango, t0);
    let p = R::n(g.x + 64.0, g.y + 16.0, g.w - 80.0, g.h - 44.0);
    let fmt_eje = ss[0].fmt;
    for k in 0..=4 {
        let y = p.b() - p.h * k as f64 / 4.0;
        s.append_color(&bl(if k == 0 { 0.12 } else { 0.05 }), &rect(R::n(p.x, y.round(), p.w, 1.0)));
        texto_c(w, s, p.x - 10.0, y, &tn(&esc(&fmt_eje(vmax * k as f64 / 4.0))), &f(8.5), bl(0.40), None, 1.0);
    }
    let fmt_t = match st.rango {
        0 | 1 => "%H:%M:%S",
        2 | 3 => "%H:%M",
        _ => "%a %d",
    };
    for k in 0..=4 {
        let t = t0 + dur_r * k as f64 / 4.0;
        let x = p.x + p.w * k as f64 / 4.0;
        let etiqueta = if k == 4 { "ahora".to_string() } else { hora(t, fmt_t) };
        texto(w, s, x, p.b() + 8.0, &tn(&esc(&etiqueta)), &f(8.5), bl(0.40), None, if k == 0 { 0.0 } else if k == 4 { 1.0 } else { 0.5 });
        if k > 0 && k < 4 {
            s.append_color(&bl(0.03), &rect(R::n(x.round(), p.y, 1.0, p.h)));
        }
    }
    let hueco = if st.rango <= 1 { 6.0 } else { 200.0 };
    for (i, se) in ss.iter().enumerate().rev() {
        trazar(s, p, se, t0, t1, vmax, if i == 0 { 2.2 } else { 1.6 }, hueco);
    }
    if ss.iter().all(|s| s.pts.is_empty()) {
        texto_c(w, s, p.cx(), p.cy(), "Aún no hay datos en este intervalo", &f(11.0), bl(0.45), None, 0.5);
    }
    // Leyenda
    let mut lx = g.r() - 16.0;
    for se in ss.iter().rev() {
        let (tw, _) = texto(w, s, lx, g.y + 10.0, se.nombre, &f(9.0), bl(0.6), None, 1.0);
        caja(s, R::n(lx - tw - 14.0, g.y + 15.0, 8.0, 8.0), 4.0, rgba(se.color, 1.0), None);
        lx -= tw + 30.0;
    }
    zona(st, Zona::Grafica, p);
    // Cursor
    if let (Some(Zona::Grafica), Some((px, _))) = (&st.hover, st.ptr) {
        let t = t0 + (px - p.x) / p.w * dur_r;
        s.append_color(&bl(0.35), &rect(R::n(px.round(), p.y, 1.0, p.h)));
        let mut lineas = vec![];
        for se in &ss {
            if let Some((tt, v)) = valor_en(&se.pts, t) {
                if (tt - t).abs() < dur_r / 40.0 + 3.0 {
                    let y = p.b() - (v * se.escala / vmax).clamp(0.0, 1.0) * p.h;
                    let pr = R::n(px - 5.0, y - 5.0, 10.0, 10.0);
                    caja(s, pr, 5.0, rgba(se.color, 1.0), Some(bl(0.9)));
                    lineas.push(format!("<span foreground='#{:02x}{:02x}{:02x}'>●</span>  {}  <b>{}</b>", (se.color.0 * 255.0) as u8, (se.color.1 * 255.0) as u8, (se.color.2 * 255.0) as u8, se.nombre, tn(&esc(&(se.fmt)(v)))));
                }
            }
        }
        let fmt_h = match st.rango {
            0 | 1 => "%H:%M:%S",
            4 => "%a %d · %H:%M",
            _ => "%H:%M",
        };
        let mut txt = format!("<span alpha='65%'>{}</span>", esc(&hora(t, fmt_h)));
        for l in &lineas {
            txt.push('\n');
            txt.push_str(l);
        }
        if st.rango >= 2 {
            if let Some(mi) = st.hist.minutos.iter().min_by(|a, b| (a.t - t).abs().total_cmp(&(b.t - t).abs())) {
                if (mi.t - t).abs() < 120.0 && !mi.top.is_empty() {
                    txt.push_str(&format!("\n<span alpha='65%'>Más activa:</span> {}", esc(&mi.top)));
                }
            }
        }
        let l = capa(w, &txt, &f(9.5), None);
        let (tw, th) = l.pixel_size();
        let (tw, th) = (tw as f64 + 24.0, th as f64 + 18.0);
        let mut bx = px + 16.0;
        if bx + tw > g.r() - 8.0 {
            bx = px - 16.0 - tw;
        }
        let by = p.y + 8.0;
        let br = R::n(bx, by, tw, th);
        s.append_outset_shadow(&rr(br, 12.0), &gdk::RGBA::new(0.0, 0.0, 0.0, 0.4), 0.0, 6.0, 0.0, 18.0);
        caja(s, br, 12.0, gdk::RGBA::new(0.10, 0.09, 0.16, 0.94), Some(bl(0.14)));
        s.save();
        s.translate(&pt(bx + 12.0, by + 9.0));
        s.append_layout(&l, &bl(0.95));
        s.restore();
    }
}

fn chispa(s: &gtk::Snapshot, st: &Estado, r: R, m: Metrica) {
    let t1 = datos::ahora();
    let t0 = t1 - 90.0;
    let (ss, vmax) = series(st, m, 0, t0);
    for (i, se) in ss.iter().enumerate().rev() {
        let se = Serie { relleno: i == 0, ..Serie { pts: se.pts.clone(), color: se.color, nombre: se.nombre, relleno: se.relleno, escala: se.escala, fmt: se.fmt } };
        trazar(s, r, &se, t0, t1, vmax, 1.6, 6.0);
    }
}

// ── Resúmenes ────────────────────────────────────────────────────────────────

fn estado_bat(st: &Estado) -> String {
    let s = &st.m.sis;
    let Some(b) = &s.bat else { return if s.ac { "Corriente".into() } else { "Sin batería".into() } };
    let base = match b.estado.as_str() {
        "Charging" => "Cargando",
        "Discharging" => "Con batería",
        "Full" => "Cargada",
        "Not charging" => "Conectado, sin cargar",
        _ => {
            if s.ac {
                "Conectado"
            } else {
                "Con batería"
            }
        }
    };
    match b.horas {
        Some(h) if h < 48.0 => format!("{base} · {}", dur(h * 3600.0)),
        _ => base.into(),
    }
}

fn resumen(st: &Estado, m: Metrica) -> (String, String, String) {
    let s = &st.m.sis;
    match m {
        Metrica::Cpu => (pct(s.cpu), format!("{} GHz · {} hilos", dec(s.mhz / 1000.0, 2), st.m.ncpu), s.temp_cpu.map(|t| format!("{} °C", dec(t, 0))).unwrap_or_default()),
        Metrica::Mem => (pct(s.mem_pct()), format!("{} de {}", tam(s.mem_usada() as f64), tam(s.mem_total as f64)), String::new()),
        Metrica::Gpu => {
            let g = &s.gpu;
            if !g.hay {
                (s.intel.map(|i| format!("{} MHz", i.0)).unwrap_or("—".into()), "Gráfica integrada".into(), String::new())
            } else if g.dormida {
                ("Reposo".into(), "Ahorrando energía".into(), String::new())
            } else {
                (
                    g.uso.map(pct).unwrap_or("—".into()),
                    match (g.vram, g.vram_total) {
                        (Some(a), Some(b)) => format!("{} de {}", tam(a * 1048576.0), tam(b * 1048576.0)),
                        _ => g.nombre.clone(),
                    },
                    g.temp.map(|t| format!("{} °C", dec(t, 0))).unwrap_or_default(),
                )
            }
        }
        Metrica::Disco => {
            let (l, e) = s.disco_total();
            let raiz = s.montajes.iter().find(|m| m.punto == "/");
            (vel(l + e), format!("L {} · E {}", tam(l), tam(e)), raiz.map(|r| format!("/ {}", pct((1.0 - r.libre as f64 / r.total.max(1) as f64) * 100.0))).unwrap_or_default())
        }
        Metrica::Red => {
            let act = s.redes.iter().filter(|i| i.activa && !i.nombre.starts_with("tailscale")).max_by(|a, b| (a.rx_total + a.tx_total).cmp(&(b.rx_total + b.tx_total)));
            (format!("↓ {}", vel(s.rx)), format!("↑ {}", vel(s.tx)), act.map(|i| if i.wifi { "Wi-Fi".to_string() } else { "Ethernet".to_string() }).unwrap_or_default())
        }
        Metrica::Energia => match &s.bat {
            Some(b) => (pct(b.pct), estado_bat(st), if b.vatios > 0.3 { format!("{} W", dec(b.vatios, 1)) } else { String::new() }),
            None => ("—".into(), estado_bat(st), String::new()),
        },
    }
}

fn estadisticas(st: &Estado, m: Metrica) -> Vec<(String, String)> {
    let s = &st.m.sis;
    let mut v: Vec<(String, String)> = vec![];
    let mut p = |a: &str, b: String| v.push((a.to_string(), b));
    match m {
        Metrica::Cpu => {
            p("Uso", pct(s.cpu));
            p("Velocidad", format!("{} GHz", dec(s.mhz / 1000.0, 2)));
            p("Máxima", format!("{} GHz", dec(s.mhz_max / 1000.0, 2)));
            p("Temperatura", s.temp_cpu.map(|t| format!("{} °C", dec(t, 0))).unwrap_or("—".into()));
            p("Procesos", s.nprocs.to_string());
            p("Hilos", s.nhilos.to_string());
            p("Carga media", format!("{} · {} · {}", dec(s.carga.0, 2), dec(s.carga.1, 2), dec(s.carga.2, 2)));
            p("Encendido", dur(s.uptime));
            if !s.ventiladores.is_empty() {
                let f: Vec<String> = s.ventiladores.iter().filter(|x| **x > 0).map(|x| x.to_string()).collect();
                p("Ventiladores", if f.is_empty() { "Parados".into() } else { format!("{} rpm", f.join(" · ")) });
            }
        }
        Metrica::Mem => {
            p("En uso", tam(s.mem_usada() as f64));
            p("Disponible", tam(s.mem_disp as f64));
            p("En caché", tam(s.mem_cache as f64));
            p("Compartida", tam(s.mem_compartida as f64));
            p("Total", tam(s.mem_total as f64));
            p("Intercambio", if s.swap_total > 0 { format!("{} de {}", tam((s.swap_total - s.swap_libre) as f64), tam(s.swap_total as f64)) } else { "Desactivado".into() });
        }
        Metrica::Gpu => {
            let g = &s.gpu;
            if g.hay {
                p("Uso", if g.dormida { "En reposo".into() } else { g.uso.map(pct).unwrap_or("—".into()) });
                p("Memoria (VRAM)", match (g.vram, g.vram_total) {
                    (Some(a), Some(b)) => format!("{} de {}", tam(a * 1048576.0), tam(b * 1048576.0)),
                    _ => "—".into(),
                });
                p("Temperatura", g.temp.map(|t| format!("{} °C", dec(t, 0))).unwrap_or("—".into()));
                p("Consumo", match (g.vatios, g.limite) {
                    (Some(a), Some(b)) => format!("{} W de {}", dec(a, 1), dec(b, 0)),
                    (Some(a), None) => format!("{} W", dec(a, 1)),
                    _ => "—".into(),
                });
                p("Frecuencia", match (g.reloj, g.reloj_max) {
                    (Some(a), Some(b)) => format!("{a:.0} / {b:.0} MHz"),
                    _ => "—".into(),
                });
                p("Estado", if g.pstate.is_empty() { "—".into() } else { g.pstate.clone() });
            }
            if let Some((a, b)) = s.intel {
                p("Intel integrada", format!("{a:.0} / {b:.0} MHz"));
            }
        }
        Metrica::Disco => {
            let (l, e) = s.disco_total();
            p("Lectura", vel(l));
            p("Escritura", vel(e));
            for d in &s.discos {
                p(&d.nombre, format!("{}{}", tam(d.tam as f64), d.temp.map(|t| format!(" · {} °C", dec(t, 0))).unwrap_or_default()));
            }
        }
        Metrica::Red => {
            p("Recibiendo", vel(s.rx));
            p("Enviando", vel(s.tx));
            let (r, t) = s.redes.iter().fold((0u64, 0u64), |a, i| (a.0 + i.rx_total, a.1 + i.tx_total));
            p("Recibido (sesión)", tam(r as f64));
            p("Enviado (sesión)", tam(t as f64));
            p("Interfaces activas", s.redes.iter().filter(|i| i.activa).count().to_string());
        }
        Metrica::Energia => {
            if let Some(b) = &s.bat {
                p("Batería", pct(b.pct));
                p("Estado", estado_bat(st));
                p("Consumo", format!("{} W", dec(b.vatios, 1)));
                p("Salud", if b.wh_diseno > 0.0 { pct(b.wh_llena / b.wh_diseno * 100.0) } else { "—".into() });
                p("Capacidad", format!("{} de {} Wh", dec(b.wh_llena, 0), dec(b.wh_diseno, 0)));
                p("Voltaje", format!("{} V", dec(b.voltios, 1)));
            }
            p("Corriente", if s.ac { "Conectado".into() } else { "Desconectado".into() });
            if let Some(w) = s.gpu.vatios {
                p("GPU dedicada", format!("{} W", dec(w, 1)));
            }
            let perfil = PERFILES.iter().find(|x| x.0 == st.perfil).map(|x| x.1).unwrap_or("—");
            p("Perfil", perfil.to_string());
        }
    }
    v
}

fn dispositivo(st: &Estado, m: Metrica) -> String {
    let s = &st.m.sis;
    match m {
        Metrica::Cpu => format!("{} · {} hilos", s.modelo_cpu, st.m.ncpu),
        Metrica::Mem => tam(s.mem_total as f64),
        Metrica::Gpu => {
            if s.gpu.hay {
                s.gpu.nombre.clone()
            } else {
                "Gráfica integrada".into()
            }
        }
        Metrica::Disco => s.discos.iter().map(|d| d.modelo.clone()).filter(|m| !m.is_empty()).collect::<Vec<_>>().join(" · "),
        Metrica::Red => s.redes.iter().filter(|i| i.activa).map(|i| i.nombre.clone()).collect::<Vec<_>>().join(" · "),
        Metrica::Energia => s.bat.as_ref().map(|b| format!("Batería {}", b.modelo)).unwrap_or_default(),
    }
}

// ── Partes del panel ─────────────────────────────────────────────────────────

fn cabecera(w: &Lienzo, st: &Estado, s: &gtk::Snapshot, c: R) {
    let lr = R::n(c.x, c.cy() - 21.0, 42.0, 42.0);
    logo(s, lr);
    texto(w, s, lr.r() + 14.0, c.cy() - 22.0, "<b>Pulso</b>", &f(16.5), bl(0.97), None, 0.0);
    let sub = format!("{} · encendido {}", esc(&st.m.sis.host), dur(st.m.sis.uptime));
    texto(w, s, lr.r() + 14.0, c.cy() + 2.0, &sub, &f(9.5), bl(0.52), None, 0.0);

    // Pestañas
    let tabs = [(Tab::Procesos, "Procesos"), (Tab::Rendimiento, "Rendimiento"), (Tab::Historial, "Historial")];
    let tw = 138.0;
    let cont = R::n(c.cx() - (tw * 3.0 + 8.0) / 2.0, c.cy() - 22.0, tw * 3.0 + 8.0, 44.0);
    caja(s, cont, 22.0, bl(0.055), Some(bl(0.08)));
    let i_act = tabs.iter().position(|t| t.0 == st.tab).unwrap_or(0);
    let obj = cont.x + 4.0 + tw * i_act as f64;
    let mut x = st.tab_x.get();
    if x < 0.0 {
        x = obj;
    }
    x += (obj - x) * 0.3;
    if (obj - x).abs() < 0.5 {
        x = obj;
    } else {
        st.anim.set(true);
    }
    st.tab_x.set(x);
    let pill = R::n(x, cont.y + 4.0, tw, 36.0);
    s.append_outset_shadow(&rr(pill, 18.0), &gdk::RGBA::new(0.0, 0.0, 0.0, 0.25), 0.0, 2.0, 0.0, 8.0);
    s.push_rounded_clip(&rr(pill, 18.0));
    s.append_linear_gradient(&rect(pill), &pt(pill.x, pill.y), &pt(pill.x, pill.b()), &[gsk::ColorStop::new(0.0, rgba(ACENTO, 0.55)), gsk::ColorStop::new(1.0, rgba(ACENTO, 0.32))]);
    s.pop();
    s.append_border(&rr(pill, 18.0), &[1.0; 4], &[bl(0.22); 4]);
    for (i, (t, nombre)) in tabs.iter().enumerate() {
        let r = R::n(cont.x + 4.0 + tw * i as f64, cont.y + 4.0, tw, 36.0);
        if sobre(st, &Zona::Tab(*t)) && *t != st.tab {
            caja(s, r, 18.0, bl(0.05), None);
        }
        let activo = *t == st.tab;
        texto_c(w, s, r.cx(), r.cy(), if activo { format!("<b>{nombre}</b>") } else { nombre.to_string() }.as_str(), &f(10.5), bl(if activo { 1.0 } else { 0.68 }), None, 0.5);
        zona(st, Zona::Tab(*t), r);
    }

    // Cerrar
    let cr = R::n(c.r() - 40.0, c.cy() - 20.0, 40.0, 40.0);
    caja(s, cr, 20.0, bl(if sobre(st, &Zona::Cerrar) { 0.16 } else { 0.07 }), Some(bl(0.10)));
    simbolo(w, s, "window-close-symbolic", cr.cx() - 8.0, cr.cy() - 8.0, 16.0, bl(0.85));
    zona(st, Zona::Cerrar, cr);

    // Búsqueda
    let ancho = (c.r() - 54.0 - (cont.r() + 24.0)).min(380.0);
    let sr = R::n(cr.x - 14.0 - ancho, c.cy() - 20.0, ancho, 40.0);
    let activa = !st.buscar.is_empty();
    caja(s, sr, 20.0, bl(if activa { 0.10 } else { 0.065 }), Some(if activa { rgba(ACENTO, 0.7) } else { bl(0.10) }));
    simbolo(w, s, "system-search-symbolic", sr.x + 14.0, sr.cy() - 8.0, 16.0, bl(0.6));
    if activa {
        let (tw, _) = texto_c(w, s, sr.x + 40.0, sr.cy(), &esc(&st.buscar), &f(10.5), bl(0.97), Some(sr.w - 80.0), 0.0);
        s.append_color(&rgba(ACENTO, 1.0), &rect(R::n(sr.x + 41.0 + tw, sr.cy() - 9.0, 1.5, 18.0)));
        let lr = R::n(sr.r() - 34.0, sr.cy() - 13.0, 26.0, 26.0);
        caja(s, lr, 13.0, bl(if sobre(st, &Zona::Limpiar) { 0.18 } else { 0.08 }), None);
        simbolo(w, s, "window-close-symbolic", lr.cx() - 6.0, lr.cy() - 6.0, 12.0, bl(0.8));
        zona(st, Zona::Limpiar, lr);
    } else {
        texto_c(w, s, sr.x + 40.0, sr.cy(), "Escribe para buscar apps, procesos o PID", &f(10.0), bl(0.40), Some(sr.w - 56.0), 0.0);
    }
}

fn lateral(w: &Lienzo, st: &Estado, s: &gtk::Snapshot, r: R) {
    let gap = 10.0;
    let ch = (r.h - gap * 5.0) / 6.0;
    for (i, m) in METRICAS.iter().enumerate() {
        let cr = R::n(r.x, r.y + i as f64 * (ch + gap), r.w, ch);
        let col = color(*m);
        let sel = st.tab == Tab::Rendimiento && st.metrica == *m;
        let hov = sobre(st, &Zona::Tarjeta(*m));
        caja(s, cr, 16.0, if sel { rgba(col, 0.15) } else { bl(if hov { 0.075 } else { 0.045 }) }, Some(if sel { rgba(col, 0.55) } else { bl(0.075) }));
        let (valor, sub, extra) = resumen(st, *m);
        caja(s, R::n(cr.x + 16.0, cr.y + 17.0, 8.0, 8.0), 4.0, rgba(col, 1.0), None);
        texto(w, s, cr.x + 31.0, cr.y + 12.0, &format!("<span letter_spacing='900'>{}</span>", titulo(*m).to_uppercase()), &fm("Medium", 8.5), bl(0.62), None, 0.0);
        if !extra.is_empty() {
            texto(w, s, cr.r() - 14.0, cr.y + 12.0, &tn(&esc(&extra)), &f(9.0), bl(0.6), None, 1.0);
        }
        let grande = ch > 100.0;
        texto(w, s, cr.x + 15.0, cr.y + 31.0, &tn(&esc(&valor)), &fm("Light", if grande { 21.0 } else { 17.0 }), bl(0.97), Some(cr.w * 0.5), 0.0);
        texto(w, s, cr.x + 16.0, cr.b() - 24.0, &tn(&esc(&sub)), &f(8.8), bl(0.52), Some(cr.w * 0.52), 0.0);
        let sp = R::n(cr.x + cr.w * 0.50, cr.y + 34.0, cr.w * 0.50 - 14.0, cr.h - 46.0);
        if sp.h > 12.0 {
            chispa(s, st, sp, *m);
        }
        zona(st, Zona::Tarjeta(*m), cr);
    }
}

// ── Procesos ─────────────────────────────────────────────────────────────────

enum FilaV<'a> {
    Sec(Seccion, usize),
    G(&'a Grupo),
    P(&'a Proc),
}
fn alto(f: &FilaV) -> f64 {
    match f {
        FilaV::Sec(..) => 36.0,
        FilaV::G(_) => 50.0,
        FilaV::P(_) => 38.0,
    }
}

fn nombre_seccion(s: Seccion) -> &'static str {
    match s {
        Seccion::Apps => "Aplicaciones",
        Seccion::Fondo => "Segundo plano",
        Seccion::Sistema => "Sistema",
    }
}

fn construir_filas<'a>(st: &'a Estado, por_pid: &HashMap<i32, &'a Proc>) -> Vec<FilaV<'a>> {
    let q = st.buscar.trim().to_lowercase();
    let mut out = vec![];
    for sec in [Seccion::Apps, Seccion::Fondo, Seccion::Sistema] {
        let mut gs: Vec<(&Grupo, Vec<&Proc>, bool)> = vec![];
        for g in st.m.grupos.iter().filter(|g| g.seccion == sec) {
            let hijos: Vec<&Proc> = g.pids.iter().filter_map(|p| por_pid.get(p).copied()).collect();
            if q.is_empty() {
                gs.push((g, hijos, false));
                continue;
            }
            let propio = g.nombre.to_lowercase().contains(&q) || g.sub.to_lowercase().contains(&q) || g.clave.to_lowercase().contains(&q);
            if propio {
                gs.push((g, hijos, false));
            } else {
                let h: Vec<&Proc> = hijos.into_iter().filter(|p| p.nombre.to_lowercase().contains(&q) || p.cmd.to_lowercase().contains(&q) || p.pid.to_string().starts_with(&q)).collect();
                if !h.is_empty() {
                    gs.push((g, h, true));
                }
            }
        }
        if gs.is_empty() {
            continue;
        }
        let clave_orden = |g: &Grupo| -> f64 {
            match st.orden {
                Col::Cpu => g.cpu,
                Col::Mem => g.mem as f64,
                Col::Disco => g.disco,
                Col::Pid => *g.pids.iter().min().unwrap_or(&0) as f64,
                Col::Nombre => 0.0,
            }
        };
        gs.sort_by(|a, b| {
            let o = if st.orden == Col::Nombre { a.0.nombre.to_lowercase().cmp(&b.0.nombre.to_lowercase()) } else { clave_orden(a.0).total_cmp(&clave_orden(b.0)).then(b.0.nombre.cmp(&a.0.nombre)) };
            if st.desc { o.reverse() } else { o }
        });
        out.push(FilaV::Sec(sec, gs.len()));
        if st.plegadas.contains(&sec) && q.is_empty() {
            continue;
        }
        for (g, mut hijos, forzar) in gs {
            out.push(FilaV::G(g));
            if forzar || (st.expandidos.contains(&g.clave) && g.pids.len() > 1) {
                hijos.sort_by(|a, b| b.cpu.total_cmp(&a.cpu).then(b.mem.cmp(&a.mem)));
                for p in hijos {
                    out.push(FilaV::P(p));
                }
            }
        }
    }
    out
}

struct Columnas {
    nombre: R,
    cpu: R,
    mem: R,
    disco: R,
    pid: R,
    acc: R,
}
fn columnas(x: f64, r: f64) -> Columnas {
    let acc = R::n(r - 130.0, 0.0, 130.0, 0.0);
    let pid = R::n(acc.x - 84.0, 0.0, 84.0, 0.0);
    let disco = R::n(pid.x - 108.0, 0.0, 108.0, 0.0);
    let mem = R::n(disco.x - 112.0, 0.0, 112.0, 0.0);
    let cpu = R::n(mem.x - 96.0, 0.0, 96.0, 0.0);
    Columnas { nombre: R::n(x, 0.0, cpu.x - x - 12.0, 0.0), cpu, mem, disco, pid, acc }
}

fn boton_finalizar(w: &Lienzo, st: &Estado, s: &gtk::Snapshot, acc: R, cy: f64, fila: Fila, protegido: bool, clave: &str) {
    let br = R::n(acc.x + 10.0, cy - 15.0, acc.w - 20.0, 30.0);
    if protegido {
        simbolo(w, s, "changes-prevent-symbolic", br.x + 8.0, cy - 7.0, 14.0, bl(0.4));
        texto_c(w, s, br.x + 28.0, cy, "Protegido", &f(9.0), bl(0.4), None, 0.0);
        return;
    }
    let z = Zona::Finalizar(fila);
    let hov = sobre(st, &z);
    let (txt, fondo) = match st.finalizando.get(clave).map(|t| t.elapsed().as_secs_f64()) {
        Some(t) if t < 2.5 => ("Cerrando…", bl(0.08)),
        Some(_) => ("Forzar cierre", rgba(ROJO, if hov { 0.85 } else { 0.65 })),
        None => ("Finalizar", rgba(ROJO, if hov { 0.55 } else { 0.24 })),
    };
    caja(s, br, 15.0, fondo, Some(rgba(ROJO, if hov { 0.9 } else { 0.45 })));
    texto_c(w, s, br.cx(), cy, txt, &fm("Medium", 9.5), bl(0.96), None, 0.5);
    zona(st, z, br);
}

fn celda_calor(s: &gtk::Snapshot, col: R, y: f64, h: f64, c: C, intensidad: f64) {
    if intensidad > 0.005 {
        caja(s, R::n(col.x + 3.0, y + 5.0, col.w - 6.0, h - 10.0), 9.0, rgba(c, 0.06 + intensidad.min(1.0) * 0.36), None);
    }
}

pub fn seguir_seleccion(_st: &Estado) {
    SEGUIR.with(|s| s.set(true));
}
thread_local! {
    static SEGUIR: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn procesos(w: &Lienzo, st: &Estado, s: &gtk::Snapshot, c: R) {
    let cols = columnas(c.x + 18.0, c.r() - 10.0);
    let hy = c.y + 10.0;
    let hh = 50.0;
    let sis = &st.m.sis;
    let (dl, de) = sis.disco_total();
    let napps = st.m.grupos.iter().filter(|g| g.seccion == Seccion::Apps).count();
    texto(w, s, cols.nombre.x + 8.0, hy + 8.0, "Nombre", &fm("Medium", 10.5), bl(0.85), None, 0.0);
    texto(w, s, cols.nombre.x + 8.0, hy + 27.0, &tn(&format!("{napps} apps · {} procesos", sis.nprocs)), &f(8.8), bl(0.45), None, 0.0);
    let flecha = |c: Col| if st.orden == c { if st.desc { " ▾" } else { " ▴" } } else { "" };
    let cab = [
        (Col::Cpu, cols.cpu, "CPU", pct(sis.cpu)),
        (Col::Mem, cols.mem, "Memoria", pct(sis.mem_pct())),
        (Col::Disco, cols.disco, "Disco", vel(dl + de)),
        (Col::Pid, cols.pid, "PID", String::new()),
    ];
    for (col, r, nombre, total) in &cab {
        let celda = R::n(r.x, hy, r.w, hh);
        if sobre(st, &Zona::Col(*col)) || st.orden == *col {
            caja(s, celda.dentro(2.0), 10.0, bl(if st.orden == *col { 0.06 } else { 0.04 }), None);
        }
        if !total.is_empty() {
            texto(w, s, r.r() - 10.0, hy + 6.0, &tn(&esc(total)), &fm("Medium", 12.0), bl(0.95), None, 1.0);
        }
        texto(w, s, r.r() - 10.0, hy + if total.is_empty() { 16.0 } else { 28.0 }, &format!("{nombre}{}", flecha(*col)), &f(8.8), bl(0.55), None, 1.0);
        zona(st, Zona::Col(*col), celda);
    }
    let nr = R::n(cols.nombre.x, hy, 200.0, hh);
    zona(st, Zona::Col(Col::Nombre), nr);
    if st.orden == Col::Nombre {
        texto(w, s, cols.nombre.x + 62.0, hy + 8.0, flecha(Col::Nombre), &f(10.0), bl(0.6), None, 0.0);
    }
    s.append_color(&bl(0.08), &rect(R::n(c.x + 12.0, hy + hh + 4.0, c.w - 24.0, 1.0)));

    let lr = R::n(c.x + 6.0, hy + hh + 6.0, c.w - 12.0, c.b() - (hy + hh + 6.0) - 8.0);
    st.lista.set(lr);
    st.lista2.set(R::default());
    let por_pid: HashMap<i32, &Proc> = st.m.procs.iter().map(|p| (p.pid, p)).collect();
    let filas = construir_filas(st, &por_pid);
    *st.filas.borrow_mut() = filas
        .iter()
        .filter_map(|f| match f {
            FilaV::G(g) => Some(Fila::G(g.clave.clone())),
            FilaV::P(p) => Some(Fila::P(p.pid)),
            _ => None,
        })
        .collect();
    let total: f64 = filas.iter().map(alto).sum::<f64>() + 8.0;
    let max = (total - lr.h).max(0.0);
    st.scroll_max.set(max);
    if SEGUIR.with(|x| x.replace(false)) {
        let mut y = 0.0;
        for fv in &filas {
            let id = match fv {
                FilaV::G(g) => Some(Fila::G(g.clave.clone())),
                FilaV::P(p) => Some(Fila::P(p.pid)),
                _ => None,
            };
            if id.is_some() && id == st.sel {
                let o = st.scroll_obj.get();
                if y < o {
                    st.scroll_obj.set(y - 6.0);
                } else if y + alto(fv) > o + lr.h {
                    st.scroll_obj.set(y + alto(fv) - lr.h + 6.0);
                }
                break;
            }
            y += alto(fv);
        }
    }
    let off = suavizar(st, &st.scroll, &st.scroll_obj, max);

    if filas.is_empty() {
        texto_c(w, s, lr.cx(), lr.y + 80.0, &format!("Nada coincide con «{}»", esc(&st.buscar)), &f(12.0), bl(0.5), None, 0.5);
    }
    s.push_clip(&rect(lr));
    let mut y = lr.y - off;
    let mem_ref = (sis.mem_total as f64 * 0.12).max(1.0);
    for fv in &filas {
        let h = alto(fv);
        if y + h < lr.y || y > lr.b() {
            y += h;
            continue;
        }
        let r = R::n(lr.x, y, lr.w, h);
        let visible = R::n(r.x, r.y.max(lr.y), r.w, (r.b().min(lr.b()) - r.y.max(lr.y)).max(0.0));
        match fv {
            FilaV::Sec(sec, n) => {
                let plegada = st.plegadas.contains(sec) && st.buscar.is_empty();
                if sobre(st, &Zona::Seccion(*sec)) {
                    caja(s, r.dentro(2.0), 10.0, bl(0.04), None);
                }
                simbolo(w, s, if plegada { "pan-end-symbolic" } else { "pan-down-symbolic" }, r.x + 10.0, r.cy() - 7.0, 14.0, bl(0.55));
                let (tw, _) = texto_c(w, s, r.x + 30.0, r.cy() + 2.0, &format!("<b>{}</b>", nombre_seccion(*sec)), &f(10.0), bl(0.78), None, 0.0);
                texto_c(w, s, r.x + 38.0 + tw, r.cy() + 2.0, &n.to_string(), &f(9.0), bl(0.42), None, 0.0);
                s.append_color(&bl(0.05), &rect(R::n(r.x + 52.0 + tw + 16.0, r.cy() + 2.0, (r.w - tw - 80.0).max(0.0), 1.0)));
                zona(st, Zona::Seccion(*sec), visible);
            }
            FilaV::G(g) => {
                let fila = Fila::G(g.clave.clone());
                let sel = st.sel.as_ref() == Some(&fila);
                let hov = matches!(&st.hover, Some(Zona::Fila(f)) | Some(Zona::Finalizar(f)) if *f == fila) || sobre(st, &Zona::Expandir(g.clave.clone()));
                if sel {
                    caja(s, r.dentro(2.0), 12.0, rgba(ACENTO, 0.20), Some(rgba(ACENTO, 0.45)));
                } else if hov {
                    caja(s, r.dentro(2.0), 12.0, bl(0.05), None);
                }
                zona(st, Zona::Fila(fila.clone()), visible);
                if g.pids.len() > 1 {
                    let er = R::n(r.x + 6.0, r.cy() - 12.0, 24.0, 24.0);
                    let abierto = st.expandidos.contains(&g.clave);
                    if sobre(st, &Zona::Expandir(g.clave.clone())) {
                        caja(s, er, 12.0, bl(0.1), None);
                    }
                    simbolo(w, s, if abierto { "pan-down-symbolic" } else { "pan-end-symbolic" }, er.x + 5.0, er.y + 5.0, 14.0, bl(0.6));
                    zona(st, Zona::Expandir(g.clave.clone()), er);
                }
                let respaldo = match g.seccion {
                    Seccion::Apps => "application-x-executable",
                    Seccion::Fondo => "system-run",
                    Seccion::Sistema => "preferences-system",
                };
                icono_app(w, s, &g.icono, respaldo, &g.nombre, R::n(r.x + 34.0, r.cy() - 14.0, 28.0, 28.0));
                let nx = r.x + 74.0;
                let ancho = cols.nombre.r() - nx;
                let cuenta = if g.pids.len() > 1 { format!("  <span alpha='45%' font_features='tnum'>{}</span>", g.pids.len()) } else { String::new() };
                texto(w, s, nx, r.cy() - 18.0, &format!("<span weight='500'>{}</span>{cuenta}", esc(&g.nombre)), &f(10.8), bl(0.96), Some(ancho), 0.0);
                texto(w, s, nx, r.cy() + 1.0, &esc(&g.sub), &f(8.8), bl(0.48), Some(ancho), 0.0);
                celda_calor(s, cols.cpu, r.y, h, color(Metrica::Cpu), g.cpu / 25.0);
                celda_calor(s, cols.mem, r.y, h, color(Metrica::Mem), g.mem as f64 / mem_ref);
                celda_calor(s, cols.disco, r.y, h, color(Metrica::Disco), g.disco / (20.0 * 1048576.0));
                texto_c(w, s, cols.cpu.r() - 10.0, r.cy(), &tn(&format!("{} %", dec(g.cpu, 1))), &f(10.0), bl(if g.cpu >= 0.05 { 0.95 } else { 0.45 }), None, 1.0);
                texto_c(w, s, cols.mem.r() - 10.0, r.cy(), &tn(&tam(g.mem as f64)), &f(10.0), bl(0.92), None, 1.0);
                texto_c(w, s, cols.disco.r() - 10.0, r.cy(), &tn(&vel(g.disco)), &f(10.0), bl(if g.disco > 0.0 { 0.92 } else { 0.4 }), None, 1.0);
                let pid = g.pids.iter().min().copied().unwrap_or(0);
                texto_c(w, s, cols.pid.r() - 10.0, r.cy(), &tn(&pid.to_string()), &f(9.5), bl(0.5), None, 1.0);
                if hov || sel {
                    boton_finalizar(w, st, s, cols.acc, r.cy(), fila, g.protegido, &g.clave);
                }
            }
            FilaV::P(p) => {
                let fila = Fila::P(p.pid);
                let sel = st.sel.as_ref() == Some(&fila);
                let hov = matches!(&st.hover, Some(Zona::Fila(f)) | Some(Zona::Finalizar(f)) if *f == fila);
                if sel {
                    caja(s, R::n(r.x + 64.0, r.y + 2.0, r.w - 66.0, r.h - 4.0), 10.0, rgba(ACENTO, 0.18), Some(rgba(ACENTO, 0.4)));
                } else if hov {
                    caja(s, R::n(r.x + 64.0, r.y + 2.0, r.w - 66.0, r.h - 4.0), 10.0, bl(0.045), None);
                }
                s.append_color(&bl(0.10), &rect(R::n(r.x + 47.0, r.y, 1.0, r.h)));
                caja(s, R::n(r.x + 74.0, r.cy() - 3.0, 6.0, 6.0), 3.0, bl(0.35), None);
                zona(st, Zona::Fila(fila.clone()), visible);
                let nx = r.x + 90.0;
                let ancho = cols.nombre.r() - nx;
                let cmd = p.cmd.replace('\0', " ");
                texto(w, s, nx, r.cy() - 15.0, &esc(&p.nombre), &f(9.8), bl(0.88), Some(ancho), 0.0);
                texto(w, s, nx, r.cy() + 1.0, &esc(cmd.trim()), &f(8.0), bl(0.40), Some(ancho), 0.0);
                celda_calor(s, cols.cpu, r.y, h, color(Metrica::Cpu), p.cpu / 25.0);
                texto_c(w, s, cols.cpu.r() - 10.0, r.cy(), &tn(&format!("{} %", dec(p.cpu, 1))), &f(9.3), bl(if p.cpu >= 0.05 { 0.88 } else { 0.4 }), None, 1.0);
                texto_c(w, s, cols.mem.r() - 10.0, r.cy(), &tn(&tam(p.mem as f64)), &f(9.3), bl(0.8), None, 1.0);
                texto_c(w, s, cols.disco.r() - 10.0, r.cy(), &tn(&vel(p.disco)), &f(9.3), bl(if p.disco > 0.0 { 0.8 } else { 0.35 }), None, 1.0);
                texto_c(w, s, cols.pid.r() - 10.0, r.cy(), &tn(&p.pid.to_string()), &f(9.3), bl(0.6), None, 1.0);
                if hov || sel {
                    let prot = p.pid <= 1 || p.pid == st.m.mi_pid || p.uid != st.m.yo || datos::PROTEGIDOS.contains(&p.nombre.as_str());
                    boton_finalizar(w, st, s, cols.acc, r.cy(), fila, prot, &format!("p:{}", p.pid));
                }
            }
        }
        y += h;
    }
    s.pop();
    barra_scroll(s, lr, off, max, total);
}

fn barra_scroll(s: &gtk::Snapshot, lr: R, off: f64, max: f64, total: f64) {
    if max <= 0.0 {
        return;
    }
    let alto = (lr.h * lr.h / total).max(40.0);
    let y = lr.y + (lr.h - alto) * (off / max);
    caja(s, R::n(lr.r() - 4.0, y, 4.0, alto), 2.0, bl(0.22), None);
}

// ── Rendimiento ──────────────────────────────────────────────────────────────

fn chips(w: &Lienzo, st: &Estado, s: &gtk::Snapshot, derecha: f64, cy: f64, etiquetas: &[&str], activo: usize, z: fn(usize) -> Zona) {
    let anchos: Vec<f64> = etiquetas.iter().map(|e| medir(w, e, &f(9.5)).0 + 26.0).collect();
    let total: f64 = anchos.iter().sum::<f64>() + 8.0;
    let cont = R::n(derecha - total, cy - 17.0, total, 34.0);
    caja(s, cont, 17.0, bl(0.05), Some(bl(0.08)));
    let mut x = cont.x + 4.0;
    for (i, e) in etiquetas.iter().enumerate() {
        let r = R::n(x, cont.y + 4.0, anchos[i], 26.0);
        let zz = z(i);
        if i == activo {
            caja(s, r, 13.0, rgba(ACENTO, 0.45), Some(bl(0.2)));
        } else if sobre(st, &zz) {
            caja(s, r, 13.0, bl(0.07), None);
        }
        texto_c(w, s, r.cx(), r.cy(), if i == activo { format!("<b>{e}</b>") } else { e.to_string() }.as_str(), &f(9.5), bl(if i == activo { 1.0 } else { 0.65 }), None, 0.5);
        zona(st, zz, r);
        x += anchos[i];
    }
}

fn baldosas(w: &Lienzo, s: &gtk::Snapshot, area: R, datos: &[(String, String)]) {
    let cols = if area.w > 640.0 { 3 } else { 2 };
    let gap = 10.0;
    let tw = (area.w - gap * (cols as f64 - 1.0)) / cols as f64;
    let th = 60.0;
    for (i, (k, v)) in datos.iter().enumerate() {
        let (cx, cy) = (i % cols, i / cols);
        let r = R::n(area.x + cx as f64 * (tw + gap), area.y + cy as f64 * (th + gap), tw, th);
        if r.b() > area.b() + 1.0 {
            break;
        }
        caja(s, r, 12.0, bl(0.04), Some(bl(0.06)));
        texto(w, s, r.x + 14.0, r.y + 9.0, &esc(k), &f(8.8), bl(0.52), Some(r.w - 24.0), 0.0);
        texto(w, s, r.x + 14.0, r.y + 26.0, &tn(&esc(v)), &fm("Light", 14.0), bl(0.96), Some(r.w - 24.0), 0.0);
    }
}

fn barra(s: &gtk::Snapshot, r: R, partes: &[(f64, C, f64)]) {
    caja(s, r, r.h / 2.0, bl(0.07), None);
    s.push_rounded_clip(&rr(r, r.h / 2.0));
    let mut x = r.x;
    for (frac, c, a) in partes {
        let ww = r.w * frac.clamp(0.0, 1.0);
        s.append_color(&rgba(*c, *a), &rect(R::n(x, r.y, ww, r.h)));
        x += ww;
    }
    s.pop();
}

fn top_apps(w: &Lienzo, s: &gtk::Snapshot, area: R, titulo_: &str, items: Vec<(&Grupo, f64, String)>, c: C) {
    texto(w, s, area.x, area.y, titulo_, &fm("Medium", 10.0), bl(0.75), None, 0.0);
    let maxv = items.iter().map(|x| x.1).fold(0.0, f64::max).max(1e-9);
    let mut y = area.y + 26.0;
    for (g, v, etiqueta) in items {
        if y + 34.0 > area.b() {
            break;
        }
        icono_app(w, s, &g.icono, "application-x-executable", &g.nombre, R::n(area.x, y + 3.0, 22.0, 22.0));
        texto(w, s, area.x + 32.0, y + 1.0, &esc(&g.nombre), &f(9.5), bl(0.9), Some(area.w - 130.0), 0.0);
        texto(w, s, area.r(), y + 1.0, &tn(&esc(&etiqueta)), &f(9.5), bl(0.8), None, 1.0);
        barra(s, R::n(area.x + 32.0, y + 21.0, area.w - 32.0, 4.0), &[(v / maxv, c, 0.85)]);
        y += 36.0;
    }
}

fn extra(w: &Lienzo, st: &Estado, s: &gtk::Snapshot, a: R, m: Metrica) {
    let sis = &st.m.sis;
    let col = color(m);
    match m {
        Metrica::Cpu => {
            texto(w, s, a.x, a.y, "Núcleos", &fm("Medium", 10.0), bl(0.75), None, 0.0);
            let n = sis.nucleos.len().max(1);
            let cols = if n > 12 { n.div_ceil(2) } else { n };
            let filas = n.div_ceil(cols);
            let gap = 6.0;
            let cw = (a.w - gap * (cols as f64 - 1.0)) / cols as f64;
            let ch = ((a.h - 30.0 - gap * (filas as f64 - 1.0)) / filas as f64).min(110.0);
            for (i, u) in sis.nucleos.iter().enumerate() {
                let r = R::n(a.x + (i % cols) as f64 * (cw + gap), a.y + 26.0 + (i / cols) as f64 * (ch + gap), cw, ch);
                caja(s, r, 8.0, bl(0.04), Some(bl(0.06)));
                let lleno = (r.h - 4.0) * (u / 100.0);
                s.push_rounded_clip(&rr(r.dentro(2.0), 6.0));
                s.append_linear_gradient(
                    &rect(R::n(r.x, r.b() - 2.0 - lleno, r.w, lleno)),
                    &pt(r.x, r.b() - lleno),
                    &pt(r.x, r.b()),
                    &[gsk::ColorStop::new(0.0, rgba(col, 0.85)), gsk::ColorStop::new(1.0, rgba(col, 0.30))],
                );
                s.pop();
                texto(w, s, r.cx(), r.y + 5.0, &tn(&format!("{u:.0}")), &f(8.0), bl(0.85), None, 0.5);
            }
        }
        Metrica::Mem => {
            texto(w, s, a.x, a.y, "Composición", &fm("Medium", 10.0), bl(0.75), None, 0.0);
            let t = sis.mem_total.max(1) as f64;
            let usada = sis.mem_usada() as f64;
            let cache = (sis.mem_cache as f64).min(t - usada);
            barra(s, R::n(a.x, a.y + 26.0, a.w, 14.0), &[(usada / t, col, 0.9), (cache / t, col, 0.35)]);
            let ley = format!(
                "<span foreground='#c06bfa'>●</span> En uso {}     <span foreground='#c06bfa' alpha='45%'>●</span> Caché {}     <span alpha='40%'>●</span> Libre {}",
                tam(usada),
                tam(cache),
                tam((t - usada - cache).max(0.0))
            );
            texto(w, s, a.x, a.y + 48.0, &tn(&ley), &f(9.0), bl(0.65), Some(a.w), 0.0);
            let mut gs: Vec<&Grupo> = st.m.grupos.iter().collect();
            gs.sort_by(|x, y| y.mem.cmp(&x.mem));
            let items = gs.into_iter().take(6).map(|g| (g, g.mem as f64, tam(g.mem as f64))).collect();
            top_apps(w, s, R::n(a.x, a.y + 80.0, a.w, a.h - 80.0), "Más memoria", items, col);
        }
        Metrica::Gpu => {
            let g = &sis.gpu;
            let mut y = a.y;
            if g.hay {
                texto(w, s, a.x, y, &esc(&g.nombre), &fm("Medium", 10.0), bl(0.75), None, 0.0);
                if let (Some(u), Some(t)) = (g.vram, g.vram_total) {
                    barra(s, R::n(a.x, y + 26.0, a.w, 12.0), &[(u / t.max(1.0), color2(m), 0.85)]);
                    texto(w, s, a.x, y + 44.0, &tn(&format!("VRAM {} de {}", tam(u * 1048576.0), tam(t * 1048576.0))), &f(9.0), bl(0.6), None, 0.0);
                }
                if let Some(u) = g.uso {
                    barra(s, R::n(a.x, y + 70.0, a.w, 12.0), &[(u / 100.0, col, 0.85)]);
                    texto(w, s, a.x, y + 88.0, &tn(&format!("Uso {}", pct(u))), &f(9.0), bl(0.6), None, 0.0);
                }
                if g.dormida {
                    texto(w, s, a.x, y + 30.0, "La gráfica dedicada está en reposo y no se despierta para medirla.", &f(9.5), bl(0.6), Some(a.w), 0.0);
                }
                y += 124.0;
            }
            if let Some((act, max)) = sis.intel {
                texto(w, s, a.x, y, "Intel Iris Xe (integrada)", &fm("Medium", 10.0), bl(0.75), None, 0.0);
                barra(s, R::n(a.x, y + 26.0, a.w, 12.0), &[(act / max.max(1.0), (0.35, 0.78, 0.98), 0.85)]);
                texto(w, s, a.x, y + 44.0, &tn(&format!("Frecuencia {act:.0} de {max:.0} MHz")), &f(9.0), bl(0.6), None, 0.0);
            }
        }
        Metrica::Disco => {
            texto(w, s, a.x, a.y, "Espacio", &fm("Medium", 10.0), bl(0.75), None, 0.0);
            let mut y = a.y + 28.0;
            for mo in &sis.montajes {
                if y + 44.0 > a.b() {
                    break;
                }
                let usado = 1.0 - mo.libre as f64 / mo.total.max(1) as f64;
                texto(w, s, a.x, y, &format!("<b>{}</b>  <span alpha='55%'>{}</span>", esc(&mo.punto), esc(&mo.disp)), &f(9.5), bl(0.9), None, 0.0);
                texto(w, s, a.r(), y, &tn(&format!("{} libres de {}", tam(mo.libre as f64), tam(mo.total as f64))), &f(9.0), bl(0.6), None, 1.0);
                barra(s, R::n(a.x, y + 22.0, a.w, 9.0), &[(usado, if usado > 0.9 { ROJO } else { col }, 0.85)]);
                y += 48.0;
            }
        }
        Metrica::Red => {
            texto(w, s, a.x, a.y, "Interfaces", &fm("Medium", 10.0), bl(0.75), None, 0.0);
            let mut y = a.y + 28.0;
            for i in &sis.redes {
                if y + 44.0 > a.b() {
                    break;
                }
                let tipo = if i.wifi {
                    "Wi-Fi"
                } else if i.nombre.starts_with("tailscale") || i.nombre.starts_with("wg") || i.nombre.starts_with("tun") {
                    "VPN"
                } else if i.nombre.starts_with("en") || i.nombre.starts_with("eth") {
                    "Ethernet"
                } else {
                    "Virtual"
                };
                let c = if i.activa { VERDE } else { (0.5, 0.5, 0.55) };
                caja(s, R::n(a.x, y + 5.0, 8.0, 8.0), 4.0, rgba(c, 1.0), None);
                texto(w, s, a.x + 16.0, y, &format!("<b>{}</b>  <span alpha='55%'>{tipo}</span>", esc(&i.nombre)), &f(9.5), bl(0.9), None, 0.0);
                texto(w, s, a.r(), y, &tn(&format!("↓ {}   ↑ {}", vel(i.rx), vel(i.tx))), &f(9.0), bl(0.65), None, 1.0);
                texto(w, s, a.x + 16.0, y + 18.0, &tn(&format!("{} recibidos · {} enviados", tam(i.rx_total as f64), tam(i.tx_total as f64))), &f(8.5), bl(0.45), None, 0.0);
                y += 46.0;
            }
        }
        Metrica::Energia => {
            texto(w, s, a.x, a.y, "Perfil de energía", &fm("Medium", 10.0), bl(0.75), None, 0.0);
            let n = PERFILES.len() as f64;
            let gap = 8.0;
            let pw = (a.w - gap * (n - 1.0)) / n;
            for (i, (id, nombre, ico)) in PERFILES.iter().enumerate() {
                let r = R::n(a.x + i as f64 * (pw + gap), a.y + 26.0, pw, 70.0);
                let act = st.perfil == *id;
                let z = Zona::Perfil(i);
                caja(s, r, 14.0, if act { rgba(col, 0.20) } else { bl(if sobre(st, &z) { 0.08 } else { 0.04 }) }, Some(if act { rgba(col, 0.6) } else { bl(0.07) }));
                simbolo(w, s, ico, r.cx() - 11.0, r.y + 12.0, 22.0, if act { rgba(col, 1.0) } else { bl(0.75) });
                texto(w, s, r.cx(), r.y + 42.0, nombre, &f(9.5), bl(if act { 1.0 } else { 0.7 }), None, 0.5);
                zona(st, z, r);
            }
            if let Some(b) = &sis.bat {
                let y = a.y + 116.0;
                texto(w, s, a.x, y, "Carga", &fm("Medium", 10.0), bl(0.75), None, 0.0);
                let c = if b.pct < 20.0 { ROJO } else if b.estado == "Charging" { VERDE } else { col };
                barra(s, R::n(a.x, y + 26.0, a.w, 16.0), &[(b.pct / 100.0, c, 0.9)]);
                if b.wh_diseno > 0.0 {
                    texto(w, s, a.x, y + 58.0, "Salud de la batería", &fm("Medium", 10.0), bl(0.75), None, 0.0);
                    let salud = b.wh_llena / b.wh_diseno;
                    barra(s, R::n(a.x, y + 84.0, a.w, 10.0), &[(salud, if salud < 0.6 { ROJO } else { VERDE }, 0.8)]);
                    texto(w, s, a.x, y + 100.0, &tn(&format!("Conserva el {} de su capacidad original ({} de {} Wh)", pct(salud * 100.0), dec(b.wh_llena, 0), dec(b.wh_diseno, 0))), &f(9.0), bl(0.55), Some(a.w), 0.0);
                }
            }
        }
    }
}

fn rendimiento(w: &Lienzo, st: &Estado, s: &gtk::Snapshot, c: R) {
    st.lista.set(R::default());
    st.lista2.set(R::default());
    st.scroll_max.set(0.0);
    let m = st.metrica;
    let (tw, _) = texto(w, s, c.x + 24.0, c.y + 16.0, titulo(m), &fm("Light", 22.0), bl(0.97), None, 0.0);
    texto(w, s, c.x + 24.0 + tw + 14.0, c.y + 26.0, &esc(&dispositivo(st, m)), &f(10.0), bl(0.5), Some(c.w - tw - 420.0), 0.0);
    chips(w, st, s, c.r() - 20.0, c.y + 34.0, &RANGOS, st.rango, Zona::Rango);
    let alto_g = (c.h * 0.46).max(220.0);
    let g = R::n(c.x + 20.0, c.y + 66.0, c.w - 40.0, alto_g);
    grafica_grande(w, st, s, g, m);
    let y0 = g.b() + 20.0;
    let ancho_b = (c.w - 40.0) * 0.56;
    let area_b = R::n(c.x + 20.0, y0, ancho_b, c.b() - y0 - 16.0);
    baldosas(w, s, area_b, &estadisticas(st, m));
    let area_e = R::n(area_b.r() + 24.0, y0, c.r() - 20.0 - (area_b.r() + 24.0), c.b() - y0 - 16.0);
    extra(w, st, s, area_e, m);
}

// ── Historial ────────────────────────────────────────────────────────────────

fn historial(w: &Lienzo, st: &Estado, s: &gtk::Snapshot, c: R) {
    let q = st.buscar.trim().to_lowercase();
    let izq = R::n(c.x + 20.0, c.y + 16.0, c.w * 0.58 - 20.0, c.h - 32.0);
    let der = R::n(izq.r() + 22.0, c.y + 16.0, c.r() - 20.0 - (izq.r() + 22.0), c.h - 32.0);

    // Uso por aplicación
    texto(w, s, izq.x, izq.y, "Uso de aplicaciones", &fm("Light", 19.0), bl(0.97), None, 0.0);
    chips(w, st, s, izq.r(), izq.y + 16.0, &["Hoy", "Ayer", "7 días", "30 días"], st.rango_hist, Zona::RangoHist);
    let usos: Vec<(String, historial_uso::Uso)> = st.hist.uso(st.rango_hist).into_iter().filter(|(n, _)| q.is_empty() || n.to_lowercase().contains(&q)).collect();
    let hy = izq.y + 50.0;
    let c_act = R::n(izq.r() - 100.0, hy, 100.0, 30.0);
    let c_mem = R::n(c_act.x - 110.0, hy, 110.0, 30.0);
    let c_cpu = R::n(c_mem.x - 120.0, hy, 120.0, 30.0);
    texto_c(w, s, izq.x + 8.0, hy + 15.0, "Aplicación", &f(9.0), bl(0.55), None, 0.0);
    texto_c(w, s, c_cpu.r() - 8.0, hy + 15.0, "Tiempo de CPU ▾", &f(9.0), bl(0.55), None, 1.0);
    texto_c(w, s, c_mem.r() - 8.0, hy + 15.0, "Memoria máx.", &f(9.0), bl(0.55), None, 1.0);
    texto_c(w, s, c_act.r() - 8.0, hy + 15.0, "Activa", &f(9.0), bl(0.55), None, 1.0);
    s.append_color(&bl(0.08), &rect(R::n(izq.x, hy + 32.0, izq.w, 1.0)));
    let lr = R::n(izq.x - 4.0, hy + 36.0, izq.w + 8.0, izq.b() - hy - 36.0);
    st.lista.set(lr);
    let fila_h = 48.0;
    let total = usos.len() as f64 * fila_h + 8.0;
    let max = (total - lr.h).max(0.0);
    st.scroll_max.set(max);
    let off = suavizar(st, &st.scroll, &st.scroll_obj, max);
    let cpu_max = usos.iter().map(|u| u.1.cpu_s).fold(0.0, f64::max).max(1e-9);
    if usos.is_empty() {
        let txt = if q.is_empty() { "Todavía no hay datos de este periodo. Pulso los irá guardando mientras esté en marcha." } else { "Nada coincide con la búsqueda" };
        texto(w, s, lr.cx(), lr.y + 40.0, txt, &f(10.5), bl(0.5), Some(lr.w - 40.0), 0.5);
    }
    s.push_clip(&rect(lr));
    for (i, (nombre, u)) in usos.iter().enumerate() {
        let y = lr.y + i as f64 * fila_h - off;
        if y + fila_h < lr.y || y > lr.b() {
            continue;
        }
        let r = R::n(lr.x, y, lr.w, fila_h);
        if i % 2 == 1 {
            caja(s, r.dentro(2.0), 10.0, bl(0.025), None);
        }
        icono_app(w, s, &u.icono, if u.app { "application-x-executable" } else { "system-run" }, nombre, R::n(r.x + 12.0, r.cy() - 13.0, 26.0, 26.0));
        let nx = r.x + 50.0;
        let ancho = c_cpu.x - nx - 16.0;
        texto(w, s, nx, r.y + 8.0, &format!("{}{}", esc(nombre), if u.app { "" } else { "  <span alpha='40%'>segundo plano</span>" }), &f(10.2), bl(0.94), Some(ancho), 0.0);
        barra(s, R::n(nx, r.y + 31.0, ancho, 5.0), &[(u.cpu_s / cpu_max, color(Metrica::Cpu), 0.85)]);
        texto_c(w, s, c_cpu.r() - 8.0, r.cy(), &tn(&tiempo_cpu(u.cpu_s)), &f(10.0), bl(0.92), None, 1.0);
        texto_c(w, s, c_mem.r() - 8.0, r.cy(), &tn(&tam(u.mem_max as f64)), &f(10.0), bl(0.82), None, 1.0);
        texto_c(w, s, c_act.r() - 8.0, r.cy(), &tn(&dur(u.activa_s)), &f(10.0), bl(0.72), None, 1.0);
    }
    s.pop();
    barra_scroll(s, lr, off, max, total);

    // Últimas 24 horas
    texto(w, s, der.x, der.y, "Últimas 24 horas", &fm("Light", 19.0), bl(0.97), None, 0.0);
    let g = R::n(der.x, der.y + 42.0, der.w, 180.0);
    caja(s, g, 14.0, bl(0.035), Some(bl(0.07)));
    let p = R::n(g.x + 12.0, g.y + 30.0, g.w - 24.0, g.h - 52.0);
    let t1 = datos::ahora();
    let t0 = t1 - 86400.0;
    for k in 0..=2 {
        s.append_color(&bl(0.05), &rect(R::n(p.x, (p.b() - p.h * k as f64 / 2.0).round(), p.w, 1.0)));
    }
    let mut lx = g.x + 14.0;
    for (idx, m, nombre) in [(datos::CPU, Metrica::Cpu, "CPU"), (datos::MEM, Metrica::Mem, "Memoria"), (datos::GPU, Metrica::Gpu, "GPU")] {
        let se = Serie { pts: puntos(st, idx, t0, true), color: color(m), nombre, relleno: idx == datos::CPU, escala: 1.0, fmt: fmt_pct };
        trazar(s, p, &se, t0, t1, 100.0, 1.5, 200.0);
        caja(s, R::n(lx, g.y + 13.0, 8.0, 8.0), 4.0, rgba(color(m), 1.0), None);
        let (tw, _) = texto(w, s, lx + 13.0, g.y + 8.0, nombre, &f(8.8), bl(0.6), None, 0.0);
        lx += tw + 30.0;
    }
    for k in 0..=4 {
        let t = t0 + 86400.0 * k as f64 / 4.0;
        let x = p.x + p.w * k as f64 / 4.0;
        texto(w, s, x, p.b() + 5.0, &tn(&if k == 4 { "ahora".to_string() } else { hora(t, "%H:%M") }), &f(8.0), bl(0.4), None, if k == 0 { 0.0 } else if k == 4 { 1.0 } else { 0.5 });
    }

    // Actividad
    let ay = g.b() + 22.0;
    texto(w, s, der.x, ay, "Actividad", &fm("Light", 19.0), bl(0.97), None, 0.0);
    let eventos: Vec<&historial_uso::Evento> = st.hist.eventos.iter().rev().filter(|e| q.is_empty() || e.nombre.to_lowercase().contains(&q)).collect();
    let l2 = R::n(der.x - 4.0, ay + 40.0, der.w + 8.0, der.b() - ay - 40.0);
    st.lista2.set(l2);
    let eh = 42.0;
    let total2 = eventos.len() as f64 * eh + 8.0;
    let max2 = (total2 - l2.h).max(0.0);
    st.scroll2_max.set(max2);
    let off2 = suavizar(st, &st.scroll2, &st.scroll2_obj, max2);
    if eventos.is_empty() {
        texto(w, s, l2.x + 8.0, l2.y + 10.0, "Aquí aparecerán las apps que abras, cierres o finalices.", &f(10.0), bl(0.5), Some(l2.w - 16.0), 0.0);
    }
    let hoy = historial_uso::fecha(t1);
    let ayer = historial_uso::fecha(t1 - 86400.0);
    s.push_clip(&rect(l2));
    for (i, e) in eventos.iter().enumerate() {
        let y = l2.y + i as f64 * eh - off2;
        if y + eh < l2.y || y > l2.b() {
            continue;
        }
        let r = R::n(l2.x, y, l2.w, eh);
        let d = historial_uso::fecha(e.t);
        let cuando = if d == hoy {
            hora(e.t, "%H:%M")
        } else if d == ayer {
            format!("ayer {}", hora(e.t, "%H:%M"))
        } else {
            hora(e.t, "%d %b %H:%M")
        };
        texto_c(w, s, r.x + 8.0, r.cy(), &tn(&esc(&cuando)), &f(9.0), bl(0.5), None, 0.0);
        let (c, verbo) = match e.tipo {
            'a' => (VERDE, "se abrió"),
            'f' => (ROJO, "finalizada desde Pulso"),
            _ => ((0.6, 0.6, 0.66), "se cerró"),
        };
        let x0 = r.x + 104.0;
        s.append_color(&bl(0.08), &rect(R::n(x0 + 3.5, r.y, 1.0, r.h)));
        caja(s, R::n(x0, r.cy() - 4.0, 8.0, 8.0), 4.0, rgba(c, 1.0), None);
        icono_app(w, s, &e.icono, "application-x-executable", &e.nombre, R::n(x0 + 20.0, r.cy() - 11.0, 22.0, 22.0));
        texto_c(w, s, x0 + 52.0, r.cy(), &format!("<b>{}</b>  <span alpha='60%'>{verbo}</span>", esc(&e.nombre)), &f(9.8), bl(0.9), Some(r.r() - x0 - 60.0), 0.0);
    }
    s.pop();
    barra_scroll(s, l2, off2, max2, total2);
}

use crate::historial as historial_uso;

// ── Pie ──────────────────────────────────────────────────────────────────────

fn pie(w: &Lienzo, st: &Estado, s: &gtk::Snapshot, r: R) {
    let botones = [
        (AccSes::Bloquear, "Bloquear", "system-lock-screen-symbolic"),
        (AccSes::Salir, "Cerrar sesión", "system-log-out-symbolic"),
        (AccSes::Suspender, "Suspender", "weather-clear-night-symbolic"),
        (AccSes::Reiniciar, "Reiniciar", "system-reboot-symbolic"),
        (AccSes::Apagar, "Apagar", "system-shutdown-symbolic"),
    ];
    let mut x = r.x;
    for (a, nombre, ico) in botones {
        let confirmando = st.confirmar.map(|c| c.0) == Some(a);
        let etiqueta = if confirmando { format!("¿{nombre}? Pulsa otra vez") } else { nombre.to_string() };
        let (tw, _) = medir(w, &etiqueta, &f(9.8));
        let br = R::n(x, r.cy() - 19.0, tw + 52.0, 38.0);
        let z = Zona::Sesion(a);
        let hov = sobre(st, &z);
        let peligro = matches!(a, AccSes::Apagar | AccSes::Reiniciar);
        let (fondo, borde) = if confirmando {
            (rgba(ROJO, 0.6), rgba(ROJO, 0.95))
        } else if hov && peligro {
            (rgba(ROJO, 0.28), rgba(ROJO, 0.6))
        } else if hov {
            (bl(0.13), bl(0.18))
        } else {
            (bl(0.055), bl(0.09))
        };
        caja(s, br, 19.0, fondo, Some(borde));
        simbolo(w, s, ico, br.x + 16.0, br.cy() - 8.0, 16.0, bl(0.88));
        texto_c(w, s, br.x + 40.0, br.cy(), &etiqueta, &f(9.8), bl(0.92), None, 0.0);
        zona(st, z, br);
        x = br.r() + 8.0;
    }
    let pista = "Esc cierra · escribe para buscar · Supr finaliza · Ctrl+1/2/3 pestañas";
    let (pw, _) = medir(w, pista, &f(9.0));
    if r.r() - x > pw + 40.0 {
        texto_c(w, s, r.r(), r.cy(), pista, &f(9.0), bl(0.36), None, 1.0);
    }
}

fn aviso(w: &Lienzo, st: &Estado, s: &gtk::Snapshot, panel: R, y: f64) {
    let Some((txt, t, error)) = &st.aviso else { return };
    let e = t.elapsed().as_secs_f64();
    if e > 3.5 {
        return;
    }
    let a = if e < 0.2 { e / 0.2 } else if e > 3.0 { (3.5 - e) / 0.5 } else { 1.0 };
    let (tw, th) = medir(w, &esc(txt), &f(10.5));
    let r = R::n(panel.cx() - (tw + 48.0) / 2.0, y - th - 26.0 + (1.0 - a) * 10.0, tw + 48.0, th + 20.0);
    s.push_opacity(a);
    s.append_outset_shadow(&rr(r, r.h / 2.0), &gdk::RGBA::new(0.0, 0.0, 0.0, 0.45), 0.0, 8.0, 0.0, 24.0);
    caja(s, r, r.h / 2.0, if *error { rgba((0.45, 0.10, 0.12), 0.95) } else { gdk::RGBA::new(0.14, 0.12, 0.22, 0.96) }, Some(if *error { rgba(ROJO, 0.8) } else { bl(0.18) }));
    texto_c(w, s, r.cx(), r.cy(), &esc(txt), &f(10.5), bl(0.97), None, 0.5);
    s.pop();
}

// ── Composición ──────────────────────────────────────────────────────────────

pub fn dibujar(w: &Lienzo, st: &Estado, s: &gtk::Snapshot) {
    st.zonas.borrow_mut().clear();
    st.anim.set(false);
    let (ancho, alto_) = (w.width() as f64, w.height() as f64);
    let pantalla = R::n(0.0, 0.0, ancho, alto_);
    if let Some(fo) = &st.fondo {
        s.append_scaled_texture(&fo.suave, gsk::ScalingFilter::Linear, &rect(pantalla));
        s.append_color(&gdk::RGBA::new(0.02, 0.015, 0.05, 0.50), &rect(pantalla));
    } else {
        s.append_color(&gdk::RGBA::new(0.03, 0.025, 0.07, 0.80), &rect(pantalla));
    }
    let t = (st.aparicion.elapsed().as_secs_f64() / 0.28).min(1.0);
    let e = 1.0 - (1.0 - t).powi(3);
    let pw = (ancho - 64.0).min(1760.0);
    let ph = (alto_ - 56.0).min(1010.0);
    let panel = R::n(((ancho - pw) / 2.0).round(), ((alto_ - ph) / 2.0).round(), pw, ph);
    s.save();
    if e < 1.0 {
        let k = 0.965 + 0.035 * e;
        s.translate(&pt(panel.cx(), panel.cy()));
        s.scale(k as f32, k as f32);
        s.translate(&pt(-panel.cx(), -panel.cy()));
    }
    s.push_opacity(e);
    zona(st, Zona::Panel, panel);
    vidrio(s, st, panel, 26.0, pantalla);

    let pad = 22.0;
    let cab = R::n(panel.x + pad, panel.y + 16.0, panel.w - 2.0 * pad, 52.0);
    let pie_r = R::n(panel.x + pad, panel.b() - 16.0 - 44.0, panel.w - 2.0 * pad, 44.0);
    let lat = R::n(panel.x + pad, cab.b() + 16.0, 300.0, pie_r.y - 16.0 - (cab.b() + 16.0));
    let cuerpo = R::n(lat.r() + 16.0, lat.y, panel.r() - pad - (lat.r() + 16.0), lat.h);

    cabecera(w, st, s, cab);
    lateral(w, st, s, lat);
    caja(s, cuerpo, 18.0, bl(0.035), Some(bl(0.075)));
    match st.tab {
        Tab::Procesos => procesos(w, st, s, cuerpo),
        Tab::Rendimiento => rendimiento(w, st, s, cuerpo),
        Tab::Historial => historial(w, st, s, cuerpo),
    }
    pie(w, st, s, pie_r);
    aviso(w, st, s, panel, pie_r.y - 8.0);
    s.pop();
    s.restore();
}
