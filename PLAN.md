# Archipel: plan para construir la aplicación

Archipel cambia el aspecto de Windows 11: un dock en vez de la barra de tareas, una isla
arriba, vidrio que toma los colores del fondo y el efecto de Apple al minimizar. Es código
abierto, está escrito en Rust y forma parte de Arkevo.

- **Cómo debe verse:** [`docs/diseno.md`](docs/diseno.md) y la [maqueta interactiva](https://claude.ai/artifact/VhazY5Q9SaQeL93aaacbsD#play-Main)
- **Estado (22 de diciembre de 2026):** etapa 0 terminada; Archipel arranca con identidad propia. En la etapa 1, el vidrio ya está decidido

## Decisión de partida: fork de Muelle

Archipel parte de [Muelle](https://github.com/crafter-station/Muelle) (Rust, licencia MIT)
en su versión **v0.1.48**. Sebastian lo confirmó el 22 de diciembre de 2026. El fork es
[`ArangoMzl/archipel`](https://github.com/ArangoMzl/archipel).

| Pieza de la maqueta | Qué trae Muelle | Qué falta |
|---|---|---|
| Dock con ola | Aumento de íconos, ventanas en vivo, menús de cada app | Que el borde del vidrio también suba |
| Efecto genio | Completo, con velocidad ajustable (`flight.rs`, `genie.rs`) | Ajustar curva y duración |
| Isla | Música, uso de planes de IA y avisos de Claude Code | Pestañas, controles, Engram y cambio de fondo |
| Faro | Buscador y lanzador (`muelle-search`) y captura de la tecla Windows (`winkey.rs`) | Nuestro diseño y los comandos con `>` |
| Vidrio | Desenfoque del sistema y brillos dibujados | Refracción real; Muelle no la tiene |
| Colores según el fondo | Galería de fondos y tema claro u oscuro | Sacar la paleta del fondo |
| Borde de las ventanas | Nada | Todo |
| Widgets del escritorio | Tarjeta del clima | Música, sistema, semana y pendientes |
| Devolver la barra de tareas | Proceso vigilante e instalador | Cambiarle la identidad |

**El costo:** Muelle cambia muy rápido, con 115 cambios en la última semana. Para poder
traer sus mejoras:

1. Lo nuevo va en crates y módulos propios (`archipel-*`); en los archivos de Muelle solo se toca
   lo imprescindible.
2. Los crates `muelle-*` conservan su nombre interno. Se cambia todo lo que ve el usuario o Windows.
3. Se integran versiones publicadas de Muelle, no cada cambio, y solo al cerrar una etapa. Después se
   ejecuta `node scripts/identidad.mjs` y `cargo fmt --all`, que vuelven a poner nuestro nombre.
4. Se conserva su aviso de licencia MIT y se le da crédito en el README.

## Reglas que no se rompen

1. **Las apps no se tocan.** El Explorador y los demás programas siguen siendo los de Windows; solo
   cambia el borde de la ventana.
2. **La barra de tareas siempre vuelve**, al salir, si el programa falla o si se cierra a la fuerza.
3. **Sin código dentro de otros programas por defecto.** Muelle carga una DLL (`muelle-hook`) para
   evitar un parpadeo al minimizar. En Archipel será opcional y vendrá apagada.
4. **En reposo no trabaja:** sin animaciones ni consultas cuando nada cambia.
5. **Accesible:** texto con contraste de 4,5:1 o más, uso con teclado y respeto por «reducir
   movimiento».

## Etapas

Cada etapa termina con algo que se puede usar o decidir.

### Etapa 0. Base propia

- [x] Crear el fork `ArangoMzl/archipel` y dejar Muelle como remoto `upstream`, partiendo de `v0.1.48`
- [x] Instalar pnpm 11
- [x] Compilar y pasar las pruebas de Muelle **antes de cambiar nada**
- [x] Medir memoria, CPU en reposo y tiempo de arranque: es la referencia para todo lo demás
- [x] Cambiar la identidad: ejecutable, clases y mensajes de ventana, mutex, `%APPDATA%\Muelle`, `HKCU\Software\Muelle`, tarea de inicio, `app.muelle.settings` e instalador
- [x] **Apagar el actualizador heredado.** Apunta a las versiones de Muelle y podría reemplazar Archipel por Muelle
- [x] Desactivar los flujos heredados de publicación, winget y firma
- [x] Dejar `muelle-hook` apagado por defecto

**Termina cuando:** Archipel arranca con su nombre, no comparte configuración con Muelle y la barra
de tareas vuelve en tres casos: salir, fallo provocado y «Finalizar tarea».

**Resultado (22 de diciembre de 2026).** Pasan las pruebas de Rust y las 91 de Ajustes, antes y después
del cambio. La barra se comprueba con `scripts/Test-BarraVuelve.ps1`: volvió en 0,5 s al salir, 1,7 s tras
el fallo y 0,4 s con «Finalizar tarea» (simulado cerrando a la fuerza el árbol de procesos).

| Versión *release*, 1920×1080 a 100 Hz | Muelle v0.1.48 (2 medidas) | Archipel 0.0.1 (1 medida) |
|---|---|---|
| Memoria privada: dock + vigilante + búsqueda | 47 y 35 MB | 35 MB |
| CPU del dock en 15 s de reposo | 141 y 63 ms | 16 ms |
| Arranque hasta ver el dock | 356 y 352 ms | 110 ms |

Son pocas medidas y varían con lo que haya abierto: sirven de orden de magnitud, no para decir que
Archipel sea más rápido. El instalador se genera, pero todavía no se ha probado instalar ni desinstalar.

### Etapa 1. Pruebas de riesgo

Tres prototipos pequeños en `spikes/`, antes de invertir en lo demás.

| Prueba | Pregunta | Si no funciona |
|---|---|---|
| Vidrio con refracción | ¿Podemos deformar el fondo con un shader propio sin gastar en reposo? ¿Qué se ve cuando hay una ventana detrás? | Desenfoque del sistema con brillo en el borde |
| Borde del dock en ola | ¿El contorno puede moverse a la velocidad de la pantalla? | Suben solo los íconos |
| Borde de las ventanas | ¿`DWMWA_BORDER_COLOR` funciona en ventanas ajenas, incluidas las de administrador? ¿Vale la pena dibujar el borde en una ventana superpuesta? | Color de borde de Windows, sin degradado |

- [x] **Vidrio con refracción: sí.** Un shader propio dobla en vivo el escritorio y las ventanas que queden
  detrás, incluidos los fondos de Wallpaper Engine. Quieto no gasta nada medible; con una ventana moviéndose
  detrás, suma unos 6 puntos de GPU en este equipo (el desenfoque de Windows suma 1). El desenfoque de Windows queda de respaldo.
  [Video, medidas y pendientes](docs/pruebas/vidrio.md)
- [x] **Borde del dock en ola: sí.** El contorno sube con el puntero dentro del dock real, con los íconos, a 100
  cuadros por segundo. Gasta 3 a 6 % de un núcleo mientras se mueve y suma unos 25 MB de memoria. Queda apagado,
  detrás de `glassRefraction`, hasta la etapa 2. [Video, medidas y pendientes](docs/pruebas/ola.md)
- [x] **Borde de las ventanas: el color de Windows.** Funciona en ventanas ajenas y acompaña sus animaciones. Un filo
  superpuesto se despega al restaurar, así que se descarta. Los programas de administrador rechazan ambos y conservan
  su borde. [Video, comparación y pendientes](docs/pruebas/bordes.md)

**Termina cuando:** cada prueba tiene un video corto, sus mediciones y una decisión escrita aquí.

### Etapa 2. Colores y dock

- [ ] Crate `archipel-theme`: saca el color del fondo y calcula el tinte de cada panel, con pruebas automáticas
- [ ] Actualizar los colores al cambiar el fondo de pantalla
- [ ] Dock en forma de píldora con las medidas de la maqueta, los íconos reales de cada app y sin papelera
- [ ] Ola con el resultado de la etapa 1

**Termina cuando:** se puede usar un día entero como única barra. Sería la **versión 0.1**, de uso personal.

### Etapa 3. Ventanas

- [ ] Borde con el color del fondo en las ventanas normales, y ninguno en pantalla completa
- [ ] Ajustar el efecto genio para que se parezca al de la maqueta
- [ ] Lista de programas excluidos, empezando por los juegos
- [ ] Devolver todo a su estado al salir. Tras un fallo el color se queda puesto: lo limpia el guardián

**Diferencia con la maqueta:** allí las esquinas miden 14 px. En Windows 11 miden unos 8 px y no hay una
forma oficial de agrandarlas. El plan conserva las de Windows, porque recortar ventanas ajenas suele
dañar la sombra y el redimensionado.

**Termina cuando:** funciona con el Explorador, un navegador, la Terminal, una app de administrador y
dos pantallas con distinta escala.

### Etapa 4. Isla

- [ ] Forma cerrada y abierta, con pestañas: música, Claude, Engram, controles y fondo
- [ ] Volumen y brillo sin que la isla se cierre al arrastrar fuera de ella
- [ ] Aviso cuando Claude Code pide permiso; ya viene en Muelle, solo como aviso
- [ ] Investigar si se puede **responder** al permiso desde la isla. Debe mostrar el comando completo y nunca aprobar solo

**Termina cuando:** pasa una prueba que baja el volumen a cero, suelta el ratón fuera y confirma que no se cerró a mitad del gesto.

### Etapa 5. Faro

- [ ] Nuestro diseño sobre `muelle-search`: apps fijadas, búsqueda y comandos con `>`
- [ ] Abrir con la tecla Windows, con opción de desactivarlo
- [ ] `Ctrl+Esc` sigue abriendo el menú Inicio original

**Termina cuando:** abre apps, archivos y ajustes solo con el teclado, y los atajos como `Win+E` siguen intactos.

### Etapa 6. Widgets del escritorio

- [ ] Fecha, música, sistema y semana, siempre detrás de las ventanas
- [ ] Pendientes de record-mind, a través de su servidor local (`127.0.0.1:4545/mcp`)
- [ ] Si record-mind o Engram no están instalados, su parte no aparece

**Termina cuando:** los widgets dejan de actualizarse mientras una ventana los tapa.

### Etapa 7. Publicación

- [ ] Ajustes propios sobre la app de Muelle, en español e inglés
- [ ] Icono propio: hoy el ejecutable y Ajustes usan el de Muelle
- [ ] Instalador, desinstalador limpio y actualizador que apunte a nuestro repositorio, con clave propia (`UPDATES_AVAILABLE` en `App.tsx`)
- [ ] README con crédito a Muelle, capturas y guía para contribuir
- [ ] Ficha en `arkevo/src/data/projects.ts` y página en `archipel.arkevo.pro`
- [ ] Revisar la firma de código; sin ella, Windows mostrará el aviso de SmartScreen

**Termina cuando:** se instala, actualiza y desinstala en un Windows limpio sin dejar rastro.

## Cómo sabremos que es ligero

Se mide siempre en versión *release* y se compara con la referencia de la etapa 0. Las metas son
propuestas; se ajustan cuando haya números reales.

| Medida | Meta inicial |
|---|---|
| CPU en reposo | 0 % sostenido |
| Memoria | No más de 30 MB por encima de Muelle |
| Animaciones | A la frecuencia de la pantalla, sin saltos visibles |

## Decisiones pendientes

1. **Esquinas de las ventanas:** resuelta en la etapa 1. Se usan las de Windows, que el borde sigue sin costo.
2. **Fondos incluidos:** solo imágenes con licencia clara. «Archipiélago» es nuestro; el del personaje
   de anime y el de Windows no pueden ir en el repositorio.
