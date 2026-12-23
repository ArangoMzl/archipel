# Prueba: borde del dock en ola

**Decisión (22 de diciembre de 2026): sí. El borde sube con el puntero a la velocidad de la pantalla.**
Queda en el dock real detrás del ajuste `glassRefraction`, apagado hasta terminar la etapa 2.

Video: [`ola.mp4`](ola.mp4), con una ventana moviéndose detrás. Código: `crates/archipel-vidrio` y
`apps/dock/src/app/vidrio.rs`.

Para verla, con el dock cerrado, añade `"glassRefraction": true` a `%APPDATA%\Archipel\config.json`.
Para que la ola se mueva sola, sin tocar el ratón:

```powershell
cargo run --release -p muelle --features prueba-ola
```

## Cómo funciona

1. El vidrio vive en su propio crate, con su hilo y su dispositivo gráfico. El dock solo le dice qué forma tiene.
2. Sustituye la sombra, la placa y el borde de Muelle. Los íconos, los nombres y los clics no cambian.
3. El borde sube 17 px bajo el puntero y sigue a los íconos mientras se apartan.
4. Con «reducir movimiento», el borde no sube.
5. Si el vidrio falla, vuelve la placa de Muelle hasta reiniciar el dock.

## Medidas

Windows 11 26300, 1920×1080 a 100 Hz, gráficos AMD integrados. La ola se mueve sin parar.

| Medida | Placa de Muelle | Vidrio con ola |
|---|---|---|
| Cuadros por segundo, dock y vidrio | — | 100 y 100 |
| CPU del dock, de un núcleo | 0,6 a 2,3 % | 2,8 a 4,4 % |
| CPU del dock con una ventana moviéndose detrás | — | 5,9 % |
| CPU del dock en reposo | 0 | 0,6 %, con ventanas abiertas detrás |
| GPU de todo el equipo | 20,7 a 21,7 % | 24,7 a 27,0 % |
| Memoria privada del dock | 20 a 25 MB | 42 a 50 MB |

El prototipo gastaba 11 a 12 % de un núcleo. Ahora no usa los hilos del controlador gráfico, no se mide a sí
mismo y rehace lo de detrás solo si cambia. La cola quedó limitada a un cuadro.

La barra de tareas volvió al salir (0,4 s), tras un fallo (1,5 s) y con «Finalizar tarea» (0,5 s), con el vidrio
puesto: `scripts/Test-BarraVuelve.ps1 -Vidrio`.

## Lo que falta cuidar

- **Memoria:** el vidrio suma unos 22 a 25 MB, casi todo del dispositivo gráfico propio. El del dock trabaja por
  software y no sirve para esto.
- **Tras reiniciarse el controlador gráfico:** el dock queda con la placa de Muelle. Convendría reabrir el vidrio.
- **Encenderlo o apagarlo** pide reiniciar el dock, y todavía no está en Ajustes.
- **Dock a los lados:** usa la placa de Muelle.
- **Ahorro de energía:** falta pasar solo a la placa de Muelle.
- **Sin probar:** varias pantallas, escalas distintas de 100 %, «reducir movimiento» en el equipo real y arrastrar
  íconos con el vidrio puesto.

## Una trampa al grabar

Una ventana con marco que un programa mueve sin parar mientras el dock se abre puede quedarse congelada en pantalla,
aunque su posición cambie. Pasa también con la placa de Muelle y sigue tras cerrar el dock. Las que se abren después
se mueven bien. Para grabar, la ventana de prueba no lleva marco.
