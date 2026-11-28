//! Historial persistente en ~/.local/state/pulso:
//! - rendimiento.tsv: un promedio por minuto (7 días) con la app más activa de ese minuto
//! - apps.tsv: uso por aplicación y día (30 días)
//! - eventos.tsv: aperturas, cierres y finalizaciones de aplicaciones
use crate::datos::{Grupo, Muestra, N, Seccion};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Write;
use std::path::PathBuf;

pub struct Minuto {
    pub t: f64,
    pub v: [f64; N],
    pub top: String,
}

#[derive(Clone, Default)]
pub struct Uso {
    pub cpu_s: f64,
    pub mem_max: u64,
    pub activa_s: f64,
    pub icono: String,
    pub app: bool,
}

#[derive(Clone)]
pub struct Evento {
    pub t: f64,
    pub tipo: char, // 'a' abierta · 'c' cerrada · 'f' finalizada
    pub nombre: String,
    pub icono: String,
}

pub struct Historial {
    dir: PathBuf,
    pub minutos: Vec<Minuto>,
    acum: [f64; N],
    cuenta: [f64; N],
    minuto_actual: i64,
    top_acum: HashMap<String, f64>,
    pub dias: BTreeMap<String, HashMap<String, Uso>>,
    pub eventos: Vec<Evento>,
    abiertas: Option<HashMap<String, String>>,
    pub finalizadas: HashSet<String>,
    ultimo_guardado: f64,
}

const SEMANA: f64 = 7.0 * 86400.0;

pub fn fecha(t: f64) -> String {
    gtk::glib::DateTime::from_unix_local(t as i64).ok().and_then(|d| d.format("%Y-%m-%d").ok()).map(|s| s.to_string()).unwrap_or_default()
}

impl Historial {
    pub fn cargar() -> Historial {
        let casa = std::env::var("HOME").map(PathBuf::from).unwrap_or_default();
        let dir = std::env::var("XDG_STATE_HOME").map(PathBuf::from).unwrap_or(casa.join(".local/state")).join("pulso");
        let _ = std::fs::create_dir_all(&dir);
        let hoy = crate::datos::ahora();
        let mut minutos = vec![];
        let txt = std::fs::read_to_string(dir.join("rendimiento.tsv")).unwrap_or_default();
        let mut viejas = 0;
        for l in txt.lines() {
            let f: Vec<&str> = l.split('\t').collect();
            if f.len() < N + 1 {
                continue;
            }
            let Ok(t) = f[0].parse::<f64>() else { continue };
            if hoy - t > SEMANA {
                viejas += 1;
                continue;
            }
            let mut v = [f64::NAN; N];
            for i in 0..N {
                v[i] = f[i + 1].parse().unwrap_or(f64::NAN);
            }
            minutos.push(Minuto { t, v, top: f.get(N + 1).unwrap_or(&"").to_string() });
        }
        let mut dias: BTreeMap<String, HashMap<String, Uso>> = BTreeMap::new();
        for l in std::fs::read_to_string(dir.join("apps.tsv")).unwrap_or_default().lines() {
            let f: Vec<&str> = l.split('\t').collect();
            if f.len() < 7 {
                continue;
            }
            dias.entry(f[0].to_string()).or_default().insert(
                f[1].to_string(),
                Uso { icono: f[2].to_string(), cpu_s: f[3].parse().unwrap_or(0.0), mem_max: f[4].parse().unwrap_or(0), activa_s: f[5].parse().unwrap_or(0.0), app: f[6] == "1" },
            );
        }
        while dias.len() > 31 {
            let k = dias.keys().next().cloned().unwrap();
            dias.remove(&k);
        }
        let mut eventos = vec![];
        for l in std::fs::read_to_string(dir.join("eventos.tsv")).unwrap_or_default().lines() {
            let f: Vec<&str> = l.split('\t').collect();
            if f.len() >= 4 {
                if let Ok(t) = f[0].parse() {
                    eventos.push(Evento { t, tipo: f[1].chars().next().unwrap_or('a'), nombre: f[2].to_string(), icono: f[3].to_string() });
                }
            }
        }
        let corte = eventos.len().saturating_sub(1000);
        eventos.drain(..corte);
        let h = Historial {
            dir,
            minutos,
            acum: [0.0; N],
            cuenta: [0.0; N],
            minuto_actual: (hoy / 60.0) as i64,
            top_acum: HashMap::new(),
            dias,
            eventos,
            abiertas: None,
            finalizadas: HashSet::new(),
            ultimo_guardado: hoy,
        };
        if viejas > 0 {
            h.reescribir_rendimiento();
        }
        h.guardar_eventos();
        h
    }

    fn linea(m: &Minuto) -> String {
        let mut s = format!("{:.0}", m.t);
        for x in m.v {
            if x.is_nan() {
                s.push_str("\tnan");
            } else {
                s.push_str(&format!("\t{x:.2}"));
            }
        }
        s.push('\t');
        s.push_str(&m.top.replace('\t', " "));
        s
    }

    fn reescribir_rendimiento(&self) {
        let txt: String = self.minutos.iter().map(|m| Self::linea(m) + "\n").collect();
        let _ = std::fs::write(self.dir.join("rendimiento.tsv"), txt);
    }

    fn guardar_eventos(&self) {
        let txt: String = self.eventos.iter().map(|e| format!("{:.0}\t{}\t{}\t{}\n", e.t, e.tipo, e.nombre.replace('\t', " "), e.icono)).collect();
        let _ = std::fs::write(self.dir.join("eventos.tsv"), txt);
    }

    fn guardar_apps(&self) {
        let mut txt = String::new();
        for (d, m) in &self.dias {
            for (n, u) in m {
                txt.push_str(&format!("{d}\t{}\t{}\t{:.1}\t{}\t{:.0}\t{}\n", n.replace('\t', " "), u.icono, u.cpu_s, u.mem_max, u.activa_s, if u.app { 1 } else { 0 }));
            }
        }
        let tmp = self.dir.join("apps.tsv.tmp");
        if std::fs::write(&tmp, txt).is_ok() {
            let _ = std::fs::rename(tmp, self.dir.join("apps.tsv"));
        }
    }

    /// Añade una muestra (cada 1–2 s) y el uso de cada grupo durante `dt` segundos
    pub fn registrar(&mut self, m: &Muestra, grupos: &[Grupo], dt: f64) {
        let min = (m.t / 60.0) as i64;
        if min != self.minuto_actual {
            let mut v = [f64::NAN; N];
            for i in 0..N {
                if self.cuenta[i] > 0.0 {
                    v[i] = self.acum[i] / self.cuenta[i];
                }
            }
            if self.cuenta[0] > 0.0 {
                let top = self.top_acum.iter().max_by(|a, b| a.1.total_cmp(b.1)).map(|x| x.0.clone()).unwrap_or_default();
                let mi = Minuto { t: self.minuto_actual as f64 * 60.0 + 30.0, v, top };
                if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(self.dir.join("rendimiento.tsv")) {
                    let _ = writeln!(f, "{}", Self::linea(&mi));
                }
                self.minutos.push(mi);
                let corte = self.minutos.iter().position(|x| m.t - x.t <= SEMANA).unwrap_or(0);
                self.minutos.drain(..corte);
            }
            self.acum = [0.0; N];
            self.cuenta = [0.0; N];
            self.top_acum.clear();
            self.minuto_actual = min;
        }
        for i in 0..N {
            if !m.v[i].is_nan() {
                self.acum[i] += m.v[i];
                self.cuenta[i] += 1.0;
            }
        }
        let dia = self.dias.entry(fecha(m.t)).or_default();
        for g in grupos {
            *self.top_acum.entry(g.nombre.clone()).or_default() += g.cpu_s;
            let u = dia.entry(g.nombre.clone()).or_default();
            u.cpu_s += g.cpu_s;
            u.mem_max = u.mem_max.max(g.mem);
            u.activa_s += dt;
            if !g.icono.is_empty() {
                u.icono = g.icono.clone();
            }
            u.app |= g.seccion == Seccion::Apps;
        }
        // Aperturas y cierres de aplicaciones con ventana
        let ahora: HashMap<String, String> = grupos.iter().filter(|g| g.seccion == Seccion::Apps).map(|g| (g.nombre.clone(), g.icono.clone())).collect();
        if let Some(antes) = &self.abiertas {
            let mut nuevos = vec![];
            for (n, i) in &ahora {
                if !antes.contains_key(n) {
                    nuevos.push(Evento { t: m.t, tipo: 'a', nombre: n.clone(), icono: i.clone() });
                }
            }
            for (n, i) in antes {
                if !ahora.contains_key(n) {
                    let tipo = if self.finalizadas.remove(n) { 'f' } else { 'c' };
                    nuevos.push(Evento { t: m.t, tipo, nombre: n.clone(), icono: i.clone() });
                }
            }
            if !nuevos.is_empty() {
                if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(self.dir.join("eventos.tsv")) {
                    for e in &nuevos {
                        let _ = writeln!(f, "{:.0}\t{}\t{}\t{}", e.t, e.tipo, e.nombre.replace('\t', " "), e.icono);
                    }
                }
                self.eventos.extend(nuevos);
            }
        }
        self.abiertas = Some(ahora);
        if m.t - self.ultimo_guardado > 60.0 {
            self.ultimo_guardado = m.t;
            while self.dias.len() > 31 {
                let k = self.dias.keys().next().cloned().unwrap();
                self.dias.remove(&k);
            }
            self.guardar_apps();
        }
    }

    pub fn al_salir(&self) {
        self.guardar_apps();
    }

    /// Uso agregado de los últimos `n` días (n = 0 → solo ayer)
    pub fn uso(&self, rango: usize) -> Vec<(String, Uso)> {
        let t = crate::datos::ahora();
        let fechas: Vec<String> = match rango {
            0 => vec![fecha(t)],
            1 => vec![fecha(t - 86400.0)],
            2 => (0..7).map(|i| fecha(t - i as f64 * 86400.0)).collect(),
            _ => (0..30).map(|i| fecha(t - i as f64 * 86400.0)).collect(),
        };
        let mut tot: HashMap<String, Uso> = HashMap::new();
        for f in fechas {
            if let Some(m) = self.dias.get(&f) {
                for (n, u) in m {
                    let e = tot.entry(n.clone()).or_default();
                    e.cpu_s += u.cpu_s;
                    e.mem_max = e.mem_max.max(u.mem_max);
                    e.activa_s += u.activa_s;
                    e.app |= u.app;
                    if e.icono.is_empty() {
                        e.icono = u.icono.clone();
                    }
                }
            }
        }
        let mut v: Vec<(String, Uso)> = tot.into_iter().collect();
        v.sort_by(|a, b| b.1.cpu_s.total_cmp(&a.1.cpu_s));
        v
    }
}
