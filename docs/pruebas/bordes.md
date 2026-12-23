# Prueba: borde de las ventanas

**Decisión (22 de diciembre de 2026): el color de borde de Windows (`DWMWA_BORDER_COLOR`), sin ventana superpuesta.**
Las esquinas también quedan como las de Windows.

Video: [`bordes.mp4`](bordes.mp4), a menos de la mitad de la velocidad y en magenta para que se vea. Código:
`spikes/src/bin/archipel_bordes.rs`.

```powershell
cargo run --release -p spikes --bin archipel_bordes -- color "Descargas" CFC0D6 5
```

## Comparación

| | Borde de Windows | Filo en una ventana superpuesta |
|---|---|---|
| Aspecto | 1 px, un solo color | 1,5 px, con degradado |
| Mover rápido (hasta 47 px por cuadro) | Lo dibuja Windows con la ventana | Pegado en todos los cuadros medidos |
| Redimensionar | 63 % de cuadros pegado al contenido | 58 %. En ambos, el retraso es de la app al repintarse |
| Minimizar y restaurar | Acompaña la animación | **Desaparece al minimizar y deja un marco vacío al restaurar** |
| Programas de administrador | Rechazado (`0x80070006`) | Rechazado («Acceso denegado» al colocarlo encima) |
| Costo | Una llamada por ventana, menos de 0,3 ms | 0 en reposo, 1 % de un núcleo al mover |
| Riesgos | El color queda puesto si Archipel cae | Orden entre ventanas, menús, escritorios virtuales |

Probado a 100 % de escala con el Explorador, Edge, una ventana sencilla y el Administrador de tareas.

El filo gana 0,5 px y un degradado que casi no se nota, y a cambio se despega en un gesto de todos los días.

## Lo que falta cuidar en la etapa 3

- **Devolver el color:** al salir basta con pedir el valor por defecto, y funciona. Tras un fallo el color se queda,
  así que debe limpiarlo el mismo guardián que devuelve la barra de tareas.
- **Programas con color propio:** al volver al valor por defecto perderían el suyo. Falta ver si alguno lo usa.
- **Programas de administrador:** conservan el borde de Windows. Archipel no pedirá permisos de administrador solo
  por esto.
- **Sin probar:** la Terminal, otras escalas, varias pantallas y si alguna app borra el color por su cuenta.
