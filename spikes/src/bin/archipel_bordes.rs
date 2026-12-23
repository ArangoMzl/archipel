//! Prueba de la etapa 1: el borde de las ventanas de otros programas.
//!
//! - `archipel_bordes permiso`: si Windows deja cambiar el borde de los
//!   programas de administrador. Solo repite el valor por defecto.
//! - `archipel_bordes color <título> <RRGGBB> [segundos] [abandonar]`: el color
//!   de borde de Windows. `abandonar` sale sin devolverlo, como en un fallo.
//! - `archipel_bordes capa <título|*> [segundos] [RRGGBB]`: un filo dibujado
//!   en una ventana propia que persigue a la otra. No toca la ventana ajena.

use std::{
    cell::RefCell,
    env,
    mem::size_of,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail};
use muelle_shell::launcher::process_is_elevated;
use windows::{
    System::DispatcherQueueController,
    UI::{
        Color,
        Composition::{
            CompositionRoundedRectangleGeometry, Compositor, Desktop::DesktopWindowTarget,
            ShapeVisual,
        },
    },
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
        Graphics::{
            Dwm::{
                DWMWA_BORDER_COLOR, DWMWA_CLOAKED, DWMWA_COLOR_DEFAULT,
                DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute, DwmSetWindowAttribute,
            },
            Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow},
        },
        System::{
            LibraryLoader::GetModuleHandleW,
            WinRT::{
                Composition::ICompositorDesktopInterop, CreateDispatcherQueueController,
                DQTAT_COM_NONE, DQTYPE_THREAD_CURRENT, DispatcherQueueOptions,
            },
        },
        UI::{
            Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent},
            HiDpi::{
                DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow,
                SetProcessDpiAwarenessContext,
            },
            WindowsAndMessaging::*,
        },
    },
    core::{BOOL, Interface, w},
};
use windows_numerics::{Vector2, Vector3};

/// Grosor del filo y radio de las esquinas de Windows 11, en puntos.
const FILO: f32 = 1.5;
const RADIO: f32 = 8.0;
/// Espacio alrededor de la ventana para que quepa el filo.
const AIRE: i32 = 4;
const REPASAR: u32 = WM_APP + 1;

fn titulo(ventana: HWND) -> String {
    let mut texto = [0u16; 200];
    // SAFETY: Escribe como mucho el tamaño del búfer.
    let n = unsafe { GetWindowTextW(ventana, &mut texto) } as usize;
    String::from_utf16_lossy(&texto[..n])
}

fn todas() -> Vec<HWND> {
    unsafe extern "system" fn una(ventana: HWND, dato: LPARAM) -> BOOL {
        // SAFETY: `dato` es el Vec de abajo, vivo durante EnumWindows.
        unsafe { (*(dato.0 as *mut Vec<HWND>)).push(ventana) };
        true.into()
    }
    let mut lista = Vec::new();
    // SAFETY: La función termina antes de que `lista` salga de alcance.
    let _ = unsafe { EnumWindows(Some(una), LPARAM((&raw mut lista) as isize)) };
    lista
}

fn marco(ventana: HWND) -> RECT {
    let mut z = RECT::default();
    // SAFETY: Escribe en `z`, del tamaño declarado.
    let _ = unsafe {
        DwmGetWindowAttribute(
            ventana,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            (&raw mut z).cast(),
            size_of::<RECT>() as u32,
        )
    };
    z
}

/// Las ventanas normales: ni ocultas, ni maximizadas, ni a pantalla completa.
fn lleva_borde(ventana: HWND) -> bool {
    // SAFETY: Consultas de solo lectura sobre un identificador que puede haber
    // muerto; en ese caso fallan.
    unsafe {
        let estilo = GetWindowLongPtrW(ventana, GWL_STYLE) as u32;
        let extra = GetWindowLongPtrW(ventana, GWL_EXSTYLE) as u32;
        let mut oculta = 0u32;
        let _ = DwmGetWindowAttribute(ventana, DWMWA_CLOAKED, (&raw mut oculta).cast(), 4);
        if !IsWindowVisible(ventana).as_bool()
            || IsIconic(ventana).as_bool()
            || IsZoomed(ventana).as_bool()
            || oculta != 0
            || estilo & (WS_CAPTION.0 | WS_THICKFRAME.0) == 0
            || extra & (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) != 0
        {
            return false;
        }
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let monitor = MonitorFromWindow(ventana, MONITOR_DEFAULTTONEAREST);
        let _ = GetMonitorInfoW(monitor, &mut info);
        marco(ventana) != info.rcMonitor
    }
}

fn hex(texto: &str) -> Result<[u8; 3]> {
    let n = u32::from_str_radix(texto.trim_start_matches('#'), 16).context("color RRGGBB")?;
    Ok([(n >> 16) as u8, (n >> 8) as u8, n as u8])
}

fn pintar(ventana: HWND, color: u32) -> windows::core::Result<()> {
    // SAFETY: El atributo es un COLORREF de cuatro bytes.
    unsafe {
        DwmSetWindowAttribute(
            ventana,
            DWMWA_BORDER_COLOR,
            (&raw const color).cast(),
            size_of::<u32>() as u32,
        )
    }
}

fn permiso() {
    let (mut bien, mut mal) = (0, 0);
    for ventana in todas() {
        let mut proceso = 0;
        // SAFETY: Solo consulta de quién es la ventana.
        unsafe { GetWindowThreadProcessId(ventana, Some(&mut proceso)) };
        if process_is_elevated(proceso) {
            match pintar(ventana, DWMWA_COLOR_DEFAULT) {
                Ok(()) => bien += 1,
                Err(error) => {
                    mal += 1;
                    println!("proceso {proceso}: {error}");
                }
            }
        }
    }
    println!("ventanas de administrador: {bien} aceptan el color, {mal} no");
}

fn color(filtro: &str, rgb: [u8; 3], segundos: u64, abandonar: bool) -> Result<()> {
    let ventanas: Vec<HWND> = todas()
        .into_iter()
        .filter(|&v| lleva_borde(v) && titulo(v).contains(filtro))
        .collect();
    if ventanas.is_empty() {
        bail!("ninguna ventana lleva «{filtro}» en el título");
    }
    let valor = u32::from_le_bytes([rgb[0], rgb[1], rgb[2], 0]);
    for &ventana in &ventanas {
        let inicio = Instant::now();
        let r = pintar(ventana, valor);
        let z = marco(ventana);
        println!(
            "{},{} {}×{}",
            z.left,
            z.top,
            z.right - z.left,
            z.bottom - z.top
        );
        println!(
            "{} µs {r:?}: {}",
            inicio.elapsed().as_micros(),
            titulo(ventana)
        );
    }
    std::thread::sleep(Duration::from_secs(segundos));
    if !abandonar {
        for &ventana in &ventanas {
            let _ = pintar(ventana, DWMWA_COLOR_DEFAULT);
        }
    }
    Ok(())
}

/// El filo de una ventana.
struct Filo {
    objetivo: HWND,
    capa: HWND,
    zona: RECT,
    _destino: DesktopWindowTarget,
    dibujo: ShapeVisual,
    linea: CompositionRoundedRectangleGeometry,
}

impl Drop for Filo {
    fn drop(&mut self) {
        // SAFETY: La capa es nuestra y de este hilo.
        let _ = unsafe { DestroyWindow(self.capa) };
    }
}

struct Capas {
    filtro: String,
    rgb: [u8; 3],
    compositor: Compositor,
    filos: Vec<Filo>,
    movidas: u32,
}

thread_local!(static CAPAS: RefCell<Option<Capas>> = const { RefCell::new(None) });

fn con_capas(que: impl FnOnce(&mut Capas) -> Result<()>) {
    CAPAS.with(|capas| {
        // Mover una capa puede despachar otro aviso: ese ya lo ve el repaso.
        if let Ok(mut capas) = capas.try_borrow_mut()
            && let Some(capas) = capas.as_mut()
            && let Err(error) = que(capas)
        {
            eprintln!("borde: {error:#}");
        }
    });
}

impl Filo {
    fn nuevo(compositor: &Compositor, objetivo: HWND, rgb: [u8; 3]) -> Result<Self> {
        // SAFETY: Crea una ventana propia, transparente al ratón, en este hilo.
        unsafe {
            let capa = CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP
                    | WS_EX_TRANSPARENT
                    | WS_EX_LAYERED
                    | WS_EX_NOACTIVATE
                    | WS_EX_TOOLWINDOW,
                w!("ArchipelFilo"),
                None,
                WS_POPUP,
                0,
                0,
                1,
                1,
                None,
                None,
                Some(GetModuleHandleW(None)?.into()),
                None,
            )?;
            let destino = compositor
                .cast::<ICompositorDesktopInterop>()?
                .CreateDesktopWindowTarget(capa, true)?;
            let linea = compositor.CreateRoundedRectangleGeometry()?;
            let forma = compositor.CreateSpriteShapeWithGeometry(&linea)?;
            let brillo = compositor.CreateLinearGradientBrush()?;
            brillo.SetEndPoint(Vector2::new(1.0, 1.0))?;
            let [r, g, b] = rgb;
            let claro = |c: u8| c + (255 - c) / 2;
            for (sitio, color) in [
                (0.0, [claro(r), claro(g), claro(b)]),
                (0.5, [r, g, b]),
                (1.0, [claro(r), claro(g), claro(b)]),
            ] {
                let [r, g, b] = color;
                let color = Color {
                    A: 255,
                    R: r,
                    G: g,
                    B: b,
                };
                let parada = compositor.CreateColorGradientStopWithOffsetAndColor(sitio, color)?;
                brillo.ColorStops()?.Append(&parada)?;
            }
            forma.SetStrokeBrush(&brillo)?;
            let escala = GetDpiForWindow(objetivo).max(96) as f32 / 96.0;
            forma.SetStrokeThickness(FILO * escala)?;
            let radio = RADIO * escala;
            linea.SetCornerRadius(Vector2::new(radio, radio))?;
            let dibujo = compositor.CreateShapeVisual()?;
            dibujo.SetOffset(Vector3::zero())?;
            dibujo.Shapes()?.Append(&forma)?;
            destino.SetRoot(&dibujo)?;
            let _ = SetLayeredWindowAttributes(capa, Default::default(), 255, LWA_ALPHA);
            let mut filo = Self {
                objetivo,
                capa,
                zona: RECT::default(),
                _destino: destino,
                dibujo,
                linea,
            };
            filo.seguir()?;
            Ok(filo)
        }
    }

    /// Pone la capa sobre la ventana. Mover no redibuja nada.
    fn seguir(&mut self) -> Result<bool> {
        let z = marco(self.objetivo);
        if z == self.zona {
            return Ok(false);
        }
        let (ancho, alto) = (z.right - z.left, z.bottom - z.top);
        let mide = (ancho, alto)
            != (
                self.zona.right - self.zona.left,
                self.zona.bottom - self.zona.top,
            );
        self.zona = z;
        let (w, h) = (ancho + 2 * AIRE, alto + 2 * AIRE);
        if mide {
            // El centro del trazo cae sobre el borde de un píxel de Windows.
            let m = AIRE as f32 + 0.25;
            self.dibujo.SetSize(Vector2::new(w as f32, h as f32))?;
            self.linea.SetOffset(Vector2::new(m, m))?;
            self.linea
                .SetSize(Vector2::new(ancho as f32 - 0.5, alto as f32 - 0.5))?;
        }
        let mut como = SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOREDRAW | SWP_NOCOPYBITS;
        if !mide {
            como |= SWP_NOSIZE;
        }
        // SAFETY: Mueve una ventana propia.
        unsafe { SetWindowPos(self.capa, None, z.left - AIRE, z.top - AIRE, w, h, como)? };
        Ok(true)
    }

    /// Justo encima de su ventana, para que un diálogo o un menú la tapen.
    fn apilar(&self) {
        // SAFETY: Solo cambia el orden de una ventana propia.
        unsafe {
            let como = SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW;
            // Entre las «siempre visibles» solo entra otra que también lo sea.
            let fija = |v| GetWindowLongPtrW(v, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0;
            let sube = fija(self.objetivo);
            if sube != fija(self.capa) {
                let capa = if sube { HWND_TOPMOST } else { HWND_NOTOPMOST };
                let _ = SetWindowPos(self.capa, Some(capa), 0, 0, 0, 0, como);
            }
            let encima = GetWindow(self.objetivo, GW_HWNDPREV).ok();
            if encima != Some(self.capa) {
                let tras = encima.filter(|&v| fija(v) || !sube);
                let primera = if sube { HWND_TOPMOST } else { HWND_TOP };
                let r = SetWindowPos(self.capa, Some(tras.unwrap_or(primera)), 0, 0, 0, 0, como);
                if let Err(error) = r {
                    eprintln!("orden: {error}");
                }
            }
        }
    }
}

impl Capas {
    fn repasar(&mut self) -> Result<()> {
        let quieren: Vec<HWND> = todas()
            .into_iter()
            .filter(|&v| lleva_borde(v) && (self.filtro == "*" || titulo(v).contains(&self.filtro)))
            .collect();
        self.filos.retain(|f| quieren.contains(&f.objetivo));
        for ventana in quieren {
            if !self.filos.iter().any(|f| f.objetivo == ventana) {
                self.filos
                    .push(Filo::nuevo(&self.compositor, ventana, self.rgb)?);
            }
        }
        for filo in &mut self.filos {
            filo.seguir()?;
            filo.apilar();
        }
        Ok(())
    }
}

unsafe extern "system" fn aviso(
    _: HWINEVENTHOOK,
    evento: u32,
    ventana: HWND,
    objeto: i32,
    hijo: i32,
    _: u32,
    _: u32,
) {
    if objeto != OBJID_WINDOW.0 || hijo != 0 {
        return;
    }
    if evento == EVENT_OBJECT_LOCATIONCHANGE {
        let mut otra = false;
        con_capas(|capas| {
            match capas.filos.iter_mut().find(|f| f.objetivo == ventana) {
                Some(filo) => capas.movidas += u32::from(filo.seguir()?),
                None => otra = lleva_borde(ventana),
            }
            Ok(())
        });
        // Maximizar y restaurar también llegan como un cambio de sitio.
        if !otra && lleva_borde(ventana) {
            return;
        }
    }
    // SAFETY: Mensaje al propio hilo; se junta en un solo repaso.
    unsafe {
        let mut msg = MSG::default();
        if !PeekMessageW(&mut msg, None, REPASAR, REPASAR, PM_NOREMOVE).as_bool() {
            let hilo = windows::Win32::System::Threading::GetCurrentThreadId();
            let _ = PostThreadMessageW(hilo, REPASAR, WPARAM(0), LPARAM(0));
        }
    }
}

unsafe extern "system" fn proceso(v: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: Sin estado propio: todo queda en manos de Windows.
    unsafe { DefWindowProcW(v, m, w, l) }
}

fn capa(filtro: &str, segundos: u64, rgb: [u8; 3]) -> Result<()> {
    // SAFETY: Ventanas, avisos y composición nacen y mueren en este hilo.
    unsafe {
        let _cola: DispatcherQueueController =
            CreateDispatcherQueueController(DispatcherQueueOptions {
                dwSize: size_of::<DispatcherQueueOptions>() as u32,
                threadType: DQTYPE_THREAD_CURRENT,
                apartmentType: DQTAT_COM_NONE,
            })?;
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(proceso),
            hInstance: GetModuleHandleW(None)?.into(),
            lpszClassName: w!("ArchipelFilo"),
            ..Default::default()
        });
        let capas = Capas {
            filtro: filtro.to_owned(),
            rgb,
            compositor: Compositor::new()?,
            filos: Vec::new(),
            movidas: 0,
        };
        CAPAS.with(|c| *c.borrow_mut() = Some(capas));
        con_capas(Capas::repasar);
        let ganchos = [
            (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
            (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND),
            (EVENT_OBJECT_DESTROY, EVENT_OBJECT_REORDER),
            (EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_LOCATIONCHANGE),
            (EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED),
        ]
        .map(|(a, b)| {
            let como = WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS;
            SetWinEventHook(a, b, None, Some(aviso), 0, 0, como)
        });
        SetTimer(None, 0, (segundos * 1000) as u32, None);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            if msg.hwnd.is_invalid() && msg.message == WM_TIMER {
                break;
            }
            if msg.hwnd.is_invalid() && msg.message == REPASAR {
                con_capas(Capas::repasar);
                continue;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        for gancho in ganchos {
            let _ = UnhookWinEvent(gancho);
        }
        if let Some(capas) = CAPAS.with(|c| c.borrow_mut().take()) {
            println!("{} filos, {} movimientos", capas.filos.len(), capas.movidas);
        }
    }
    Ok(())
}

fn main() -> Result<()> {
    // SAFETY: Se llama antes de crear ventanas.
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let args: Vec<String> = env::args().skip(1).collect();
    let arg = |i: usize| args.get(i).map(String::as_str);
    let segundos = |i| arg(i).and_then(|s| s.parse().ok()).unwrap_or(10);
    match (arg(0), arg(1)) {
        (Some("permiso"), _) => permiso(),
        (Some("color"), Some(filtro)) => {
            let rgb = hex(arg(2).unwrap_or("CFC0D6"))?;
            color(filtro, rgb, segundos(3), arg(4) == Some("abandonar"))?;
        }
        (Some("capa"), Some(filtro)) => {
            capa(filtro, segundos(2), hex(arg(3).unwrap_or("CFC0D6"))?)?;
        }
        _ => bail!("uso: archipel_bordes permiso | color <título> … | capa <título|*> …"),
    }
    Ok(())
}
