//! La forma del vidrio, sin nada de Windows gráfico: solo números.

use windows::Win32::Foundation::RECT;

/// Aire que el shader mira alrededor de la píldora, en puntos.
const DESENFOQUE: f32 = 3.0;

/// Todo en píxeles. Las posiciones se cuentan desde la esquina de `zona`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Forma {
    /// El rectángulo de la superficie en la pantalla.
    pub zona: RECT,
    /// La ventana que muestra el vidrio: solo se ve lo que queda debajo.
    pub ventana: isize,
    pub izquierda: f32,
    pub derecha: f32,
    pub arriba: f32,
    pub abajo: f32,
    pub radio: f32,
    pub escala: f32,
    /// Centro y altura de la ola.
    pub ola: (f32, f32),
    pub visible: bool,
}

impl Forma {
    #[must_use]
    pub fn medida(&self) -> (u32, u32) {
        let z = self.zona;
        (
            (z.right - z.left).max(1) as u32,
            (z.bottom - z.top).max(1) as u32,
        )
    }

    /// Lo único que se lee de la pantalla. La refracción mira hacia adentro y
    /// la sombra no necesita el fondo.
    #[must_use]
    pub fn mirada(&self) -> RECT {
        let aire = DESENFOQUE * self.escala;
        RECT {
            left: self.zona.left + (self.izquierda - aire).floor() as i32,
            top: self.zona.top + (self.arriba - self.ola.1 - aire).floor() as i32,
            right: self.zona.left + (self.derecha + aire).ceil() as i32,
            bottom: self.zona.top + (self.abajo + aire).ceil() as i32,
        }
    }
}

#[must_use]
pub fn se_tocan(a: RECT, b: RECT) -> bool {
    a.left < b.right && a.right > b.left && a.top < b.bottom && a.bottom > b.top
}

/// Dónde queda `x` cuando los puntos `antes` pasan a `ahora` (ambos en orden).
/// Así la ola sigue al puntero mientras los íconos se apartan.
#[must_use]
pub fn seguir(x: f32, antes: &[f32], ahora: &[f32]) -> f32 {
    let n = antes.len().min(ahora.len());
    if n == 0 {
        return x;
    }
    let i = antes[..n].partition_point(|&a| a <= x);
    if i == 0 {
        return ahora[0] + x - antes[0];
    }
    if i == n {
        return ahora[n - 1] + x - antes[n - 1];
    }
    let t = (x - antes[i - 1]) / (antes[i] - antes[i - 1]).max(f32::EPSILON);
    ahora[i - 1] + (ahora[i] - ahora[i - 1]) * t
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_ola_sigue_al_puntero_entre_los_iconos_y_fuera_de_ellos() {
        let (antes, ahora) = ([10.0, 20.0, 30.0], [0.0, 20.0, 40.0]);
        assert_eq!(seguir(20.0, &antes, &ahora), 20.0);
        assert_eq!(seguir(25.0, &antes, &ahora), 30.0);
        assert_eq!(seguir(5.0, &antes, &ahora), -5.0);
        assert_eq!(seguir(33.0, &antes, &ahora), 43.0);
        assert_eq!(seguir(7.0, &[], &[]), 7.0);
    }

    #[test]
    fn la_mirada_incluye_la_ola_y_no_la_sombra() {
        let forma = Forma {
            zona: RECT {
                left: 100,
                top: 900,
                right: 500,
                bottom: 1080,
            },
            ventana: 0,
            izquierda: 40.0,
            derecha: 360.0,
            arriba: 80.0,
            abajo: 140.0,
            radio: 28.0,
            escala: 1.0,
            ola: (200.0, 17.0),
            visible: true,
        };
        assert_eq!(forma.medida(), (400, 180));
        let m = forma.mirada();
        assert_eq!((m.left, m.top, m.right, m.bottom), (137, 960, 463, 1043));
        assert!(se_tocan(m, forma.zona));
        assert!(!se_tocan(
            m,
            RECT {
                left: 0,
                top: 0,
                right: 137,
                bottom: 2000
            }
        ));
    }
}
