# Diseño de Archipel

Medidas tomadas de la maqueta, en un escritorio de **1440 × 810** a escala 100 %. La
[maqueta interactiva](https://claude.ai/artifact/VhazY5Q9SaQeL93aaacbsD#play-Main) manda si algo no coincide.

![Escritorio con el fondo Archipiélago](../maqueta/escritorio.jpg)

## Distribución

| Pieza | Posición y tamaño |
|---|---|
| Dock | Centrado, a 20 px del borde inferior, 56 px de alto, radio 28 |
| Música | Izquierda 28, abajo 20; 300 × 128. Su base se alinea con la del dock |
| Widgets | Columna de 256 px a 28 px del borde derecho: sistema, semana y pendientes |
| Isla cerrada | 260 × 42, pegada arriba |
| Isla abierta | 460 px de ancho y entre 188 y 194 de alto, según la pestaña |
| Faro | 640 px de ancho, a 90 px del borde inferior |

## Color

1. Reducir el fondo a 64 × 36 píxeles.
2. Agrupar por tono en 18 grupos los píxeles con saturación mayor a 0,30 y luz entre 0,25 y 0,85; gana el de mayor saturación acumulada.
3. **Acento:** ese tono, con saturación entre 50 y 90 % y luz del 79 %.
4. **Tinte de cada panel:** el mismo tono con luz del 12 %. Su opacidad sube de 0,10 a 0,80 hasta que el percentil 90 de lo que hay detrás tenga una luminancia de 0,14 o menos. Así el texto blanco siempre se lee.
5. Si la zona de la fecha es clara (luz mayor a 0,6), la fecha va en oscuro.

## Vidrio

No es vidrio esmerilado: el fondo se distingue y se **dobla** en el borde.

- Desenfoque mínimo: 2 px en widgets, 3 en la isla y 9 en Faro. Saturación del 150 %.
- Refracción solo en el borde (en el dock, los 23,5 px exteriores), con un desplazamiento de hasta 49 px hacia adentro.
- Leve separación de color: rojo × 1, verde × 0,95, azul × 0,90.
- Filo de luz de 1,4 px, más fuerte arriba a la izquierda y abajo a la derecha.

La fórmula completa está en la función `sd` y el shader que la acompaña, en
[`maqueta/Main.dc.html`](../maqueta/Main.dc.html).

## Movimiento

| Efecto | Valores |
|---|---|
| Ola del dock | El ícono bajo el puntero crece 40 % y los separadores 13 %; caída gaussiana de 70 px |
| Borde del dock | Sube hasta 17 px; caída gaussiana de 76 px |
| Resorte de la ola | Rigidez 340, amortiguación 25 |
| Genio | 0,56 s. Primero se curvan los lados y luego la ventana baja al ícono. Se puede invertir a mitad de camino |
| Isla | Se cierra 300 ms después de salir, o 900 ms después de soltar un control fuera. **Nunca durante un arrastre** |

Con «reducir movimiento», no hay ola ni genio.

![Efecto genio a mitad de camino](../maqueta/efecto-genio.jpg)

## Ventanas

- El contenido es el de Windows, sin cambios.
- Un solo filo pegado a la ventana, con el color del fondo, y una sombra suave. La maqueta usa 1,5 px; en la app es
  el borde de Windows, de 1 px a escala 100 % ([por qué](pruebas/bordes.md)).
- **No usar una banda gruesa alrededor:** se probó con 6 px y se descartó.
- La maqueta usa esquinas de 14 px. En la app se conservan las de Windows; el motivo está en el plan.

## Faro y teclado

- La tecla Windows abre Faro; `Ctrl+Esc` conserva el menú Inicio.
- Escribir busca, `>` muestra comandos y `Enter` abre el primer resultado.
