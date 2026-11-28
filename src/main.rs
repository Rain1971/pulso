//! «Pulso»: monitor del sistema de cristal para Hyprland, al estilo Ctrl+Alt+Supr.
//! Se queda residente (`pulso --fondo`) tomando muestras para el historial; al llamarlo
//! de nuevo (`pulso`) muestra u oculta el panel sobre la pantalla enfocada.
mod apps;
mod datos;
mod dibujo;
mod fondo;
mod historial;

use datos::{Grupo, Muestra, Muestreador, Seccion};
use gtk::prelude::*;
use gtk::subclass::prelude::*;
use gtk::{gdk, gio, glib};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use historial::Historial;
use std::cell::{Cell, OnceCell, RefCell};
use std::collections::{HashMap, HashSet, VecDeque};
use std::process::Command;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct R {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}
impl R {
    pub fn n(x: f64, y: f64, w: f64, h: f64) -> R {
        R { x, y, w, h }
    }
    pub fn r(&self) -> f64 {
        self.x + self.w
    }
    pub fn b(&self) -> f64 {
        self.y + self.h
    }
    pub fn cy(&self) -> f64 {
        self.y + self.h / 2.0
    }
    pub fn cx(&self) -> f64 {
        self.x + self.w / 2.0
    }
    pub fn contiene(&self, x: f64, y: f64) -> bool {
        x >= self.x && x < self.r() && y >= self.y && y < self.b()
    }
    pub fn dentro(&self, d: f64) -> R {
        R::n(self.x + d, self.y + d, (self.w - 2.0 * d).max(0.0), (self.h - 2.0 * d).max(0.0))
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    Procesos,
    Rendimiento,
    Historial,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Metrica {
    Cpu,
    Mem,
    Gpu,
    Disco,
    Red,
    Energia,
}
pub const METRICAS: [Metrica; 6] = [Metrica::Cpu, Metrica::Mem, Metrica::Gpu, Metrica::Disco, Metrica::Red, Metrica::Energia];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Col {
    Nombre,
    Cpu,
    Mem,
    Disco,
    Pid,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AccSes {
    Bloquear,
    Salir,
    Suspender,
    Reiniciar,
    Apagar,
}
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Fila {
    G(String),
    P(i32),
}
#[derive(Clone, PartialEq, Debug)]
pub enum Zona {
    Tab(Tab),
    Limpiar,
    Cerrar,
    Tarjeta(Metrica),
    Col(Col),
    Seccion(Seccion),
    Fila(Fila),
    Expandir(String),
    Finalizar(Fila),
    Rango(usize),
    RangoHist(usize),
    Sesion(AccSes),
    Perfil(usize),
    Grafica,
    Panel,
}

pub const PERFILES: [(&str, &str, &str); 3] = [
    ("power-saver", "Ahorro", "power-profile-power-saver-symbolic"),
    ("balanced", "Equilibrado", "power-profile-balanced-symbolic"),
    ("performance", "Rendimiento", "power-profile-performance-symbolic"),
];

pub struct Estado {
    pub app: gtk::Application,
    pub m: Muestreador,
    pub vivo: VecDeque<Muestra>,
    pub hist: Historial,
    pub visible: Arc<AtomicBool>,
    win: Option<gtk::ApplicationWindow>,
    lienzo: Option<Lienzo>,
    pub fondo: Option<fondo::Fondo>,
    pub tab: Tab,
    pub metrica: Metrica,
    pub rango: usize,
    pub rango_hist: usize,
    pub buscar: String,
    pub orden: Col,
    pub desc: bool,
    pub expandidos: HashSet<String>,
    pub plegadas: HashSet<Seccion>,
    pub scroll: Cell<f64>,
    pub scroll_obj: Cell<f64>,
    pub scroll_max: Cell<f64>,
    pub scroll2: Cell<f64>,
    pub scroll2_obj: Cell<f64>,
    pub scroll2_max: Cell<f64>,
    pub lista: Cell<R>,
    pub lista2: Cell<R>,
    pub sel: Option<Fila>,
    pub filas: RefCell<Vec<Fila>>,
    pub zonas: RefCell<Vec<(Zona, R)>>,
    pub hover: Option<Zona>,
    pub ptr: Option<(f64, f64)>,
    pub aparicion: Instant,
    pub tab_x: Cell<f64>,
    pub anim: Cell<bool>,
    pub finalizando: HashMap<String, Instant>,
    pub confirmar: Option<(AccSes, Instant)>,
    pub aviso: Option<(String, Instant, bool)>,
    pub perfil: String,
    pub bat_hist: Vec<(f64, f64)>,
    ultimo_t: f64,
}

impl Estado {
    fn tick(&mut self) {
        let m = self.m.muestrear(true);
        let dt = if self.ultimo_t > 0.0 { (m.t - self.ultimo_t).clamp(0.0, 10.0) } else { 0.0 };
        self.ultimo_t = m.t;
        self.hist.registrar(&m, &self.m.grupos, dt);
        self.vivo.push_back(m);
        while self.vivo.len() > 1500 {
            self.vivo.pop_front();
        }
        self.finalizando.retain(|_, t| t.elapsed().as_secs_f64() < 20.0);
        if self.confirmar.is_some_and(|c| c.1.elapsed().as_secs_f64() > 4.0) {
            self.confirmar = None;
        }
    }
    pub fn redibujar(&self) {
        if let Some(l) = &self.lienzo {
            l.queue_draw();
        }
    }
    pub fn avisar(&mut self, txt: impl Into<String>, error: bool) {
        self.aviso = Some((txt.into(), Instant::now(), error));
    }
    pub fn grupo(&self, clave: &str) -> Option<&Grupo> {
        self.m.grupos.iter().find(|g| g.clave == clave)
    }
}

// ── Widget de dibujo ─────────────────────────────────────────────────────────

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct Lienzo {
        pub est: OnceCell<Rc<RefCell<Estado>>>,
        pub iconos: RefCell<HashMap<String, Option<gdk::Paintable>>>,
        pub simbolos: RefCell<HashMap<String, Option<gtk::IconPaintable>>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Lienzo {
        const NAME: &'static str = "PulsoLienzo";
        type Type = super::Lienzo;
        type ParentType = gtk::Widget;
    }
    impl ObjectImpl for Lienzo {}
    impl WidgetImpl for Lienzo {
        fn snapshot(&self, s: &gtk::Snapshot) {
            if let Some(e) = self.est.get() {
                if let Ok(st) = e.try_borrow() {
                    dibujo::dibujar(&self.obj(), &st, s);
                }
            }
        }
    }
}
glib::wrapper! {
    pub struct Lienzo(ObjectSubclass<imp::Lienzo>) @extends gtk::Widget, @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Lienzo {
    /// Icono a color (de tema o ruta absoluta), con caché
    pub fn icono(&self, nombre: &str, tam: i32) -> Option<gdk::Paintable> {
        if nombre.is_empty() {
            return None;
        }
        let clave = format!("{nombre}@{tam}");
        if let Some(p) = self.imp().iconos.borrow().get(&clave) {
            return p.clone();
        }
        let p: Option<gdk::Paintable> = if nombre.starts_with('/') {
            gdk::Texture::from_filename(nombre).ok().map(|t| t.upcast())
        } else {
            let tema = gtk::IconTheme::for_display(&self.display());
            let n = nombre.trim_end_matches(".png").trim_end_matches(".svg");
            tema.has_icon(n).then(|| tema.lookup_icon(n, &[], tam, self.scale_factor(), gtk::TextDirection::None, gtk::IconLookupFlags::empty()).upcast())
        };
        self.imp().iconos.borrow_mut().insert(clave, p.clone());
        p
    }
    /// Icono simbólico (se colorea al dibujar)
    pub fn simbolo(&self, nombre: &str, tam: i32) -> Option<gtk::IconPaintable> {
        let clave = format!("{nombre}@{tam}");
        if let Some(p) = self.imp().simbolos.borrow().get(&clave) {
            return p.clone();
        }
        let tema = gtk::IconTheme::for_display(&self.display());
        let p = tema.has_icon(nombre).then(|| tema.lookup_icon(nombre, &[], tam, self.scale_factor(), gtk::TextDirection::None, gtk::IconLookupFlags::FORCE_SYMBOLIC));
        self.imp().simbolos.borrow_mut().insert(clave, p.clone());
        p
    }
}

// ── Acciones ─────────────────────────────────────────────────────────────────

fn finalizar(st: &mut Estado, fila: &Fila, forzar: bool) {
    let (nombre, raiz, todos, protegido, clave) = match fila {
        Fila::G(k) => {
            let Some(g) = st.grupo(k) else { return };
            (g.nombre.clone(), st.m.raices(g), g.pids.clone(), g.protegido, k.clone())
        }
        Fila::P(pid) => {
            let Some(p) = st.m.procs.iter().find(|p| p.pid == *pid) else { return };
            let prot = p.pid <= 1 || p.pid == st.m.mi_pid || p.uid != st.m.yo || datos::PROTEGIDOS.contains(&p.nombre.as_str());
            (format!("{} ({})", p.nombre, p.pid), vec![p.pid], vec![p.pid], prot, format!("p:{pid}"))
        }
    };
    if protegido {
        st.avisar(format!("«{nombre}» es parte del sistema o de la sesión: no se finaliza desde aquí"), true);
        return;
    }
    let fuerte = forzar || st.finalizando.get(&clave).is_some_and(|t| t.elapsed().as_secs_f64() > 2.5);
    let (sig, lista) = if fuerte { (libc::SIGKILL, todos) } else { (libc::SIGTERM, raiz) };
    let mut fallos = 0;
    for pid in &lista {
        if unsafe { libc::kill(*pid, sig) } != 0 {
            fallos += 1;
        }
    }
    st.hist.finalizadas.insert(nombre.clone());
    st.finalizando.insert(clave, Instant::now());
    if fallos == lista.len() && !lista.is_empty() {
        st.avisar(format!("No se pudo finalizar «{nombre}»"), true);
    } else if fuerte {
        st.avisar(format!("Cierre forzado de «{nombre}»"), false);
    } else {
        st.avisar(format!("Finalizando «{nombre}»…"), false);
    }
}

fn lanzar(cmd: &str) {
    let _ = Command::new("sh").arg("-c").arg(cmd).spawn();
}

fn sesion(est: &Rc<RefCell<Estado>>, a: AccSes) {
    {
        let mut st = est.borrow_mut();
        let pide = matches!(a, AccSes::Salir | AccSes::Reiniciar | AccSes::Apagar);
        if pide && st.confirmar.map(|c| c.0) != Some(a) {
            st.confirmar = Some((a, Instant::now()));
            st.redibujar();
            return;
        }
        st.confirmar = None;
    }
    ocultar(est);
    let cmd = match a {
        AccSes::Bloquear => "~/.config/hypr/scripts/bloquear.sh",
        AccSes::Salir => "hyprctl dispatch exit",
        AccSes::Suspender => "systemctl suspend",
        AccSes::Reiniciar => "systemctl reboot",
        AccSes::Apagar => "systemctl poweroff",
    };
    glib::timeout_add_local_once(Duration::from_millis(200), move || lanzar(cmd));
}

fn perfil_actual() -> String {
    Command::new("powerprofilesctl").arg("get").output().ok().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default()
}

fn poner_perfil(est: &Rc<RefCell<Estado>>, i: usize) {
    let (id, nombre, _) = PERFILES[i];
    let ok = Command::new("powerprofilesctl").args(["set", id]).status().map(|s| s.success()).unwrap_or(false);
    let mut st = est.borrow_mut();
    if ok {
        st.perfil = id.to_string();
        st.avisar(format!("Perfil de energía: {nombre}"), false);
    } else {
        st.avisar("No se pudo cambiar el perfil de energía", true);
    }
    st.redibujar();
}

fn zona_en(st: &Estado, x: f64, y: f64) -> Option<Zona> {
    st.zonas.borrow().iter().rev().find(|(_, r)| r.contiene(x, y)).map(|(z, _)| z.clone())
}

fn cambiar_tab(st: &mut Estado, t: Tab) {
    if st.tab != t {
        st.tab = t;
        st.scroll.set(0.0);
        st.scroll_obj.set(0.0);
        st.scroll2.set(0.0);
        st.scroll2_obj.set(0.0);
    }
}

fn clic(est: &Rc<RefCell<Estado>>, n: i32, x: f64, y: f64) {
    let z = zona_en(&est.borrow(), x, y);
    let Some(z) = z else {
        ocultar(est);
        return;
    };
    match z {
        Zona::Sesion(a) => return sesion(est, a),
        Zona::Perfil(i) => return poner_perfil(est, i),
        Zona::Cerrar => return ocultar(est),
        _ => {}
    }
    let mut st = est.borrow_mut();
    match z {
        Zona::Tab(t) => cambiar_tab(&mut st, t),
        Zona::Limpiar => st.buscar.clear(),
        Zona::Tarjeta(m) => {
            st.metrica = m;
            cambiar_tab(&mut st, Tab::Rendimiento);
        }
        Zona::Col(c) => {
            if st.orden == c {
                st.desc = !st.desc;
            } else {
                st.orden = c;
                st.desc = c != Col::Nombre;
            }
        }
        Zona::Seccion(s) => {
            if !st.plegadas.remove(&s) {
                st.plegadas.insert(s);
            }
        }
        Zona::Fila(f) => {
            if n == 2 {
                if let Fila::G(k) = &f {
                    if !st.expandidos.remove(k) {
                        st.expandidos.insert(k.clone());
                    }
                }
            }
            st.sel = Some(f);
        }
        Zona::Expandir(k) => {
            if !st.expandidos.remove(&k) {
                st.expandidos.insert(k);
            }
        }
        Zona::Finalizar(f) => {
            st.sel = Some(f.clone());
            finalizar(&mut st, &f, false);
        }
        Zona::Rango(i) => st.rango = i,
        Zona::RangoHist(i) => {
            st.rango_hist = i;
            st.scroll.set(0.0);
            st.scroll_obj.set(0.0);
        }
        _ => {}
    }
    st.redibujar();
}

fn tecla(est: &Rc<RefCell<Estado>>, k: gdk::Key, mods: gdk::ModifierType) -> bool {
    let ctrl = mods.contains(gdk::ModifierType::CONTROL_MASK);
    let mayus = mods.contains(gdk::ModifierType::SHIFT_MASK);
    if k == gdk::Key::Escape {
        let ocultar_ya = {
            let mut st = est.borrow_mut();
            if st.confirmar.is_some() {
                st.confirmar = None;
                false
            } else if !st.buscar.is_empty() {
                st.buscar.clear();
                false
            } else {
                true
            }
        };
        if ocultar_ya {
            ocultar(est);
        } else {
            est.borrow().redibujar();
        }
        return true;
    }
    let mut st = est.borrow_mut();
    let mut hecho = true;
    match k {
        gdk::Key::BackSpace => {
            if ctrl {
                st.buscar.clear();
            } else {
                st.buscar.pop();
            }
        }
        gdk::Key::_1 | gdk::Key::_2 | gdk::Key::_3 if ctrl => {
            let t = match k {
                gdk::Key::_1 => Tab::Procesos,
                gdk::Key::_2 => Tab::Rendimiento,
                _ => Tab::Historial,
            };
            cambiar_tab(&mut st, t);
        }
        gdk::Key::Tab | gdk::Key::ISO_Left_Tab if ctrl => {
            let orden = [Tab::Procesos, Tab::Rendimiento, Tab::Historial];
            let i = orden.iter().position(|t| *t == st.tab).unwrap_or(0);
            let j = if mayus { (i + 2) % 3 } else { (i + 1) % 3 };
            cambiar_tab(&mut st, orden[j]);
        }
        gdk::Key::Up | gdk::Key::Down | gdk::Key::Page_Up | gdk::Key::Page_Down | gdk::Key::Home | gdk::Key::End => {
            if st.tab == Tab::Procesos {
                let filas = st.filas.borrow().clone();
                if !filas.is_empty() {
                    let i = st.sel.as_ref().and_then(|s| filas.iter().position(|f| f == s));
                    let n = filas.len() as i64;
                    let j = match (k, i) {
                        (gdk::Key::Home, _) => 0,
                        (gdk::Key::End, _) => n - 1,
                        (_, None) => 0,
                        (gdk::Key::Up, Some(i)) => i as i64 - 1,
                        (gdk::Key::Down, Some(i)) => i as i64 + 1,
                        (gdk::Key::Page_Up, Some(i)) => i as i64 - 10,
                        (_, Some(i)) => i as i64 + 10,
                    }
                    .clamp(0, n - 1) as usize;
                    st.sel = Some(filas[j].clone());
                    st.anim.set(true);
                    dibujo::seguir_seleccion(&st);
                }
            } else {
                let d = match k {
                    gdk::Key::Up => -60.0,
                    gdk::Key::Down => 60.0,
                    gdk::Key::Page_Up => -400.0,
                    _ => 400.0,
                };
                let o = (st.scroll_obj.get() + d).clamp(0.0, st.scroll_max.get());
                st.scroll_obj.set(o);
            }
        }
        gdk::Key::Right | gdk::Key::Left | gdk::Key::Return | gdk::Key::KP_Enter => {
            if let Some(Fila::G(c)) = st.sel.clone() {
                let abrir = match k {
                    gdk::Key::Right => true,
                    gdk::Key::Left => false,
                    _ => !st.expandidos.contains(&c),
                };
                if abrir {
                    st.expandidos.insert(c);
                } else {
                    st.expandidos.remove(&c);
                }
            } else {
                hecho = false;
            }
        }
        gdk::Key::Delete | gdk::Key::KP_Delete => {
            if let Some(f) = st.sel.clone() {
                finalizar(&mut st, &f, mayus);
            }
        }
        _ => hecho = false,
    }
    if hecho {
        st.redibujar();
    }
    hecho
}

fn escribir(est: &Rc<RefCell<Estado>>, txt: &str) {
    let mut st = est.borrow_mut();
    let limpio: String = txt.chars().filter(|c| !c.is_control()).collect();
    if limpio.is_empty() {
        return;
    }
    if st.buscar.is_empty() && limpio.trim().is_empty() {
        return;
    }
    st.buscar.push_str(&limpio);
    if st.tab == Tab::Rendimiento {
        cambiar_tab(&mut st, Tab::Procesos);
    }
    st.scroll_obj.set(0.0);
    st.redibujar();
}

// ── Mostrar y ocultar ────────────────────────────────────────────────────────

fn ocultar(est: &Rc<RefCell<Estado>>) {
    let win = {
        let mut st = est.borrow_mut();
        st.visible.store(false, Ordering::Relaxed);
        st.lienzo = None;
        st.fondo = None;
        st.hover = None;
        st.confirmar = None;
        st.win.take()
    };
    if let Some(w) = win {
        w.close();
    }
}

fn alternar(est: &Rc<RefCell<Estado>>) {
    if est.borrow().win.is_some() {
        ocultar(est);
    } else {
        mostrar(est);
    }
}

fn mostrar(est: &Rc<RefCell<Estado>>) {
    let mons = datos::hypr_json("j/monitors");
    let lista = mons.as_array().cloned().unwrap_or_default();
    let foco = lista.iter().find(|m| m["focused"].as_bool() == Some(true)).or(lista.first());
    let nombre = foco.and_then(|m| m["name"].as_str()).unwrap_or("").to_string();
    let fondo = fondo::capturar(&nombre);
    let app = est.borrow().app.clone();

    {
        let mut st = est.borrow_mut();
        st.fondo = fondo;
        st.visible.store(true, Ordering::Relaxed);
        st.aparicion = Instant::now();
        st.buscar.clear();
        st.sel = None;
        st.scroll.set(0.0);
        st.scroll_obj.set(0.0);
        st.scroll2.set(0.0);
        st.scroll2_obj.set(0.0);
        st.perfil = perfil_actual();
        st.m.escritorio = apps::Escritorio::cargar();
        let modelo = st.m.sis.bat.as_ref().map(|b| b.modelo.clone()).unwrap_or_default();
        st.bat_hist = if modelo.is_empty() { vec![] } else { datos::historial_upower(&modelo) };
        st.tick();
    }

    let win = gtk::ApplicationWindow::new(&app);
    win.init_layer_shell();
    win.set_layer(Layer::Overlay);
    win.set_namespace(Some("pulso"));
    if let Some(d) = gdk::Display::default() {
        if let Some(g) = d.monitors().iter::<gdk::Monitor>().filter_map(|m| m.ok()).find(|g| g.connector().is_some_and(|c| c == nombre.as_str())) {
            win.set_monitor(Some(&g));
        }
    }
    for e in [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right] {
        win.set_anchor(e, true);
    }
    win.set_exclusive_zone(-1);
    win.set_keyboard_mode(KeyboardMode::Exclusive);
    win.set_decorated(false);
    win.add_css_class("pulso");

    let v: Lienzo = glib::Object::new();
    v.set_hexpand(true);
    v.set_vexpand(true);
    v.set_focusable(true);
    let _ = v.imp().est.set(est.clone());
    win.set_child(Some(&v));

    let clicador = gtk::GestureClick::new();
    clicador.set_button(1);
    let e = est.clone();
    clicador.connect_pressed(move |_, n, x, y| clic(&e, n, x, y));
    v.add_controller(clicador);

    let mov = gtk::EventControllerMotion::new();
    let e = est.clone();
    let vv = v.clone();
    mov.connect_motion(move |_, x, y| {
        let mut st = e.borrow_mut();
        st.ptr = Some((x, y));
        let z = zona_en(&st, x, y);
        let mano = matches!(z, Some(ref z) if !matches!(z, Zona::Panel | Zona::Grafica));
        vv.set_cursor_from_name(Some(if mano { "pointer" } else { "default" }));
        if z != st.hover || matches!(z, Some(Zona::Grafica)) {
            st.hover = z;
            st.redibujar();
        }
    });
    let e = est.clone();
    mov.connect_leave(move |_| {
        let mut st = e.borrow_mut();
        st.ptr = None;
        st.hover = None;
        st.redibujar();
    });
    v.add_controller(mov);

    let rueda = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::VERTICAL);
    let e = est.clone();
    rueda.connect_scroll(move |c, _, dy| {
        let st = e.borrow();
        let paso = if c.unit() == gdk::ScrollUnit::Wheel { 64.0 } else { 1.0 };
        let (x, y) = st.ptr.unwrap_or((0.0, 0.0));
        if st.lista2.get().contiene(x, y) {
            let o = (st.scroll2_obj.get() + dy * paso).clamp(0.0, st.scroll2_max.get());
            st.scroll2_obj.set(o);
        } else {
            let o = (st.scroll_obj.get() + dy * paso).clamp(0.0, st.scroll_max.get());
            st.scroll_obj.set(o);
        }
        st.anim.set(true);
        st.redibujar();
        glib::Propagation::Stop
    });
    v.add_controller(rueda);

    let im = gtk::IMMulticontext::new();
    im.set_client_widget(Some(&v));
    let e = est.clone();
    im.connect_commit(move |_, t| escribir(&e, t));
    let teclado = gtk::EventControllerKey::new();
    teclado.set_im_context(Some(&im));
    let e = est.clone();
    teclado.connect_key_pressed(move |_, k, _, mods| if tecla(&e, k, mods) { glib::Propagation::Stop } else { glib::Propagation::Proceed });
    win.add_controller(teclado);

    let e = est.clone();
    v.add_tick_callback(move |w, _| {
        if let Ok(st) = e.try_borrow() {
            if st.anim.get() || st.aparicion.elapsed().as_secs_f64() < 0.4 || st.aviso.as_ref().is_some_and(|a| a.1.elapsed().as_secs_f64() < 3.6) {
                w.queue_draw();
            }
        }
        glib::ControlFlow::Continue
    });

    {
        let mut st = est.borrow_mut();
        st.win = Some(win.clone());
        st.lienzo = Some(v.clone());
    }
    win.present();
    v.grab_focus();
    im.focus_in();
    // Demo/pruebas: PULSO_DEMO=procesos|rendimiento|historial abre en esa pestaña
    if let Ok(d) = std::env::var("PULSO_DEMO") {
        let mut st = est.borrow_mut();
        match d.as_str() {
            "rendimiento" => st.tab = Tab::Rendimiento,
            "historial" => st.tab = Tab::Historial,
            "gpu" => {
                st.tab = Tab::Rendimiento;
                st.metrica = Metrica::Gpu;
            }
            "energia" => {
                st.tab = Tab::Rendimiento;
                st.metrica = Metrica::Energia;
            }
            "buscar" => st.buscar = "fire".into(),
            _ => {}
        }
    }
}

fn main() -> glib::ExitCode {
    let args: Vec<String> = std::env::args().collect();
    let en_fondo = args.iter().any(|a| a == "--fondo");
    if args.iter().any(|a| a == "--salir") {
        let app = gtk::Application::builder().application_id("es.rsalas.pulso").build();
        let _ = app.register(None::<&gio::Cancellable>);
        if app.is_remote() {
            app.activate_action("salir", None);
        }
        return glib::ExitCode::SUCCESS;
    }

    let app = gtk::Application::builder().application_id("es.rsalas.pulso").build();
    let estado: Rc<RefCell<Option<Rc<RefCell<Estado>>>>> = Rc::new(RefCell::new(None));
    let primera = Rc::new(Cell::new(true));

    let est_c = estado.clone();
    app.connect_startup(move |app| {
        std::mem::forget(app.hold());
        let visible = Arc::new(AtomicBool::new(false));
        let gpu = Arc::new(Mutex::new(datos::Gpu::default()));
        datos::hilo_gpu(gpu.clone(), visible.clone());
        let m = Muestreador::nuevo(gpu);
        let est = Rc::new(RefCell::new(Estado {
            app: app.clone(),
            m,
            vivo: VecDeque::new(),
            hist: Historial::cargar(),
            visible,
            win: None,
            lienzo: None,
            fondo: None,
            tab: Tab::Procesos,
            metrica: Metrica::Cpu,
            rango: 1,
            rango_hist: 0,
            buscar: String::new(),
            orden: Col::Cpu,
            desc: true,
            expandidos: HashSet::new(),
            plegadas: [Seccion::Sistema].into_iter().collect(),
            scroll: Cell::new(0.0),
            scroll_obj: Cell::new(0.0),
            scroll_max: Cell::new(0.0),
            scroll2: Cell::new(0.0),
            scroll2_obj: Cell::new(0.0),
            scroll2_max: Cell::new(0.0),
            lista: Cell::new(R::default()),
            lista2: Cell::new(R::default()),
            sel: None,
            filas: RefCell::new(vec![]),
            zonas: RefCell::new(vec![]),
            hover: None,
            ptr: None,
            aparicion: Instant::now(),
            tab_x: Cell::new(-1.0),
            anim: Cell::new(false),
            finalizando: HashMap::new(),
            confirmar: None,
            aviso: None,
            perfil: String::new(),
            bat_hist: vec![],
            ultimo_t: 0.0,
        }));
        // Muestras: cada segundo con el panel abierto, cada 2 s en segundo plano
        let e = est.clone();
        let mut n = 0u64;
        glib::timeout_add_local(Duration::from_secs(1), move || {
            n += 1;
            let vis = e.borrow().visible.load(Ordering::Relaxed);
            if vis || n % 3 == 0 {
                let mut st = e.borrow_mut();
                st.tick();
                st.redibujar();
            }
            glib::ControlFlow::Continue
        });
        let salir = gio::SimpleAction::new("salir", None);
        let a = app.clone();
        salir.connect_activate(move |_, _| a.quit());
        app.add_action(&salir);
        *est_c.borrow_mut() = Some(est);
    });

    let est_c = estado.clone();
    app.connect_activate(move |_| {
        if primera.replace(false) && en_fondo {
            return;
        }
        if let Some(e) = est_c.borrow().clone() {
            alternar(&e);
        }
    });

    let est_c = estado.clone();
    app.connect_shutdown(move |_| {
        if let Some(e) = est_c.borrow().as_ref() {
            e.borrow().hist.al_salir();
        }
    });
    if app.register(None::<&gio::Cancellable>).is_err() {
        return glib::ExitCode::FAILURE;
    }
    if app.is_remote() && en_fondo {
        return glib::ExitCode::SUCCESS; // ya está residente
    }
    app.run_with_args::<&str>(&[])
}
