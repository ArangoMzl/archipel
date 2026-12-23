//! Archipel: el vidrio con refracción y ola en lugar de la placa de Muelle.
//!
//! Solo con el dock abajo y mientras Windows permita transparencias. Si el
//! vidrio falla, vuelve la placa de siempre.

use anyhow::Result;
use archipel_vidrio::{Forma, Vidrio, seguir};
use muelle_core::{frame::DockEdge, magnify::Magnified};
use windows::{UI::Composition::SpriteVisual, Win32::Foundation::HWND};
use windows_numerics::{Vector2, Vector3};

use super::{App, Stage};
use crate::{gfx::Gfx, scene::Scene};

/// Cuánto sube el borde bajo el puntero, en puntos.
const OLA: f32 = 17.0;
/// Radio de las esquinas respecto al alto del dock.
const RADIO: f32 = 0.42;

#[derive(Default)]
pub(super) struct Estado {
    vidrio: Option<Vidrio>,
    lamina: Option<SpriteVisual>,
    /// Ya falló en esta sesión: no se insiste.
    fallo: bool,
}

impl Estado {
    /// Pone el vidrio bajo los íconos de una escena recién hecha.
    pub(super) fn vestir(&mut self, gfx: &Gfx, scene: &Scene, quiere: bool) -> Result<()> {
        self.lamina = None;
        if !quiere || self.fallo {
            self.vidrio = None;
            return Ok(());
        }
        if self.vidrio.is_none() {
            match Vidrio::abrir(muelle_shell::log::line) {
                Ok(vidrio) => self.vidrio = Some(vidrio),
                Err(error) => {
                    muelle_shell::log::line(&format!("vidrio no disponible: {error:#}"));
                    self.fallo = true;
                }
            }
        }
        if let Some(vidrio) = &self.vidrio {
            let lamina = gfx.compositor.CreateSpriteVisual()?;
            lamina.SetBrush(&vidrio.pincel(&gfx.compositor)?)?;
            scene.set_plate(Some(&lamina))?;
            self.lamina = Some(lamina);
        }
        Ok(())
    }

    /// Lleva la forma del dock al vidrio, en cada cuadro.
    pub(super) fn mover(
        &mut self,
        ventana: HWND,
        stage: &Stage,
        state: &Magnified,
        puntero: (f32, f32),
        slide: f32,
        visible: bool,
    ) -> Result<()> {
        let (Some(vidrio), Some(lamina)) = (&self.vidrio, &self.lamina) else {
            return Ok(());
        };
        if !vidrio.vivo() {
            stage.scene.set_plate(None)?;
            *self = Self {
                fallo: true,
                ..Self::default()
            };
            return Ok(());
        }
        let centros = |rects: &mut dyn Iterator<Item = muelle_core::layout::Rect>| -> Vec<f32> {
            rects.map(|r| r.x + r.width / 2.0).collect()
        };
        let antes = centros(&mut stage.layout.slots.iter().map(|slot| slot.rect));
        let ahora = centros(&mut state.rects.iter().copied());
        let (x, y) = stage.window_frame.origin;
        let (cursor, fuerza) = puntero;
        let alto = stage.layout.height;
        // Con «reducir movimiento» crecen los íconos, pero el borde no se mueve.
        let sube = if muelle_shell::system::animations_enabled() {
            OLA * stage.scale * fuerza
        } else {
            0.0
        };
        let forma = Forma {
            zona: stage.window_zone,
            ventana: ventana.0 as isize,
            izquierda: x + state.left,
            derecha: x + state.right,
            arriba: y + slide,
            abajo: y + slide + alto,
            radio: alto * RADIO,
            escala: stage.scale,
            ola: (x + seguir(cursor, &antes, &ahora), sube),
            visible,
        };
        let (ancho, alto) = forma.medida();
        lamina.SetSize(Vector2::new(ancho as f32, alto as f32))?;
        // La lámina no se mueve con el dock: es la forma la que baja dentro.
        lamina.SetOffset(Vector3::new(0.0, -slide, 0.0))?;
        vidrio.mostrar(forma);
        #[cfg(feature = "prueba-ola")]
        anotar_ritmo(vidrio.dibujos());
        Ok(())
    }
}

impl App {
    pub(super) fn quiere_vidrio(&self, edge: DockEdge, look: crate::appearance::Look) -> bool {
        self.config.glass_refraction && edge == DockEdge::Bottom && look.glass.has_backdrop()
    }
}

/// Recorrido del puntero sin tocar el ratón, solo para medir y grabar.
#[cfg(feature = "prueba-ola")]
pub(super) fn recorrido(ancho: f32) -> f32 {
    static INICIO: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    let t = INICIO.get_or_init(std::time::Instant::now).elapsed();
    ancho * (0.5 + 0.44 * (t.as_secs_f32() * 1.3).sin())
}

/// Cuadros por segundo del dock y del vidrio, al registro, cada cinco segundos.
#[cfg(feature = "prueba-ola")]
fn anotar_ritmo(dibujos: u32) {
    use std::{cell::Cell, time::Instant};
    thread_local!(static CUENTA: Cell<Option<(Instant, u32, u32)>> = const { Cell::new(None) });
    let (desde, vueltas, antes) = CUENTA.get().unwrap_or((Instant::now(), 0, dibujos));
    let s = desde.elapsed().as_secs_f32();
    if s < 5.0 {
        CUENTA.set(Some((desde, vueltas + 1, antes)));
        return;
    }
    let (dock, vidrio) = (vueltas as f32 / s, (dibujos - antes) as f32 / s);
    muelle_shell::log::line(&format!(
        "ritmo: dock {dock:.0}, vidrio {vidrio:.0} por segundo"
    ));
    CUENTA.set(None);
}
