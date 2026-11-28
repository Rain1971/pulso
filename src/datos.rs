//! Lectura del sistema: /proc, /sys, nvidia-smi y el socket de Hyprland.
use crate::apps::Escritorio;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{Read, Write};
use std::os::unix::fs::MetadataExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub fn leer(p: impl AsRef<Path>) -> String {
    fs::read_to_string(p).unwrap_or_default()
}
fn numero(p: impl AsRef<Path>) -> Option<f64> {
    leer(p).trim().parse().ok()
}
pub fn ahora() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

// ── Series que se guardan en el historial ────────────────────────────────────
pub const CPU: usize = 0;
pub const MEM: usize = 1;
pub const GPU: usize = 2;
pub const VRAM: usize = 3;
pub const TCPU: usize = 4;
pub const TGPU: usize = 5;
pub const DL: usize = 6;
pub const DE: usize = 7;
pub const RX: usize = 8;
pub const TX: usize = 9;
pub const BAT: usize = 10;
pub const VAT: usize = 11;
pub const N: usize = 12;

#[derive(Clone, Copy)]
pub struct Muestra {
    pub t: f64,
    pub v: [f64; N],
}

// ── Hyprland ─────────────────────────────────────────────────────────────────

pub fn hypr(cmd: &str) -> Option<String> {
    let sig = std::env::var("HYPRLAND_INSTANCE_SIGNATURE").ok()?;
    let rt = std::env::var("XDG_RUNTIME_DIR").ok()?;
    let mut s = UnixStream::connect(format!("{rt}/hypr/{sig}/.socket.sock")).ok()?;
    s.set_read_timeout(Some(Duration::from_millis(400))).ok();
    s.write_all(cmd.as_bytes()).ok()?;
    let mut out = String::new();
    s.read_to_string(&mut out).ok()?;
    Some(out)
}
pub fn hypr_json(cmd: &str) -> Value {
    hypr(cmd).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(Value::Null)
}

#[derive(Clone)]
pub struct Ventana {
    pub pid: i32,
    pub clase: String,
    pub titulo: String,
}

fn ventanas() -> Vec<Ventana> {
    hypr_json("j/clients")
        .as_array()
        .map(|v| {
            v.iter()
                .filter(|c| c["mapped"].as_bool().unwrap_or(true))
                .map(|c| Ventana {
                    pid: c["pid"].as_i64().unwrap_or(-1) as i32,
                    clase: c["class"].as_str().unwrap_or("").to_string(),
                    titulo: c["title"].as_str().unwrap_or("").to_string(),
                })
                .collect()
        })
        .unwrap_or_default()
}

// ── GPU (hilo aparte: nvidia-smi tarda y no debe despertar la gráfica dormida) ──

#[derive(Clone, Default)]
pub struct Gpu {
    pub hay: bool,
    pub nombre: String,
    pub dormida: bool,
    pub uso: Option<f64>,
    pub vram: Option<f64>,
    pub vram_total: Option<f64>,
    pub temp: Option<f64>,
    pub vatios: Option<f64>,
    pub limite: Option<f64>,
    pub reloj: Option<f64>,
    pub reloj_max: Option<f64>,
    pub pstate: String,
}

fn buscar_nvidia() -> Option<PathBuf> {
    let rd = fs::read_dir("/sys/bus/pci/devices").ok()?;
    rd.filter_map(|e| e.ok()).map(|e| e.path()).find(|p| leer(p.join("vendor")).trim() == "0x10de" && leer(p.join("class")).starts_with("0x03"))
}

fn nombre_nvidia() -> String {
    let Ok(rd) = fs::read_dir("/proc/driver/nvidia/gpus") else { return "NVIDIA".into() };
    for e in rd.filter_map(|e| e.ok()) {
        for l in leer(e.path().join("information")).lines() {
            if let Some(m) = l.strip_prefix("Model:") {
                return m.trim().replace("NVIDIA ", "");
            }
        }
    }
    "NVIDIA".into()
}

pub fn hilo_gpu(g: Arc<Mutex<Gpu>>, visible: Arc<AtomicBool>) {
    std::thread::spawn(move || {
        let Some(dev) = buscar_nvidia() else { return };
        let nombre = nombre_nvidia();
        let mut ultimo: Option<Instant> = None;
        loop {
            let intervalo = if visible.load(Ordering::Relaxed) { 1.5 } else { 30.0 };
            if ultimo.is_none_or(|u| u.elapsed().as_secs_f64() >= intervalo) {
                ultimo = Some(Instant::now());
                let mut n = Gpu { hay: true, nombre: nombre.clone(), ..Default::default() };
                if leer(dev.join("power/runtime_status")).trim() == "suspended" {
                    n.dormida = true;
                    n.pstate = "En reposo".into();
                } else if let Ok(o) = Command::new("nvidia-smi")
                    .args(["--query-gpu=utilization.gpu,memory.used,memory.total,temperature.gpu,power.draw,power.limit,clocks.gr,clocks.max.gr,pstate", "--format=csv,noheader,nounits"])
                    .output()
                {
                    let s = String::from_utf8_lossy(&o.stdout).to_string();
                    let c: Vec<String> = s.lines().next().unwrap_or("").split(',').map(|x| x.trim().to_string()).collect();
                    let f = |i: usize| c.get(i).and_then(|x| x.parse::<f64>().ok());
                    n.uso = f(0);
                    n.vram = f(1);
                    n.vram_total = f(2);
                    n.temp = f(3);
                    n.vatios = f(4);
                    n.limite = f(5);
                    n.reloj = f(6);
                    n.reloj_max = f(7);
                    n.pstate = c.get(8).cloned().unwrap_or_default();
                }
                if let Ok(mut gg) = g.lock() {
                    *gg = n;
                }
            }
            std::thread::sleep(Duration::from_millis(250));
        }
    });
}

// ── Procesos y aplicaciones ──────────────────────────────────────────────────

#[derive(Clone)]
pub struct Proc {
    pub pid: i32,
    pub ppid: i32,
    pub nombre: String,
    pub cmd: String,
    pub uid: u32,
    pub cgroup: String,
    /// % de la máquina entera (100 = todos los núcleos)
    pub cpu: f64,
    /// segundos de núcleo consumidos desde la muestra anterior
    pub cpu_s: f64,
    pub mem: u64,
    pub disco: f64,
    pub hilos: u32,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Seccion {
    Apps,
    Fondo,
    Sistema,
}

#[derive(Clone)]
pub struct Grupo {
    pub clave: String,
    pub nombre: String,
    pub icono: String,
    pub sub: String,
    pub seccion: Seccion,
    pub pids: Vec<i32>,
    pub cpu: f64,
    pub cpu_s: f64,
    pub mem: u64,
    pub disco: f64,
    pub ventanas: usize,
    pub protegido: bool,
}

struct Cache {
    inicio: u64,
    cmd: String,
    cgroup: String,
    uid: u32,
}

// ── Sistema ──────────────────────────────────────────────────────────────────

#[derive(Clone, Default)]
pub struct Disco {
    pub nombre: String,
    pub modelo: String,
    pub tam: u64,
    pub lee: f64,
    pub escribe: f64,
    pub temp: Option<f64>,
}
#[derive(Clone, Default)]
pub struct Montaje {
    pub punto: String,
    pub disp: String,
    pub total: u64,
    pub libre: u64,
}
#[derive(Clone, Default)]
pub struct Iface {
    pub nombre: String,
    pub wifi: bool,
    pub activa: bool,
    pub rx: f64,
    pub tx: f64,
    pub rx_total: u64,
    pub tx_total: u64,
}
#[derive(Clone, Default)]
pub struct Bateria {
    pub pct: f64,
    pub estado: String,
    pub vatios: f64,
    pub wh: f64,
    pub wh_llena: f64,
    pub wh_diseno: f64,
    pub voltios: f64,
    pub ciclos: u32,
    pub horas: Option<f64>,
    pub modelo: String,
}

#[derive(Clone, Default)]
pub struct Sistema {
    pub host: String,
    pub modelo_cpu: String,
    pub cpu: f64,
    pub nucleos: Vec<f64>,
    pub mhz: f64,
    pub mhz_max: f64,
    pub temp_cpu: Option<f64>,
    pub nprocs: usize,
    pub nhilos: u32,
    pub uptime: f64,
    pub carga: (f64, f64, f64),
    pub mem_total: u64,
    pub mem_disp: u64,
    pub mem_cache: u64,
    pub mem_compartida: u64,
    pub swap_total: u64,
    pub swap_libre: u64,
    pub discos: Vec<Disco>,
    pub montajes: Vec<Montaje>,
    pub redes: Vec<Iface>,
    pub rx: f64,
    pub tx: f64,
    pub bat: Option<Bateria>,
    pub ac: bool,
    pub ventiladores: Vec<u32>,
    pub gpu: Gpu,
    pub intel: Option<(f64, f64)>,
}
impl Sistema {
    pub fn mem_usada(&self) -> u64 {
        self.mem_total.saturating_sub(self.mem_disp)
    }
    pub fn mem_pct(&self) -> f64 {
        if self.mem_total == 0 { 0.0 } else { self.mem_usada() as f64 / self.mem_total as f64 * 100.0 }
    }
    pub fn disco_total(&self) -> (f64, f64) {
        self.discos.iter().fold((0.0, 0.0), |a, d| (a.0 + d.lee, a.1 + d.escribe))
    }
}

pub const PROTEGIDOS: &[&str] = &["Hyprland", "systemd", "dbus-daemon", "dbus-broker", "Xwayland", "pulso", "sddm", "gdm", "login"];
const SHELLS: &[&str] = &["sh", "bash", "zsh", "dash", "fish"];
const INTERPRETES: &[&str] = &["python3", "python", "sh", "bash", "zsh", "dash", "node", "perl", "ruby", "java", "gjs"];

pub struct Muestreador {
    pub ncpu: usize,
    tck: f64,
    pagina: u64,
    pub yo: u32,
    pub mi_pid: i32,
    prev_cpu: Vec<(u64, u64)>,
    prev_procs: HashMap<i32, (u64, u64, u64)>,
    prev_disco: HashMap<String, (u64, u64)>,
    prev_red: HashMap<String, (u64, u64)>,
    prev_t: Option<Instant>,
    cache: HashMap<i32, Cache>,
    pub procs: Vec<Proc>,
    pub grupos: Vec<Grupo>,
    pub sis: Sistema,
    pub escritorio: Escritorio,
    pub gpu: Arc<Mutex<Gpu>>,
    ventanas: Vec<Ventana>,
    hypr_pid: i32,
    nvme_temp: HashMap<String, PathBuf>,
    coretemp: Option<PathBuf>,
    fans: Vec<PathBuf>,
    intel: Option<PathBuf>,
}

fn sysconf(n: i32) -> i64 {
    unsafe { libc::sysconf(n) }
}

fn hwmon(nombre: &str) -> Vec<PathBuf> {
    let Ok(rd) = fs::read_dir("/sys/class/hwmon") else { return vec![] };
    let mut v: Vec<PathBuf> = rd.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| leer(p.join("name")).trim() == nombre).collect();
    v.sort();
    v
}

fn nombre_scope(hoja: &str) -> String {
    let s = hoja.trim_end_matches(".scope");
    let s = s.strip_prefix("app-").unwrap_or(s);
    let s = ["gnome-", "flatpak-", "Hyprland-", "hyprland-"].iter().fold(s, |s, p| s.strip_prefix(p).unwrap_or(s));
    let mut partes: Vec<&str> = s.split('-').collect();
    while partes.len() > 1 && partes.last().is_some_and(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_hexdigit())) {
        partes.pop();
    }
    let s = partes.join("-");
    if let Some(r) = s.strip_prefix("snap.") { r.rsplit('.').next().unwrap_or(r).to_string() } else { s }
}

fn base(s: &str) -> &str {
    s.rsplit('/').next().unwrap_or(s)
}

fn legible(p: &Proc) -> String {
    let args: Vec<&str> = p.cmd.split('\0').filter(|a| !a.is_empty()).collect();
    if INTERPRETES.contains(&p.nombre.as_str()) {
        if let Some(a) = args.iter().skip(1).find(|a| !a.starts_with('-')) {
            return base(a).to_string();
        }
    }
    if let Some(a0) = args.first() {
        let b = base(a0);
        if b.starts_with(&p.nombre) && b.len() > p.nombre.len() && !b.contains(' ') {
            return b.to_string();
        }
    }
    p.nombre.clone()
}

fn bonito(s: &str) -> String {
    let s = s.rsplit('.').next().unwrap_or(s);
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

impl Muestreador {
    pub fn nuevo(gpu: Arc<Mutex<Gpu>>) -> Muestreador {
        let mut nvme_temp = HashMap::new();
        for h in hwmon("nvme") {
            if let Ok(d) = fs::read_link(h.join("device")) {
                nvme_temp.insert(base(&d.to_string_lossy()).to_string(), h.join("temp1_input"));
            }
        }
        let coretemp = hwmon("coretemp").into_iter().next().or_else(|| hwmon("k10temp").into_iter().next()).or_else(|| hwmon("acpitz").into_iter().next()).map(|h| h.join("temp1_input"));
        let mut fans = vec![];
        for h in hwmon("msi_wmi_platform").into_iter().chain(hwmon("thinkpad")).chain(hwmon("asus")).chain(hwmon("dell_smm")) {
            for i in 1..=4 {
                let f = h.join(format!("fan{i}_input"));
                if f.exists() {
                    fans.push(f);
                }
            }
        }
        let intel = fs::read_dir("/sys/class/drm").ok().and_then(|rd| rd.filter_map(|e| e.ok()).map(|e| e.path()).find(|p| p.join("gt_act_freq_mhz").exists()));
        let modelo_cpu = leer("/proc/cpuinfo").lines().find(|l| l.starts_with("model name")).and_then(|l| l.split(':').nth(1)).map(|s| s.trim().replace("(R)", "").replace("(TM)", "").replace(" CPU", "").replace("  ", " ")).unwrap_or_default();
        let host = leer("/proc/sys/kernel/hostname").trim().to_string();
        let mut m = Muestreador {
            ncpu: (sysconf(libc::_SC_NPROCESSORS_ONLN).max(1)) as usize,
            tck: sysconf(libc::_SC_CLK_TCK).max(1) as f64,
            pagina: sysconf(libc::_SC_PAGESIZE).max(1) as u64,
            yo: unsafe { libc::getuid() },
            mi_pid: std::process::id() as i32,
            prev_cpu: vec![],
            prev_procs: HashMap::new(),
            prev_disco: HashMap::new(),
            prev_red: HashMap::new(),
            prev_t: None,
            cache: HashMap::new(),
            procs: vec![],
            grupos: vec![],
            sis: Sistema { host, modelo_cpu, ..Default::default() },
            escritorio: Escritorio::cargar(),
            gpu,
            ventanas: vec![],
            hypr_pid: -1,
            nvme_temp,
            coretemp,
            fans,
            intel,
        };
        m.muestrear(true);
        m
    }

    /// Toma una muestra completa. `con_ventanas` consulta además las ventanas de Hyprland.
    pub fn muestrear(&mut self, con_ventanas: bool) -> Muestra {
        let ahora_i = Instant::now();
        let dt = self.prev_t.map(|p| ahora_i.duration_since(p).as_secs_f64()).unwrap_or(1.0).max(0.05);
        self.prev_t = Some(ahora_i);
        if con_ventanas {
            self.ventanas = ventanas();
        }
        self.cpu_global();
        self.memoria();
        self.leer_procs(dt);
        self.agrupar();
        self.discos(dt);
        self.red(dt);
        self.energia();
        self.sis.gpu = self.gpu.lock().map(|g| g.clone()).unwrap_or_default();
        self.sis.intel = self.intel.as_ref().map(|p| (numero(p.join("gt_act_freq_mhz")).unwrap_or(0.0), numero(p.join("gt_max_freq_mhz")).unwrap_or(0.0)));
        self.sis.uptime = leer("/proc/uptime").split_whitespace().next().and_then(|s| s.parse().ok()).unwrap_or(0.0);
        let la: Vec<f64> = leer("/proc/loadavg").split_whitespace().take(3).filter_map(|s| s.parse().ok()).collect();
        if la.len() == 3 {
            self.sis.carga = (la[0], la[1], la[2]);
        }

        let s = &self.sis;
        let g = &s.gpu;
        let nan = f64::NAN;
        let (dl, de) = s.disco_total();
        let mut v = [nan; N];
        v[CPU] = s.cpu;
        v[MEM] = s.mem_pct();
        v[GPU] = if g.dormida { 0.0 } else { g.uso.unwrap_or(nan) };
        v[VRAM] = match (g.vram, g.vram_total) {
            (Some(a), Some(b)) if b > 0.0 => a / b * 100.0,
            _ => nan,
        };
        v[TCPU] = s.temp_cpu.unwrap_or(nan);
        v[TGPU] = g.temp.unwrap_or(nan);
        v[DL] = dl;
        v[DE] = de;
        v[RX] = s.rx;
        v[TX] = s.tx;
        v[BAT] = s.bat.as_ref().map(|b| b.pct).unwrap_or(nan);
        v[VAT] = s.bat.as_ref().map(|b| b.vatios).unwrap_or(nan);
        Muestra { t: ahora(), v }
    }

    fn cpu_global(&mut self) {
        let txt = leer("/proc/stat");
        let mut nuevos = vec![];
        for l in txt.lines().filter(|l| l.starts_with("cpu")) {
            let n: Vec<u64> = l.split_whitespace().skip(1).filter_map(|x| x.parse().ok()).collect();
            if n.len() < 8 {
                continue;
            }
            let total: u64 = n[..8].iter().sum();
            nuevos.push((total, n[3] + n[4]));
        }
        let uso = |i: usize| -> f64 {
            match (self.prev_cpu.get(i), nuevos.get(i)) {
                (Some(a), Some(b)) if b.0 > a.0 => (1.0 - (b.1.saturating_sub(a.1)) as f64 / (b.0 - a.0) as f64).clamp(0.0, 1.0) * 100.0,
                _ => 0.0,
            }
        };
        self.sis.cpu = uso(0);
        self.sis.nucleos = (1..nuevos.len()).map(uso).collect();
        self.prev_cpu = nuevos;
        let mut suma = 0.0;
        let mut n = 0.0;
        for i in 0..self.ncpu {
            if let Some(f) = numero(format!("/sys/devices/system/cpu/cpu{i}/cpufreq/scaling_cur_freq")) {
                suma += f;
                n += 1.0;
            }
        }
        if n > 0.0 {
            self.sis.mhz = suma / n / 1000.0;
        }
        if self.sis.mhz_max == 0.0 {
            self.sis.mhz_max = numero("/sys/devices/system/cpu/cpu0/cpufreq/cpuinfo_max_freq").unwrap_or(0.0) / 1000.0;
        }
        self.sis.temp_cpu = self.coretemp.as_ref().and_then(numero).map(|t| t / 1000.0);
        self.sis.ventiladores = self.fans.iter().filter_map(numero).map(|f| f as u32).collect();
    }

    fn memoria(&mut self) {
        let mut m: HashMap<&str, u64> = HashMap::new();
        let txt = leer("/proc/meminfo");
        for l in txt.lines() {
            let mut it = l.split_whitespace();
            if let (Some(k), Some(v)) = (it.next(), it.next()) {
                m.insert(k.trim_end_matches(':'), v.parse::<u64>().unwrap_or(0) * 1024);
            }
        }
        let g = |k: &str| m.get(k).copied().unwrap_or(0);
        self.sis.mem_total = g("MemTotal");
        self.sis.mem_disp = g("MemAvailable");
        self.sis.mem_cache = g("Cached") + g("Buffers") + g("SReclaimable");
        self.sis.mem_compartida = g("Shmem");
        self.sis.swap_total = g("SwapTotal");
        self.sis.swap_libre = g("SwapFree");
    }

    fn leer_procs(&mut self, dt: f64) {
        let mut procs = vec![];
        let mut vistos = HashSet::new();
        let mut hilos = 0;
        let Ok(rd) = fs::read_dir("/proc") else { return };
        for e in rd.filter_map(|e| e.ok()) {
            let Some(pid) = e.file_name().to_str().and_then(|s| s.parse::<i32>().ok()) else { continue };
            let stat = leer(format!("/proc/{pid}/stat"));
            let (Some(a), Some(b)) = (stat.find('('), stat.rfind(')')) else { continue };
            let nombre = stat[a + 1..b].to_string();
            let f: Vec<&str> = stat[b + 2..].split_whitespace().collect();
            if f.len() < 22 {
                continue;
            }
            let ppid: i32 = f[1].parse().unwrap_or(0);
            let flags: u64 = f[6].parse().unwrap_or(0);
            let nh: u32 = f[17].parse().unwrap_or(1);
            hilos += nh;
            if flags & 0x0020_0000 != 0 || ppid == 2 || pid == 2 {
                continue; // hilo del núcleo
            }
            let ticks: u64 = f[11].parse::<u64>().unwrap_or(0) + f[12].parse::<u64>().unwrap_or(0);
            let inicio: u64 = f[19].parse().unwrap_or(0);
            vistos.insert(pid);
            let cache_ok = self.cache.get(&pid).is_some_and(|c| c.inicio == inicio);
            if !cache_ok {
                let cmd = leer(format!("/proc/{pid}/cmdline"));
                let cgroup = leer(format!("/proc/{pid}/cgroup")).lines().next().and_then(|l| l.splitn(3, ':').nth(2)).unwrap_or("").to_string();
                let uid = fs::metadata(format!("/proc/{pid}")).map(|m| m.uid()).unwrap_or(0);
                self.cache.insert(pid, Cache { inicio, cmd, cgroup, uid });
            }
            let c = &self.cache[&pid];
            let statm = leer(format!("/proc/{pid}/statm"));
            let sm: Vec<u64> = statm.split_whitespace().take(3).filter_map(|x| x.parse().ok()).collect();
            let mem = if sm.len() == 3 { sm[1].saturating_sub(sm[2]) * self.pagina } else { 0 };
            let io = if c.uid == self.yo {
                let t = leer(format!("/proc/{pid}/io"));
                t.lines().filter(|l| l.starts_with("read_bytes") || l.starts_with("write_bytes")).filter_map(|l| l.split_whitespace().nth(1)?.parse::<u64>().ok()).sum()
            } else {
                0
            };
            let (cpu_s, disco) = match self.prev_procs.get(&pid) {
                Some(&(t0, io0, i0)) if i0 == inicio => ((ticks.saturating_sub(t0)) as f64 / self.tck, io.saturating_sub(io0) as f64 / dt),
                _ => (0.0, 0.0),
            };
            self.prev_procs.insert(pid, (ticks, io, inicio));
            procs.push(Proc {
                pid,
                ppid,
                nombre,
                cmd: c.cmd.clone(),
                uid: c.uid,
                cgroup: c.cgroup.clone(),
                cpu: (cpu_s / dt / self.ncpu as f64 * 100.0).min(100.0),
                cpu_s,
                mem,
                disco,
                hilos: nh,
            });
        }
        self.prev_procs.retain(|p, _| vistos.contains(p));
        self.cache.retain(|p, _| vistos.contains(p));
        self.sis.nprocs = procs.len();
        self.sis.nhilos = hilos;
        if let Some(h) = procs.iter().find(|p| p.nombre == "Hyprland") {
            self.hypr_pid = h.pid;
        }
        self.procs = procs;
    }

    fn agrupar(&mut self) {
        let por_pid: HashMap<i32, &Proc> = self.procs.iter().map(|p| (p.pid, p)).collect();
        let mut hijos: HashMap<i32, Vec<i32>> = HashMap::new();
        for p in &self.procs {
            hijos.entry(p.ppid).or_default().push(p.pid);
        }
        let hy = self.hypr_pid;
        let clave = |p: &Proc| -> (String, String) {
            let hoja = p.cgroup.rsplit('/').next().unwrap_or("");
            if p.pid == 1 {
                return ("sys:systemd".into(), "systemd".into());
            }
            if p.pid == hy {
                return ("arbol:hyprland".into(), "Hyprland".into());
            }
            if hoja.ends_with(".scope") && !hoja.starts_with("session-") && hoja != "init.scope" {
                let n = nombre_scope(hoja);
                return (format!("scope:{n}"), n);
            }
            if hoja.ends_with(".service") {
                let n = hoja.trim_end_matches(".service");
                let n = if n.starts_with("user@") { "systemd (usuario)" } else { n };
                return (format!("svc:{n}"), n.to_string());
            }
            if hoja.starts_with("session-") || hoja == "init.scope" {
                let mut r = p;
                while let Some(par) = por_pid.get(&r.ppid) {
                    if par.pid == hy || par.pid <= 1 || (SHELLS.contains(&par.nombre.as_str()) && par.ppid == hy) {
                        break;
                    }
                    r = par;
                }
                // Envoltorio «sh -c» de Hyprland: va con lo que lanzó
                if SHELLS.contains(&r.nombre.as_str()) && r.ppid == hy {
                    if let Some(h) = hijos.get(&r.pid).and_then(|v| v.first()).and_then(|h| por_pid.get(h)) {
                        r = h;
                    }
                }
                if r.pid == hy {
                    return ("arbol:hyprland".into(), "Hyprland".into());
                }
                return (format!("arbol:{}", r.pid), legible(r));
            }
            (format!("sys:{}", p.nombre), legible(p))
        };

        let mut orden: Vec<String> = vec![];
        let mut mapa: HashMap<String, Grupo> = HashMap::new();
        for p in &self.procs {
            let (k, n) = clave(p);
            let g = mapa.entry(k.clone()).or_insert_with(|| {
                orden.push(k.clone());
                Grupo {
                    clave: k.clone(),
                    nombre: n.clone(),
                    icono: String::new(),
                    sub: String::new(),
                    seccion: if p.uid == self.yo { Seccion::Fondo } else { Seccion::Sistema },
                    pids: vec![],
                    cpu: 0.0,
                    cpu_s: 0.0,
                    mem: 0,
                    disco: 0.0,
                    ventanas: 0,
                    protegido: false,
                }
            });
            g.pids.push(p.pid);
            g.cpu += p.cpu;
            g.cpu_s += p.cpu_s;
            g.mem += p.mem;
            g.disco += p.disco;
            if p.uid != self.yo {
                g.seccion = Seccion::Sistema;
            }
            if p.pid <= 1 || p.pid == hy || p.pid == self.mi_pid || p.uid != self.yo || PROTEGIDOS.contains(&p.nombre.as_str()) {
                g.protegido = true;
            }
        }
        // Ventanas → grupo
        let mut pid_grupo: HashMap<i32, String> = HashMap::new();
        for k in &orden {
            for &pid in &mapa[k].pids {
                pid_grupo.insert(pid, k.clone());
            }
        }
        let mut clases: HashMap<String, (String, String)> = HashMap::new();
        for v in &self.ventanas {
            if let Some(k) = pid_grupo.get(&v.pid) {
                let g = mapa.get_mut(k).unwrap();
                g.ventanas += 1;
                g.seccion = Seccion::Apps;
                clases.entry(k.clone()).or_insert((v.clase.clone(), v.titulo.clone()));
            }
        }
        let mut grupos = vec![];
        for k in orden {
            let mut g = mapa.remove(&k).unwrap();
            let (clase, titulo) = clases.get(&k).cloned().unwrap_or_default();
            let entrada = self.escritorio.buscar(&clase).or_else(|| if k.starts_with("scope:") || g.ventanas > 0 { self.escritorio.buscar(&g.nombre) } else { None });
            if let Some(e) = entrada {
                g.nombre = e.nombre.clone();
                g.icono = e.icono.clone();
            } else if !clase.is_empty() {
                g.nombre = bonito(&clase);
                g.icono = clase.to_lowercase();
            } else if k.starts_with("scope:") {
                g.icono = g.nombre.to_lowercase();
                g.nombre = bonito(&g.nombre);
            }
            g.sub = if g.ventanas > 1 {
                format!("{} ventanas · {}", g.ventanas, titulo)
            } else if g.ventanas == 1 && !titulo.is_empty() {
                titulo
            } else if g.pids.len() > 1 {
                format!("{} procesos", g.pids.len())
            } else {
                por_pid.get(&g.pids[0]).map(|p| p.cmd.replace('\0', " ").trim().to_string()).unwrap_or_default()
            };
            grupos.push(g);
        }
        self.grupos = grupos;
    }

    fn discos(&mut self, dt: f64) {
        let txt = leer("/proc/diskstats");
        let mut discos = vec![];
        for l in txt.lines() {
            let f: Vec<&str> = l.split_whitespace().collect();
            if f.len() < 10 {
                continue;
            }
            let nombre = f[2];
            let entero = (nombre.starts_with("nvme") && !nombre.contains('p')) || ((nombre.starts_with("sd") || nombre.starts_with("vd")) && !nombre.ends_with(|c: char| c.is_ascii_digit()));
            if !entero {
                continue;
            }
            let (r, w) = (f[5].parse::<u64>().unwrap_or(0) * 512, f[9].parse::<u64>().unwrap_or(0) * 512);
            let (lee, escribe) = match self.prev_disco.get(nombre) {
                Some(&(r0, w0)) => (r.saturating_sub(r0) as f64 / dt, w.saturating_sub(w0) as f64 / dt),
                None => (0.0, 0.0),
            };
            self.prev_disco.insert(nombre.to_string(), (r, w));
            let ctrl = nombre.split('n').take(2).collect::<Vec<_>>().join("n");
            let ctrl = if nombre.starts_with("nvme") { ctrl } else { nombre.to_string() };
            discos.push(Disco {
                nombre: nombre.to_string(),
                modelo: leer(format!("/sys/block/{nombre}/device/model")).trim().to_string(),
                tam: numero(format!("/sys/block/{nombre}/size")).unwrap_or(0.0) as u64 * 512,
                lee,
                escribe,
                temp: self.nvme_temp.get(&ctrl).and_then(numero).map(|t| t / 1000.0),
            });
        }
        self.sis.discos = discos;
        let mut montajes = vec![];
        let mut vistos = HashSet::new();
        for l in leer("/proc/mounts").lines() {
            let f: Vec<&str> = l.split_whitespace().collect();
            if f.len() < 3 || !f[0].starts_with("/dev/") || f[0].starts_with("/dev/loop") || !vistos.insert(f[0].to_string()) {
                continue;
            }
            let punto = f[1].replace("\\040", " ");
            let Ok(c) = std::ffi::CString::new(punto.clone()) else { continue };
            let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
            if unsafe { libc::statvfs(c.as_ptr(), &mut st) } == 0 {
                montajes.push(Montaje { punto, disp: base(f[0]).to_string(), total: st.f_blocks as u64 * st.f_frsize as u64, libre: st.f_bavail as u64 * st.f_frsize as u64 });
            }
        }
        self.sis.montajes = montajes;
    }

    fn red(&mut self, dt: f64) {
        let mut redes = vec![];
        let (mut rx, mut tx) = (0.0, 0.0);
        for l in leer("/proc/net/dev").lines().skip(2) {
            let Some((n, resto)) = l.split_once(':') else { continue };
            let n = n.trim();
            if n == "lo" {
                continue;
            }
            let f: Vec<u64> = resto.split_whitespace().filter_map(|x| x.parse().ok()).collect();
            if f.len() < 9 {
                continue;
            }
            let (r, t) = (f[0], f[8]);
            let (vr, vt) = match self.prev_red.get(n) {
                Some(&(r0, t0)) => (r.saturating_sub(r0) as f64 / dt, t.saturating_sub(t0) as f64 / dt),
                None => (0.0, 0.0),
            };
            self.prev_red.insert(n.to_string(), (r, t));
            rx += vr;
            tx += vt;
            let estado = leer(format!("/sys/class/net/{n}/operstate"));
            redes.push(Iface {
                nombre: n.to_string(),
                wifi: Path::new(&format!("/sys/class/net/{n}/wireless")).exists(),
                activa: estado.trim() == "up" || (estado.trim() == "unknown" && r > 0),
                rx: vr,
                tx: vt,
                rx_total: r,
                tx_total: t,
            });
        }
        self.sis.redes = redes;
        self.sis.rx = rx;
        self.sis.tx = tx;
    }

    fn energia(&mut self) {
        self.sis.ac = fs::read_dir("/sys/class/power_supply")
            .map(|rd| rd.filter_map(|e| e.ok()).any(|e| leer(e.path().join("type")).trim() == "Mains" && leer(e.path().join("online")).trim() == "1"))
            .unwrap_or(false);
        let bat = fs::read_dir("/sys/class/power_supply").ok().and_then(|rd| {
            rd.filter_map(|e| e.ok()).map(|e| e.path()).find(|p| leer(p.join("type")).trim() == "Battery" && leer(p.join("scope")).trim() != "Device" && p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("BAT")))
        });
        self.sis.bat = bat.map(|p| {
            let n = |k: &str| numero(p.join(k));
            let v = n("voltage_now").unwrap_or(0.0) / 1e6;
            let vd = n("voltage_min_design").map(|x| x / 1e6).unwrap_or(v);
            let (wh, llena, diseno) = if let Some(e) = n("energy_now") {
                (e / 1e6, n("energy_full").unwrap_or(0.0) / 1e6, n("energy_full_design").unwrap_or(0.0) / 1e6)
            } else {
                (n("charge_now").unwrap_or(0.0) / 1e6 * vd, n("charge_full").unwrap_or(0.0) / 1e6 * vd, n("charge_full_design").unwrap_or(0.0) / 1e6 * vd)
            };
            let vatios = n("power_now").map(|x| x / 1e6).unwrap_or_else(|| n("current_now").unwrap_or(0.0) / 1e6 * v).abs();
            let estado = leer(p.join("status")).trim().to_string();
            let horas = if vatios > 0.5 {
                match estado.as_str() {
                    "Discharging" => Some(wh / vatios),
                    "Charging" => Some((llena - wh).max(0.0) / vatios),
                    _ => None,
                }
            } else {
                None
            };
            Bateria {
                pct: n("capacity").unwrap_or(0.0),
                estado,
                vatios,
                wh,
                wh_llena: llena,
                wh_diseno: diseno,
                voltios: v,
                ciclos: n("cycle_count").unwrap_or(0.0) as u32,
                horas,
                modelo: leer(p.join("model_name")).trim().to_string(),
            }
        });
    }

    /// Raíces de un grupo (procesos cuyo padre no está en el grupo)
    pub fn raices(&self, g: &Grupo) -> Vec<i32> {
        let set: HashSet<i32> = g.pids.iter().copied().collect();
        self.procs.iter().filter(|p| set.contains(&p.pid) && !set.contains(&p.ppid)).map(|p| p.pid).collect()
    }
}

/// Historial de carga de batería que guarda UPower (persistente entre arranques)
pub fn historial_upower(modelo: &str) -> Vec<(f64, f64)> {
    let Ok(rd) = fs::read_dir("/var/lib/upower") else { return vec![] };
    let mut mejor: Option<PathBuf> = None;
    for e in rd.filter_map(|e| e.ok()) {
        let n = e.file_name().to_string_lossy().to_string();
        if n.starts_with(&format!("history-charge-{modelo}")) {
            mejor = Some(e.path());
        }
    }
    let Some(p) = mejor else { return vec![] };
    leer(p)
        .lines()
        .filter_map(|l| {
            let mut it = l.split('\t');
            let t: f64 = it.next()?.parse().ok()?;
            let v: f64 = it.next()?.replace(',', ".").parse().ok()?;
            let estado = it.next().unwrap_or("");
            (estado != "unknown" && v > 0.0).then_some((t, v))
        })
        .collect()
}
