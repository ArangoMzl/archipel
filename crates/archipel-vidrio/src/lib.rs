//! El vidrio de Archipel: dobla en vivo lo que hay detrás de una superficie.
//!
//! Trabaja en su propio hilo, con su propio dispositivo gráfico, y entrega una
//! superficie de composición. Quien la usa solo dice qué forma tiene. Con todo
//! quieto, el hilo duerme.

mod detras;
mod forma;
mod pintor;

use std::{
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, AtomicU32, Ordering},
        mpsc,
    },
    thread::JoinHandle,
    time::Duration,
};

use anyhow::{Context, Result};
pub use forma::{Forma, seguir};
use windows::{
    UI::Composition::{CompositionStretch, CompositionSurfaceBrush, Compositor},
    Win32::{
        Foundation::{CloseHandle, HANDLE},
        Graphics::Dxgi::IDXGISwapChain1,
        System::{
            Threading::{CreateEventW, SetEvent},
            WinRT::Composition::ICompositorInterop,
        },
    },
    core::Interface,
};

/// Lo que comparten el dueño, el hilo del vidrio y los avisos de captura.
struct Comun {
    forma: Mutex<Option<Forma>>,
    /// Despierta al hilo. Se reinicia solo.
    timbre: Timbre,
    fin: AtomicBool,
    /// Ya hay algo que enseñar.
    listo: AtomicBool,
    vivo: AtomicBool,
    dibujos: AtomicU32,
}

/// Marca el final del hilo pase lo que pase, también si se rompe.
struct AlSalir(Arc<Comun>);
impl Drop for AlSalir {
    fn drop(&mut self) {
        self.0.vivo.store(false, Ordering::Release);
    }
}

struct Timbre(HANDLE);
// SAFETY: Un evento de Windows se puede señalar y esperar desde cualquier hilo.
unsafe impl Send for Timbre {}
// SAFETY: Igual que arriba; el identificador no cambia mientras vive.
unsafe impl Sync for Timbre {}

impl Timbre {
    fn tocar(&self) {
        // SAFETY: El evento vive tanto como `self`.
        let _ = unsafe { SetEvent(self.0) };
    }
}

impl Drop for Timbre {
    fn drop(&mut self) {
        // SAFETY: Único dueño del identificador.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

struct Lienzo(IDXGISwapChain1);
// SAFETY: Los objetos DXGI admiten llamadas desde varios hilos.
unsafe impl Send for Lienzo {}

pub struct Vidrio {
    comun: Arc<Comun>,
    lienzo: IDXGISwapChain1,
    hilo: Option<JoinHandle<()>>,
}

impl Vidrio {
    /// Arranca el hilo. Falla si no hay tarjeta gráfica o no se puede capturar;
    /// entonces toca usar el desenfoque de Windows. `error` recibe los fallos
    /// posteriores.
    pub fn abrir(error: fn(&str)) -> Result<Self> {
        // SAFETY: Evento sin nombre, propiedad de `Timbre`.
        let timbre = Timbre(unsafe { CreateEventW(None, false, false, None)? });
        let comun = Arc::new(Comun {
            forma: Mutex::new(None),
            timbre,
            fin: AtomicBool::new(false),
            listo: AtomicBool::new(false),
            vivo: AtomicBool::new(true),
            dibujos: AtomicU32::new(0),
        });
        let (envia, recibe) = mpsc::channel();
        let suyo = Arc::clone(&comun);
        let hilo = std::thread::Builder::new()
            .name("archipel-vidrio".into())
            .spawn(move || {
                let _fin = AlSalir(Arc::clone(&suyo));
                let r = pintor::trabajar(&suyo, |lienzo| {
                    let _ = envia.send(Lienzo(lienzo));
                });
                if let Err(fallo) = r {
                    error(&format!("vidrio: {fallo:#}"));
                }
            })?;
        let lienzo = recibe
            .recv_timeout(Duration::from_secs(3))
            .context("el vidrio no arrancó")?
            .0;
        Ok(Self {
            comun,
            lienzo,
            hilo: Some(hilo),
        })
    }

    /// El pincel que muestra el vidrio, a tamaño real desde la esquina.
    pub fn pincel(&self, compositor: &Compositor) -> Result<CompositionSurfaceBrush> {
        // SAFETY: Ambos objetos están vivos; la superficie guarda su referencia.
        let superficie = unsafe {
            compositor
                .cast::<ICompositorInterop>()?
                .CreateCompositionSurfaceForSwapChain(&self.lienzo)?
        };
        let pincel = compositor.CreateSurfaceBrushWithSurface(&superficie)?;
        pincel.SetStretch(CompositionStretch::None)?;
        pincel.SetHorizontalAlignmentRatio(0.0)?;
        pincel.SetVerticalAlignmentRatio(0.0)?;
        Ok(pincel)
    }

    /// Cambia la forma. No espera a que se dibuje; repetir la misma no cuesta.
    pub fn mostrar(&self, forma: Forma) {
        let mut actual = self
            .comun
            .forma
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if *actual != Some(forma) {
            *actual = Some(forma);
            drop(actual);
            self.comun.timbre.tocar();
        }
    }

    /// `false` cuando el hilo terminó por un fallo: hay que volver al respaldo.
    #[must_use]
    pub fn vivo(&self) -> bool {
        self.comun.vivo.load(Ordering::Acquire)
    }

    #[must_use]
    pub fn listo(&self) -> bool {
        self.comun.listo.load(Ordering::Acquire)
    }

    /// Cuadros dibujados desde el arranque, para medir.
    #[must_use]
    pub fn dibujos(&self) -> u32 {
        self.comun.dibujos.load(Ordering::Relaxed)
    }
}

impl Drop for Vidrio {
    fn drop(&mut self) {
        self.comun.fin.store(true, Ordering::Release);
        self.comun.timbre.tocar();
        if let Some(hilo) = self.hilo.take() {
            let _ = hilo.join();
        }
    }
}
