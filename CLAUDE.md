# Archipel

Personalización de Windows 11 en Rust (dock, isla, vidrio), parte de Arkevo. Responde en español.

- Antes de trabajar, lee `PLAN.md` (etapas y decisiones) y `docs/diseno.md` (medidas). Marca las casillas del plan al terminar y verificar cada punto.
- Las apps de Windows no se rediseñan: solo cambia el borde de sus ventanas.
- La barra de tareas tiene que volver siempre. Prueba salir, fallo y «Finalizar tarea» tras tocar el arranque o el cierre.
- Nada de inyectar código en otros procesos por defecto.
- El código nuevo va en crates o módulos `archipel-*`; toca lo mínimo en los archivos heredados de Muelle para poder integrar sus versiones.
- `maqueta/Main.dc.html` es una referencia visual y no abre sola. La maqueta viva es el artifact enlazado en `PLAN.md`; Sebastian la edita a mano, así que lee la versión actual antes de cambiarla.
