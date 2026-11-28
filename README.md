# Pulso

**Monitor del sistema de cristal para Hyprland.** Pulsa `Ctrl+Alt+Supr` y aparece sobre la pantalla activa un panel translúcido con todo lo que pasa en el equipo: procesos agrupados por aplicación, gráficas de CPU, memoria, GPU, disco, red y energía, e historial de uso. Permite finalizar aplicaciones, buscar procesos y cambiar el perfil de energía sin salir del teclado.

Está escrito en Rust con GTK 4 y `gtk4-layer-shell`, y se dibuja entero a mano (sin widgets estándar) para conseguir el aspecto de vidrio esmerilado sobre el fondo real del escritorio.

---

## Índice

- [Características](#características)
- [Requisitos](#requisitos)
- [Compilación e instalación](#compilación-e-instalación)
- [Integración con Hyprland](#integración-con-hyprland)
- [Uso](#uso)
- [Atajos de teclado](#atajos-de-teclado)
- [Historial y datos guardados](#historial-y-datos-guardados)
- [Cómo funciona](#cómo-funciona)
- [Estructura del código](#estructura-del-código)
- [Consumo de recursos](#consumo-de-recursos)
- [Seguridad al finalizar procesos](#seguridad-al-finalizar-procesos)
- [Solución de problemas](#solución-de-problemas)
- [Autor](#autor)

---

## Características

### Panel de cristal
- Se abre a pantalla completa en el monitor que tiene el foco, como capa *overlay* de Wayland con el teclado en exclusiva.
- El fondo es una captura del propio monitor (con `grim`) desenfocada en dos niveles: uno suave para el velo exterior y otro fuerte para el panel, que da el efecto de vidrio.
- Animaciones de entrada, deslizamiento entre pestañas y desplazamiento suave.
- Arranque instantáneo: queda residente en segundo plano y solo se muestra u oculta.

### Barra lateral de métricas
Seis tarjetas siempre visibles, cada una con su minigráfica en vivo. Al pulsar una se abre su detalle en la pestaña Rendimiento.

| Tarjeta  | Qué muestra |
|----------|-------------|
| CPU      | Uso total, frecuencia media y temperatura del paquete |
| Memoria  | Memoria usada / total y porcentaje |
| GPU      | Uso, memoria de vídeo y temperatura (NVIDIA); «Reposo» si la gráfica está suspendida |
| Disco    | Velocidad de lectura y escritura |
| Red      | Velocidad de bajada y subida |
| Energía  | Nivel de batería, consumo en vatios y estado (cargando, descargando, completa) |

### Pestaña Procesos
- Procesos **agrupados por aplicación**, con su nombre e icono reales sacados de los archivos `.desktop`.
- Tres secciones:
  - **Aplicaciones**: todo lo que tiene ventana abierta en Hyprland.
  - **Segundo plano**: servicios y procesos del usuario sin ventana.
  - **Sistema**: procesos de otros usuarios (plegada por defecto).
- Columnas ordenables: nombre, CPU, memoria, disco y número de procesos. Las celdas se tiñen según el consumo.
- Cada grupo se despliega para ver sus procesos individuales con PID y línea de comandos.
- Botón **Finalizar** al pasar el ratón; si la aplicación no responde en 2,5 s se convierte en **Forzar cierre**.

### Búsqueda
- Basta con empezar a escribir, sin hacer clic en ningún campo.
- Filtra por nombre de aplicación, título de ventana, línea de comandos o PID.
- Los grupos que contienen coincidencias se despliegan solos.

### Pestaña Rendimiento
- Gráfica grande de la métrica elegida con intervalos de **1 min, 10 min, 1 h, 24 h y 7 días**.
- Cursor con información: al pasar el ratón muestra el valor exacto, la hora y la aplicación más activa en ese minuto.
- Baldosas con estadísticas (actual, media, máximo).
- Información adicional según la métrica:
  - **CPU**: uso de cada núcleo, frecuencias y temperaturas, ventiladores.
  - **Memoria**: composición (usada, caché, búferes, swap) y las aplicaciones que más consumen.
  - **GPU**: memoria de vídeo, frecuencia, temperatura y la GPU integrada.
  - **Disco**: espacio libre de cada punto de montaje.
  - **Red**: interfaces activas con sus direcciones y tráfico.
  - **Energía**: perfiles de energía (Ahorro, Equilibrado, Rendimiento) con un clic, salud de la batería e historial de carga de UPower.

### Pestaña Historial
- Uso por aplicación para **Hoy, Ayer, 7 días o 30 días**: tiempo de CPU, memoria máxima y tiempo activa.
- Gráfica de actividad de las últimas 24 horas.
- Lista de actividad: aplicaciones abiertas, cerradas y finalizadas, con su hora.

### Pie de sesión
Botones de **Bloquear**, **Cerrar sesión**, **Suspender**, **Reiniciar** y **Apagar**. Las acciones destructivas (cerrar sesión, reiniciar, apagar) piden un segundo clic de confirmación en menos de 4 segundos.

---

## Requisitos

### Obligatorios
- **Hyprland** (usa su socket IPC para conocer monitores y ventanas).
- **GTK 4.16** o superior.
- **gtk4-layer-shell**.
- **grim** para capturar el fondo.
- **Rust** 1.85 o superior (edición 2024) para compilar.

### Opcionales
| Herramienta          | Para qué |
|----------------------|----------|
| `nvidia-smi`         | Métricas de la GPU NVIDIA |
| `powerprofilesctl`   | Ver y cambiar el perfil de energía |
| UPower               | Historial de carga de la batería |
| `systemctl`          | Suspender, reiniciar y apagar (cerrar sesión usa `hyprctl dispatch exit`) |
| Un bloqueador de pantalla | Botón «Bloquear»: ejecuta `~/.config/hypr/scripts/bloquear.sh`, que puedes enlazar a tu bloqueador (hyprlock, swaylock…) |

### Paquetes en Ubuntu / Debian
```bash
sudo apt install build-essential pkg-config libgtk-4-dev libgtk4-layer-shell-dev grim power-profiles-daemon upower
```

### Paquetes en Arch
```bash
sudo pacman -S base-devel gtk4 gtk4-layer-shell grim power-profiles-daemon upower
```

---

## Compilación e instalación

```bash
git clone https://github.com/Rain1971/pulso.git
cd pulso
cargo build --release
install -Dm755 target/release/pulso ~/.local/bin/pulso
```

Asegúrate de que `~/.local/bin` está en tu `PATH`.

---

## Integración con Hyprland

Añade a `~/.config/hypr/hyprland.conf`:

```ini
# Arranca Pulso en segundo plano al iniciar sesión
exec-once = ~/.local/bin/pulso --fondo

# Ctrl+Alt+Supr muestra u oculta el panel
bind = CTRL ALT, Delete, exec, ~/.local/bin/pulso
```

Recarga la configuración con `hyprctl reload`. Para arrancar el demonio sin cerrar sesión:

```bash
~/.local/bin/pulso --fondo &
```

---

## Uso

| Orden             | Efecto |
|-------------------|--------|
| `pulso --fondo`   | Arranca la instancia residente, que toma muestras y guarda el historial sin mostrar nada |
| `pulso`           | Muestra el panel; si ya está visible, lo oculta |
| `pulso --salir`   | Cierra la instancia residente (guarda antes el historial) |

Pulso es de **instancia única** (identificador `es.rsalas.pulso`): las llamadas a `pulso` hablan con el proceso residente por D-Bus, por lo que el panel aparece al instante. Si no hay instancia residente, `pulso` la crea y muestra el panel directamente.

### Modo demostración
La variable `PULSO_DEMO` abre el panel directamente en una vista concreta, útil para hacer capturas o probar cambios:

```bash
PULSO_DEMO=rendimiento pulso   # también: historial, gpu, energia, buscar
```

---

## Atajos de teclado

| Tecla                  | Acción |
|------------------------|--------|
| `Ctrl+Alt+Supr`        | Abrir / cerrar el panel |
| `Esc`                  | Cancela la confirmación pendiente, borra la búsqueda o cierra el panel (en ese orden) |
| Cualquier letra        | Empieza a buscar |
| `Retroceso`            | Borra un carácter de la búsqueda |
| `Ctrl+Retroceso`       | Borra toda la búsqueda |
| `Ctrl+1` / `Ctrl+2` / `Ctrl+3` | Procesos / Rendimiento / Historial |
| `Ctrl+Tab` / `Ctrl+Mayús+Tab`  | Pestaña siguiente / anterior |
| `↑` `↓` `Re Pág` `Av Pág` `Inicio` `Fin` | Mover la selección (o desplazarse) |
| `→` / `←` / `Intro`    | Desplegar / plegar / alternar el grupo seleccionado |
| `Supr`                 | Finalizar la aplicación o proceso seleccionado (SIGTERM) |
| `Mayús+Supr`           | Forzar el cierre (SIGKILL) |

---

## Historial y datos guardados

Todo se guarda en texto plano (TSV) en `$XDG_STATE_HOME/pulso`, normalmente `~/.local/state/pulso/`:

| Archivo           | Contenido | Retención |
|-------------------|-----------|-----------|
| `rendimiento.tsv` | Una línea por minuto con la media de cada métrica y la aplicación más activa | 7 días |
| `apps.tsv`        | Uso diario por aplicación: tiempo de CPU, memoria máxima, tiempo activa | 30 días |
| `eventos.tsv`     | Aperturas, cierres y finalizaciones de aplicaciones | Últimos 1000 |

`rendimiento.tsv` y `eventos.tsv` se escriben al momento; `apps.tsv` se guarda cada minuto y al salir. Para empezar de cero basta con borrar la carpeta.

Columnas de `rendimiento.tsv`: marca de tiempo, CPU %, memoria %, GPU %, VRAM %, temperatura CPU, temperatura GPU, lectura de disco, escritura de disco, red RX, red TX, batería %, vatios y aplicación más activa.

---

## Cómo funciona

### Fuentes de datos
Pulso lee directamente del kernel, sin depender de herramientas externas salvo donde no hay alternativa:

- **CPU, memoria, disco y red**: `/proc/stat`, `/proc/meminfo`, `/proc/diskstats`, `/proc/net/dev`.
- **Procesos**: `/proc/<pid>/stat`, `statm`, `io`, `cmdline` y `cgroup`.
- **Temperaturas y ventiladores**: `/sys/class/hwmon` (coretemp, nvme, controladores de portátil).
- **Batería**: `/sys/class/power_supply` y el historial de UPower en `/var/lib/upower`.
- **GPU NVIDIA**: `nvidia-smi` en un hilo aparte. Si la gráfica está suspendida por la gestión de energía (`runtime_status = suspended`) no se consulta, para no despertarla.
- **Ventanas y monitores**: el socket IPC de Hyprland (`j/clients`, `j/monitors`).
- **Perfil de energía**: `powerprofilesctl`.

### Agrupación por aplicación
Los procesos se agrupan según su *cgroup* de systemd:
1. Scopes de aplicación (`app-*.scope`, `snap.*`, terminales) → una aplicación cada uno.
2. Servicios de usuario (`*.service`) → un grupo por servicio.
3. Procesos lanzados directamente por Hyprland (en el scope de la sesión) → se reconstruye el árbol de procesos bajo el compositor, saltándose los envoltorios `sh -c`.

El nombre y el icono se resuelven buscando el archivo `.desktop` por su nombre, su `StartupWMClass` o el ejecutable de `Exec`. Un grupo va a la sección *Aplicaciones* si alguno de sus procesos tiene una ventana abierta.

### Dibujo
Toda la interfaz es un único widget (`Lienzo`) que se pinta en `snapshot` con GSK. Durante el dibujo se registran las zonas pulsables, y los clics se resuelven contra ellas. El texto se escribe mediante un `IMMulticontext`, de modo que funcionan los acentos y los métodos de entrada.

---

## Estructura del código

```
src/
├── main.rs       Aplicación, estado, ventana de capa, teclado, ratón y acciones
├── dibujo.rs     Todo el dibujo: cabecera, barra lateral, pestañas, gráficas y pie
├── datos.rs      Muestreador: lectura de /proc, /sys, Hyprland y GPU; agrupación en apps
├── historial.rs  Historial persistente por minuto, por día y de eventos
├── apps.rs       Índice de archivos .desktop para nombres e iconos
└── fondo.rs      Captura con grim y desenfoque del fondo de cristal
```

---

## Consumo de recursos

| Estado                 | Muestreo | CPU aproximada | Memoria |
|------------------------|----------|----------------|---------|
| Residente, oculto      | cada 3 s (GPU cada 30 s) | ~0,5 % de un núcleo | ~85 MB |
| Panel visible          | cada 1 s (GPU cada 1,5 s) | según la vista | ~225 MB |

La memoria sube tras la primera apertura por las texturas del fondo y la caché de iconos.

---

## Seguridad al finalizar procesos

- **Finalizar** envía `SIGTERM` a los procesos raíz del grupo, para que la aplicación cierre de forma ordenada.
- **Forzar cierre** envía `SIGKILL` a todos los procesos del grupo.
- Están **protegidos** y no se pueden finalizar desde Pulso: Hyprland, systemd, D-Bus, Xwayland, los gestores de inicio de sesión (sddm, gdm, login), el propio Pulso, los procesos de otros usuarios y el PID 1.
- Pulso nunca usa privilegios de administrador.

---

## Solución de problemas

**El atajo no hace nada.** Comprueba que el atajo está registrado con `hyprctl binds | grep -i delete` y que el binario existe en `~/.local/bin/pulso`.

**El panel sale sin fondo de cristal.** Falta `grim`, o no puede capturar ese monitor. Pruébalo con `grim -o <monitor> /tmp/prueba.png`.

**La GPU aparece como «Reposo».** Es normal en portátiles con gráficos híbridos: la NVIDIA está apagada y Pulso no la despierta. Los datos aparecen en cuanto una aplicación la usa.

**No aparecen los perfiles de energía.** Instala y activa `power-profiles-daemon`.

**El historial está vacío.** Se llena mientras la instancia residente está en marcha; arranca `pulso --fondo` al iniciar sesión.

---

## Autor

**Rafael Salas**

---

## Licencia

Distribuido bajo la licencia MIT. Consulta el archivo [LICENSE](LICENSE).
