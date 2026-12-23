# Prueba: vidrio con refracción

**Decisión (22 de diciembre de 2026): sí, con un shader propio que mira lo que hay detrás en vivo.**
El desenfoque de Windows queda como respaldo.

Video: [`vidrio.mp4`](vidrio.mp4). Código: `spikes/src/bin/archipel_vidrio.rs` y `crates/archipel-vidrio/shaders/vidrio.hlsl`.

```powershell
cargo run --release -p spikes --bin archipel_vidrio -- ventanas 10 ola
```

## Cómo funciona

1. Con avisos de Windows, sabe qué ventanas quedan detrás de la píldora. No carga nada en otros programas.
2. Captura solo esas ventanas y el escritorio (`Windows.Graphics.Capture`) y las junta en una textura
   del tamaño del dock.
3. El shader de la maqueta dobla esa textura en el borde y oscurece solo donde detrás hay claridad.
4. Si lo que cambia no está detrás del vidrio, no dibuja.

## De dónde sacar la imagen

| Opción | Resultado |
|---|---|
| Archivo del fondo de pantalla | Descartada. Miente con una ventana detrás y con fondos animados; en este equipo, el archivo registrado ni existía |
| **Escritorio y ventanas de detrás** | **Elegida.** Muestra Wallpaper Engine, los íconos y las ventanas; el dock sigue saliendo en las capturas de pantalla |
| Pantalla completa | Descartada. Para no verse a sí mismo, el dock desaparece de las capturas de pantalla |

## Medidas

Windows 11 26300, 1920×1080 a 100 Hz, gráficos AMD integrados. Todo el equipo, dos repeticiones por caso:

| GPU (3D) | Sin nada | Desenfoque de Windows | Vidrio (Windows + propia) |
|---|---|---|---|
| Nada se mueve detrás | 1,4 % | 1,0 a 1,5 % | 1,2 a 1,3 % + 0 |
| Una ventana se mueve detrás | 3,3 % | 4,3 a 4,5 % | 4,6 a 5,4 % + 4,1 a 4,8 % |

| Medida del prototipo | Valor |
|---|---|
| CPU con todo quieto | 0 medible |
| CPU con cambios en la ventana de detrás, pero lejos del vidrio | 0,8 a 1,6 % de un núcleo, sin dibujar |
| CPU con una ventana moviéndose | 1 a 3 % de un núcleo |
| CPU con la ola en marcha | 11 a 12 % de un núcleo, a 100 cuadros por segundo |
| GPU por cuadro | 0,4 a 0,6 ms de los 10 disponibles |
| Memoria | 25 a 27 MB; 22 son del dispositivo gráfico propio |
| Atraso al arrastrar rápido (sin la ola) | Mediana 0 px, máximo un cuadro (42 px a unos 1.500 px/s) |
| Texto blanco sobre ventana blanca | Contraste 5,5:1 en el centro |

En total, con una ventana moviéndose, el vidrio suma unos 6 puntos de GPU sobre no tener nada y unos 5
sobre el desenfoque de Windows. Con todo quieto no se distingue de no tener nada.

## Lo que falta cuidar al integrarlo

La cola de cuadros, la CPU de la ola, el límite de 30 y los shaders ya se resolvieron en la
[prueba de la ola](ola.md).

- **Ola y ventana moviéndose a la vez:** el vidrio se atrasa algo más, porque se acumulan cuadros en cola.
  Hay que limitar la cola a uno.
- **CPU de la ola:** 11 a 12 % es mucho para un gesto tan frecuente. Hay que medir qué parte es la espera del
  propio medidor y bajarla.
- **Fondo animado a la vista:** obliga a redibujar a su ritmo. No se midió; debería parecerse al caso de la
  ventana en movimiento. Conviene limitar a 30 cuadros por segundo.
- **Ahorro de energía, batería baja o captura no permitida:** pasar al desenfoque de Windows.
- **Windows anterior a 24H2:** no avisa qué parte cambió, así que dibujaría más.
- **Sin probar:** varias pantallas, escalas distintas de 100 %, ventanas de administrador, video protegido
  (saldrá negro) y juegos a pantalla completa.
- Los shaders deben compilarse con la app y no al abrirla.
