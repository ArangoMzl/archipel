//! Qué hay detrás del vidrio: las ventanas, el escritorio y sus imágenes.

use std::{cell::Cell, mem::size_of};

use windows::{
    Foundation::TimeSpan,
    Graphics::{
        Capture::{Direct3D11CaptureFrame, Direct3D11CaptureFramePool, GraphicsCaptureSession},
        SizeInt32,
    },
    Win32::{
        Foundation::{HWND, LPARAM, RECT},
        Graphics::{
            Direct3D11::ID3D11ShaderResourceView,
            Dwm::{DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute},
        },
        UI::{
            Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent},
            WindowsAndMessaging::{
                EVENT_OBJECT_CLOAKED, EVENT_OBJECT_DESTROY, EVENT_OBJECT_LOCATIONCHANGE,
                EVENT_OBJECT_REORDER, EVENT_OBJECT_UNCLOAKED, EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_MINIMIZEEND, EVENT_SYSTEM_MINIMIZESTART, EnumWindows, GWL_EXSTYLE,
                GetClassNameW, GetLayeredWindowAttributes, GetWindowLongPtrW, GetWindowRect,
                GetWindowThreadProcessId, IsIconic, IsWindowVisible,
                LAYERED_WINDOW_ATTRIBUTES_FLAGS, LWA_COLORKEY, OBJID_WINDOW, WINEVENT_OUTOFCONTEXT,
                WINEVENT_SKIPOWNPROCESS, WS_EX_LAYERED, WS_EX_TRANSPARENT,
            },
        },
    },
    core::BOOL,
};

use crate::forma::se_tocan;

thread_local! {
    /// Alguna ventana cambió de sitio, de orden o de estado.
    static CAMBIO: Cell<bool> = const { Cell::new(true) };
}

/// Un fondo animado se redibuja como mucho 30 veces por segundo, y lo demás, 60.
pub const RITMO_ESCRITORIO: TimeSpan = TimeSpan { Duration: 330_000 };
pub const RITMO_VENTANA: TimeSpan = TimeSpan { Duration: 160_000 };

pub struct Detras {
    pub ventana: isize,
    pub zona: RECT,
    pub escritorio: bool,
}

/// Una ventana de detrás, con su última imagen.
pub struct Captura {
    pub ventana: isize,
    pub zona: RECT,
    pub pool: Direct3D11CaptureFramePool,
    pub sesion: GraphicsCaptureSession,
    pub medida: SizeInt32,
    /// Se guarda para poder mover la ventana sin pedir otra imagen.
    pub cuadro: Option<(Direct3D11CaptureFrame, ID3D11ShaderResourceView)>,
}

impl Drop for Captura {
    fn drop(&mut self) {
        let _ = self.sesion.Close();
        let _ = self.pool.Close();
    }
}

/// Avisos de Windows sobre las ventanas, sin cargar nada en otros programas.
pub struct Vigia(Vec<HWINEVENTHOOK>);

impl Vigia {
    pub fn nuevo() -> Self {
        unsafe extern "system" fn aviso(
            _: HWINEVENTHOOK,
            _: u32,
            _: HWND,
            objeto: i32,
            hijo: i32,
            _: u32,
            _: u32,
        ) {
            // El puntero y el cursor de texto también «se mueven»: no interesan.
            if objeto == OBJID_WINDOW.0 && hijo == 0 {
                CAMBIO.set(true);
            }
        }
        CAMBIO.set(true);
        Self(
            [
                (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
                (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND),
                (EVENT_OBJECT_DESTROY, EVENT_OBJECT_REORDER),
                (EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_LOCATIONCHANGE),
                (EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED),
            ]
            .into_iter()
            .map(|(a, b)| {
                let como = WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS;
                // SAFETY: La función es estática y este hilo atiende mensajes.
                unsafe { SetWinEventHook(a, b, None, Some(aviso), 0, 0, como) }
            })
            .collect(),
        )
    }

    /// Si hubo cambios desde la última pregunta.
    pub fn cambio(&self) -> bool {
        CAMBIO.take()
    }
}

impl Drop for Vigia {
    fn drop(&mut self) {
        for gancho in self.0.drain(..) {
            // SAFETY: Se quita en el mismo hilo que lo puso.
            let _ = unsafe { UnhookWinEvent(gancho) };
        }
    }
}

/// Las ventanas debajo de `propia` que tocan `mirada`, de arriba abajo, hasta la
/// primera que la tapa entera.
pub fn buscar(propia: isize, mirada: RECT) -> Vec<Detras> {
    struct Busca {
        propia: isize,
        /// Lo que está por encima del vidrio no se ve a través de él.
        debajo: bool,
        mirada: RECT,
        lista: Vec<Detras>,
    }
    unsafe extern "system" fn una(ventana: HWND, dato: LPARAM) -> BOOL {
        // SAFETY: `dato` es el `Busca` de abajo, vivo durante EnumWindows, y
        // las consultas escriben en variables locales del tamaño declarado.
        unsafe {
            let b = &mut *(dato.0 as *mut Busca);
            if ventana.0 as isize == b.propia {
                b.debajo = true;
                return true.into();
            }
            if !b.debajo || !IsWindowVisible(ventana).as_bool() || IsIconic(ventana).as_bool() {
                return true.into();
            }
            let mut z = RECT::default();
            let tam = size_of::<RECT>() as u32;
            let dato = (&raw mut z).cast();
            if DwmGetWindowAttribute(ventana, DWMWA_EXTENDED_FRAME_BOUNDS, dato, tam).is_err()
                && GetWindowRect(ventana, &mut z).is_err()
                || !se_tocan(z, b.mirada)
            {
                return true.into();
            }
            let mut proceso = 0;
            GetWindowThreadProcessId(ventana, Some(&mut proceso));
            let mut oculta = 0u32;
            let _ = DwmGetWindowAttribute(ventana, DWMWA_CLOAKED, (&raw mut oculta).cast(), 4);
            let estilo = GetWindowLongPtrW(ventana, GWL_EXSTYLE) as u32;
            let fantasma = WS_EX_TRANSPARENT.0 | WS_EX_LAYERED.0;
            let mut nombre = [0u16; 32];
            let n = GetClassNameW(ventana, &mut nombre) as usize;
            let nombre = String::from_utf16_lossy(&nombre[..n]);
            if proceso == std::process::id()
                || oculta != 0
                || estilo & fantasma == fantasma
                || nombre == "WorkerW"
            {
                return true.into();
            }
            // «En capas» no significa transparente: Chrome y Electron lo usan
            // siendo opacas.
            let (mut alfa, mut como) = (255u8, LAYERED_WINDOW_ATTRIBUTES_FLAGS(0));
            let opaca = estilo & WS_EX_LAYERED.0 == 0
                || (GetLayeredWindowAttributes(ventana, None, Some(&mut alfa), Some(&mut como))
                    .is_ok()
                    && alfa == 255
                    && como.0 & LWA_COLORKEY.0 == 0);
            let m = b.mirada;
            let tapa =
                z.left <= m.left && z.right >= m.right && z.top <= m.top && z.bottom >= m.bottom;
            b.lista.push(Detras {
                ventana: ventana.0 as isize,
                zona: z,
                escritorio: nombre == "Progman",
            });
            (!(tapa && opaca)).into()
        }
    }
    let mut busca = Busca {
        propia,
        debajo: false,
        mirada,
        lista: Vec::new(),
    };
    // SAFETY: La función termina antes de que `busca` salga de alcance.
    let _ = unsafe { EnumWindows(Some(una), LPARAM((&raw mut busca) as isize)) };
    busca.lista
}

/// Si la imagen trae cambios en lo que se ve por el vidrio. Antes de Windows 11
/// 24H2 no se sabe, y se da por hecho que sí.
pub fn cambia(cuadro: &Direct3D11CaptureFrame, zona: RECT, mirada: RECT) -> bool {
    let Ok(partes) = cuadro.DirtyRegions() else {
        return true;
    };
    partes.into_iter().any(|p| {
        let (left, top) = (zona.left + p.X, zona.top + p.Y);
        let (right, bottom) = (left + p.Width, top + p.Height);
        se_tocan(
            RECT {
                left,
                top,
                right,
                bottom,
            },
            mirada,
        )
    })
}
