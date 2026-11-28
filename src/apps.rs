//! Lanzadores .desktop: nombre legible e icono de cada aplicación.
use std::collections::HashMap;
use std::path::PathBuf;

#[derive(Clone)]
pub struct Entrada {
    pub nombre: String,
    pub icono: String,
}

#[derive(Default)]
pub struct Escritorio {
    mapa: HashMap<String, usize>,
    entradas: Vec<Entrada>,
}

fn carpetas() -> Vec<PathBuf> {
    let casa = std::env::var("HOME").map(PathBuf::from).unwrap_or_default();
    vec![
        casa.join(".local/share/applications"),
        casa.join(".local/share/flatpak/exports/share/applications"),
        PathBuf::from("/var/lib/flatpak/exports/share/applications"),
        PathBuf::from("/var/lib/snapd/desktop/applications"),
        PathBuf::from("/usr/local/share/applications"),
        PathBuf::from("/usr/share/applications"),
    ]
}

impl Escritorio {
    pub fn cargar() -> Escritorio {
        let mut e = Escritorio::default();
        for dir in carpetas() {
            let Ok(rd) = std::fs::read_dir(&dir) else { continue };
            let mut archivos: Vec<_> = rd.filter_map(|x| x.ok()).map(|x| x.path()).filter(|p| p.extension().is_some_and(|x| x == "desktop")).collect();
            archivos.sort();
            for ruta in archivos {
                let Ok(txt) = std::fs::read_to_string(&ruta) else { continue };
                let (mut nombre, mut nombre_es, mut icono, mut clase, mut exec) = (None, None, None, None, None);
                let mut dentro = false;
                for l in txt.lines() {
                    let l = l.trim();
                    if l.starts_with('[') {
                        dentro = l == "[Desktop Entry]";
                        continue;
                    }
                    if !dentro {
                        continue;
                    }
                    let Some((k, v)) = l.split_once('=') else { continue };
                    let v = v.trim().to_string();
                    match k.trim() {
                        "Name" => nombre = Some(v),
                        "Name[es]" | "Name[es_ES]" => nombre_es = Some(v),
                        "Icon" => icono = Some(v),
                        "StartupWMClass" => clase = Some(v),
                        "Exec" => exec = Some(v),
                        _ => {}
                    }
                }
                let Some(nombre) = nombre_es.or(nombre) else { continue };
                let idx = e.entradas.len();
                e.entradas.push(Entrada { nombre, icono: icono.unwrap_or_default() });
                let stem = ruta.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                let mut claves = vec![stem.clone()];
                if let Some(ult) = stem.rsplit('.').next() {
                    claves.push(ult.to_string());
                }
                if let Some(c) = clase {
                    claves.push(c);
                }
                if let Some(x) = exec {
                    let prog = x.split_whitespace().find(|t| !t.contains('=') && *t != "env").unwrap_or("");
                    let prog = prog.trim_matches('"').rsplit('/').next().unwrap_or("");
                    if !prog.is_empty() && !matches!(prog, "sh" | "bash" | "flatpak" | "snap" | "python3" | "env") {
                        claves.push(prog.to_string());
                    }
                }
                for c in claves {
                    e.mapa.entry(c.to_lowercase()).or_insert(idx);
                }
            }
        }
        e
    }

    pub fn buscar(&self, clave: &str) -> Option<&Entrada> {
        if clave.is_empty() {
            return None;
        }
        let k = clave.to_lowercase();
        self.mapa.get(&k).or_else(|| k.rsplit('.').next().and_then(|u| self.mapa.get(u))).map(|&i| &self.entradas[i])
    }
}
