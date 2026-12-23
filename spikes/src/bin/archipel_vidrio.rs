//! Etapa 1 de Archipel: ¿se puede deformar lo que hay detrás del dock con un
//! shader propio, sin gastar en reposo?
//!
//! Dibuja la píldora del dock sobre el escritorio durante unos segundos y al
//! salir imprime cuánto costó. No recibe clics ni toca la barra de tareas.
//!
//! Uso: `archipel_vidrio [modo] [segundos] [ola]`
//! - `fondo`: solo el archivo del fondo de pantalla. Con una ventana o un fondo
//!   animado detrás, miente.
//! - `ventanas`: el escritorio y cada ventana que quede detrás del vidrio.
//! - `escritorio`: solo el escritorio, para probarlo con ventanas encima.
//! - `monitor`: toda la pantalla; el vidrio desaparece de las capturas.
//! - `ola`: mueve el borde sin parar, para medir el peor caso.

use std::{
    cell::Cell,
    ffi::c_void,
    mem::{size_of, zeroed},
    path::PathBuf,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail};
use windows::{
    Foundation::TypedEventHandler,
    Graphics::{
        Capture::{
            Direct3D11CaptureFrame, Direct3D11CaptureFramePool, GraphicsCaptureDirtyRegionMode,
            GraphicsCaptureItem, GraphicsCaptureSession,
        },
        DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat},
        SizeInt32,
    },
    Win32::{
        Foundation::{FILETIME, GENERIC_READ, HMODULE, HWND, LPARAM, LRESULT, RECT, WPARAM},
        Graphics::{
            Direct3D::{
                D3D_DRIVER_TYPE_HARDWARE, D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP,
                Fxc::{D3DCOMPILE_OPTIMIZATION_LEVEL3, D3DCompile},
                ID3DBlob,
            },
            Direct3D11::*,
            DirectComposition::{
                DCompositionCreateDevice, IDCompositionDevice, IDCompositionTarget,
                IDCompositionVisual,
            },
            Dwm::{DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute},
            Dxgi::{Common::*, *},
            Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromWindow},
            Imaging::{
                CLSID_WICImagingFactory, GUID_WICPixelFormat32bppBGRA, IWICImagingFactory,
                WICBitmapDitherTypeNone, WICBitmapPaletteTypeCustom,
                WICDecodeMetadataCacheOnDemand,
            },
        },
        System::{
            Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
            LibraryLoader::GetModuleHandleW,
            Performance::QueryPerformanceCounter,
            ProcessStatus::{
                GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
            },
            Threading::{GetCurrentProcess, GetProcessTimes},
            WinRT::{
                Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess},
                Graphics::Capture::IGraphicsCaptureItemInterop,
                RO_INIT_MULTITHREADED, RoInitialize,
            },
        },
        UI::{
            Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent},
            HiDpi::{
                DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForSystem,
                SetProcessDpiAwarenessContext,
            },
            WindowsAndMessaging::*,
        },
    },
    core::{BOOL, HSTRING, Interface, PCSTR, factory, s, w},
};

const SHADER: &str = include_str!("../../../crates/archipel-vidrio/shaders/vidrio.hlsl");
/// Aire alrededor de la píldora, en puntos: sombra, ola y muestras del borde.
const AIRE: [f32; 4] = [44.0, 40.0, 44.0, 40.0];
const ANCHO: f32 = 706.0;
const ALTO: f32 = 56.0;
const LLEGA_CUADRO: u32 = WM_APP + 1;

thread_local! {
    /// Alguna ventana cambió de sitio, de orden o de estado.
    static VENTANAS: Cell<bool> = const { Cell::new(true) };
    static AVISOS: Cell<u32> = const { Cell::new(0) };
}

#[derive(Clone, Copy, PartialEq)]
enum Modo {
    Fondo,
    Ventanas,
    Escritorio,
    Monitor,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Datos {
    destino: [f32; 4],
    lienzo: [f32; 4],
    recorte: [f32; 4],
    forma: [f32; 4],
    ola: [f32; 4],
    tinta: [f32; 4],
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let modo = match args.first().map(String::as_str) {
        Some("fondo") => Modo::Fondo,
        Some("monitor") => Modo::Monitor,
        Some("escritorio") => Modo::Escritorio,
        None | Some("ventanas") => Modo::Ventanas,
        Some(otro) => bail!("modo desconocido: {otro}"),
    };
    let segundos = args.get(1).and_then(|v| v.parse().ok()).unwrap_or(10.0);
    let ola = args.iter().any(|a| a == "ola");
    // SAFETY: Programa de un solo hilo de interfaz; cada recurso vive hasta el
    // final y las llamadas reciben búferes propios del tamaño declarado.
    unsafe { ejecutar(modo, Duration::from_secs_f32(segundos), ola) }
}

/// Una imagen detrás del vidrio: una ventana o el monitor, siempre al día.
struct Captura {
    ventana: HWND,
    zona: RECT,
    pool: Direct3D11CaptureFramePool,
    sesion: GraphicsCaptureSession,
    medida: SizeInt32,
    /// Se guarda para poder mover la ventana sin pedir otra imagen.
    cuadro: Option<(Direct3D11CaptureFrame, ID3D11ShaderResourceView)>,
}

impl Drop for Captura {
    fn drop(&mut self) {
        let _ = self.sesion.Close();
        let _ = self.pool.Close();
    }
}

struct Vidrio {
    modo: Modo,
    d3d: ID3D11Device,
    ctx: ID3D11DeviceContext,
    winrt: IDirect3DDevice,
    ventana: HWND,
    marco: RECT,
    pantalla: RECT,
    escala: f32,
    swap: IDXGISwapChain1,
    /// D3D11 apunta siempre al búfer que toca: basta crearla una vez.
    salida: ID3D11RenderTargetView,
    escena: (ID3D11RenderTargetView, ID3D11ShaderResourceView),
    fondo: Option<(ID3D11ShaderResourceView, [f32; 2])>,
    constantes: ID3D11Buffer,
    ps_capa: ID3D11PixelShader,
    ps_vidrio: ID3D11PixelShader,
    mezcla: ID3D11BlendState,
    /// De arriba abajo, como las devuelve Windows.
    capas: Vec<Captura>,
    _comp: (
        IDCompositionDevice,
        IDCompositionTarget,
        IDCompositionVisual,
    ),
}

unsafe fn ejecutar(modo: Modo, dura: Duration, ola: bool) -> Result<()> {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        RoInitialize(RO_INIT_MULTITHREADED)?;
        let mut v = Vidrio::nuevo(modo)?;
        let vigila = matches!(modo, Modo::Ventanas | Modo::Escritorio);
        let ganchos = if vigila { vigilar() } else { Vec::new() };
        if modo == Modo::Monitor {
            SetWindowDisplayAffinity(v.ventana, WDA_EXCLUDEFROMCAPTURE)?;
            let monitor = MonitorFromWindow(v.ventana, MONITOR_DEFAULTTOPRIMARY);
            let interop = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
            let captura = v.capturar(
                &interop.CreateForMonitor(monitor)?,
                HWND::default(),
                v.pantalla,
            )?;
            v.capas.push(captura);
        }

        let inicio = Instant::now();
        let (mut dibujados, mut recibidos, mut revisiones) = (0u32, 0u32, 0u32);
        let (mut retrasos, mut gpu) = (Vec::new(), Vec::new());
        let mut pendiente = true;
        // El arranque se cuenta aparte: lo que importa es el costo de quedarse.
        let mut base = None;
        while inicio.elapsed() < dura {
            if base.is_none() && inicio.elapsed() > Duration::from_secs(2) {
                base = Some((Instant::now(), cpu_ms(), dibujados, recibidos, AVISOS.get()));
            }
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                if msg.message == LLEGA_CUADRO {
                    let (llegan, retraso) = v.recibir()?;
                    recibidos += llegan;
                    if let Some(retraso) = retraso {
                        retrasos.push(retraso);
                        pendiente = true;
                    }
                } else {
                    DispatchMessageW(&msg);
                }
            }
            if vigila && VENTANAS.take() {
                revisiones += 1;
                pendiente |= v.revisar_ventanas()?;
            }
            if pendiente || ola {
                let t = inicio.elapsed().as_secs_f32();
                let onda = if ola {
                    [ANCHO * (0.5 + 0.4 * (t * 1.3).sin()), 17.0]
                } else {
                    [ANCHO * 0.5, 0.0]
                };
                gpu.extend(v.dibujar(onda, dibujados % 25 == 5)?);
                dibujados += 1;
                pendiente = false;
                continue;
            }
            let queda = dura.saturating_sub(inicio.elapsed()).as_millis() as u32;
            let espera = if base.is_none() {
                queda.min(200)
            } else {
                queda
            };
            MsgWaitForMultipleObjects(None, false, espera, QS_ALLINPUT);
        }

        if let Some((desde, cpu, d0, r0, a0)) = base {
            let s = desde.elapsed().as_secs_f64();
            println!("medido durante {s:.1} s");
            println!(
                "  cpu del proceso: {:.2} ms por segundo",
                (cpu_ms() - cpu) / s
            );
            println!(
                "  por segundo: {:.1} dibujos, {:.1} imágenes recibidas, {:.1} avisos de ventanas",
                f64::from(dibujados - d0) / s,
                f64::from(recibidos - r0) / s,
                f64::from(AVISOS.get() - a0) / s
            );
        }
        println!("  memoria privada: {:.1} MB", memoria_mb());
        println!(
            "  capas al terminar: {}, revisiones: {revisiones}",
            v.capas.len()
        );
        println!("  gpu por dibujo: {}", resumen(&mut gpu));
        println!(
            "  la imagen llega antes de verse en pantalla: {}",
            resumen(&mut retrasos)
        );
        for gancho in ganchos {
            let _ = UnhookWinEvent(gancho);
        }
        v.capas.clear();
        DestroyWindow(v.ventana)?;
        Ok(())
    }
}

fn resumen(ms: &mut [f64]) -> String {
    if ms.is_empty() {
        return "sin datos".into();
    }
    ms.sort_by(f64::total_cmp);
    let p95 = ms[(ms.len() - 1) * 95 / 100];
    format!(
        "mediana {:.2} ms, p95 {p95:.2} ms ({})",
        ms[ms.len() / 2],
        ms.len()
    )
}

impl Vidrio {
    unsafe fn nuevo(modo: Modo) -> Result<Self> {
        unsafe {
            let en_blanco = memoria_mb();
            let escala = GetDpiForSystem() as f32 / 96.0;
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            let monitor = MonitorFromWindow(HWND::default(), MONITOR_DEFAULTTOPRIMARY);
            GetMonitorInfoW(monitor, &mut info).ok()?;
            let px = |v: f32| (v * escala).round() as i32;
            let (ancho, alto) = (px(ANCHO + AIRE[0] + AIRE[2]), px(ALTO + AIRE[1] + AIRE[3]));
            let left = (info.rcMonitor.left + info.rcMonitor.right - ancho) / 2;
            let top = info.rcWork.bottom - px(20.0 - AIRE[3]) - alto;
            let marco = RECT {
                left,
                top,
                right: left + ancho,
                bottom: top + alto,
            };

            let modulo = GetModuleHandleW(None)?;
            let clase = WNDCLASSW {
                lpfnWndProc: Some(wndproc),
                hInstance: modulo.into(),
                lpszClassName: w!("ArchipelVidrioPrueba"),
                ..Default::default()
            };
            RegisterClassW(&clase);
            let ventana = CreateWindowExW(
                WS_EX_TOPMOST
                    | WS_EX_NOACTIVATE
                    | WS_EX_TOOLWINDOW
                    | WS_EX_NOREDIRECTIONBITMAP
                    | WS_EX_LAYERED
                    | WS_EX_TRANSPARENT,
                clase.lpszClassName,
                w!("Vidrio de prueba"),
                WS_POPUP,
                left,
                top,
                ancho,
                alto,
                None,
                None,
                Some(modulo.into()),
                None,
            )?;

            let (mut d3d, mut ctx) = (None, None);
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut d3d),
                None,
                Some(&mut ctx),
            )?;
            let d3d: ID3D11Device = d3d.context("sin dispositivo D3D11")?;
            let ctx: ID3D11DeviceContext = ctx.context("sin contexto D3D11")?;
            let con_d3d = memoria_mb();
            // Las capturas llegan por otro hilo y comparten el dispositivo.
            let _ = ctx
                .cast::<ID3D11Multithread>()?
                .SetMultithreadProtected(true);
            let dxgi: IDXGIDevice = d3d.cast()?;
            let winrt = CreateDirect3D11DeviceFromDXGIDevice(&dxgi)?.cast()?;

            let fabrica: IDXGIFactory2 = dxgi.GetAdapter()?.GetParent()?;
            let swap = fabrica.CreateSwapChainForComposition(
                &d3d,
                &DXGI_SWAP_CHAIN_DESC1 {
                    Width: ancho as u32,
                    Height: alto as u32,
                    Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    SampleDesc: DXGI_SAMPLE_DESC {
                        Count: 1,
                        Quality: 0,
                    },
                    BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                    // Con dos, la GPU espera a que la pantalla suelte uno.
                    BufferCount: 3,
                    Scaling: DXGI_SCALING_STRETCH,
                    SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                    AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
                    ..Default::default()
                },
                None,
            )?;
            let dcomp: IDCompositionDevice = DCompositionCreateDevice(&dxgi)?;
            let destino = dcomp.CreateTargetForHwnd(ventana, true)?;
            let visual = dcomp.CreateVisual()?;
            visual.SetContent(&swap)?;
            destino.SetRoot(&visual)?;
            dcomp.Commit()?;

            let escena = {
                let desc = textura(ancho as u32, alto as u32, 0);
                let mut t = None;
                d3d.CreateTexture2D(&desc, None, Some(&mut t))?;
                let t: ID3D11Texture2D = t.context("sin escena")?;
                let (mut rtv, mut srv) = (None, None);
                d3d.CreateRenderTargetView(&t, None, Some(&mut rtv))?;
                d3d.CreateShaderResourceView(&t, None, Some(&mut srv))?;
                (rtv.context("rtv")?, srv.context("srv")?)
            };

            let con_lienzo = memoria_mb();
            let mut salida = None;
            let buffer: ID3D11Texture2D = swap.GetBuffer(0)?;
            d3d.CreateRenderTargetView(&buffer, None, Some(&mut salida))?;
            let mut constantes = None;
            d3d.CreateBuffer(
                &D3D11_BUFFER_DESC {
                    ByteWidth: size_of::<Datos>() as u32,
                    Usage: D3D11_USAGE_DEFAULT,
                    BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                    ..Default::default()
                },
                None,
                Some(&mut constantes),
            )?;
            let mut vs = None;
            d3d.CreateVertexShader(&compilar(s!("vs"), s!("vs_5_0"))?, None, Some(&mut vs))?;
            let (mut ps_capa, mut ps_vidrio) = (None, None);
            let codigo = compilar(s!("ps_capa"), s!("ps_5_0"))?;
            d3d.CreatePixelShader(&codigo, None, Some(&mut ps_capa))?;
            let codigo = compilar(s!("ps_vidrio"), s!("ps_5_0"))?;
            d3d.CreatePixelShader(&codigo, None, Some(&mut ps_vidrio))?;

            let con_shaders = memoria_mb();
            let mut mezcla = None;
            let mut desc = D3D11_BLEND_DESC::default();
            desc.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC {
                BlendEnable: true.into(),
                SrcBlend: D3D11_BLEND_ONE,
                DestBlend: D3D11_BLEND_INV_SRC_ALPHA,
                BlendOp: D3D11_BLEND_OP_ADD,
                SrcBlendAlpha: D3D11_BLEND_ONE,
                DestBlendAlpha: D3D11_BLEND_INV_SRC_ALPHA,
                BlendOpAlpha: D3D11_BLEND_OP_ADD,
                RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8,
            };
            d3d.CreateBlendState(&desc, Some(&mut mezcla))?;
            let mut lineal = None;
            d3d.CreateSamplerState(
                &D3D11_SAMPLER_DESC {
                    Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
                    AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                    AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                    AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                    MaxLOD: D3D11_FLOAT32_MAX,
                    ..Default::default()
                },
                Some(&mut lineal),
            )?;

            ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
            ctx.VSSetShader(vs.as_ref(), None);
            ctx.PSSetSamplers(0, Some(&[lineal]));
            ctx.VSSetConstantBuffers(0, Some(&[constantes.clone()]));
            ctx.PSSetConstantBuffers(0, Some(&[constantes.clone()]));
            ctx.RSSetViewports(Some(&[D3D11_VIEWPORT {
                Width: ancho as f32,
                Height: alto as f32,
                MaxDepth: 1.0,
                ..Default::default()
            }]));
            // Los demás modos ven el escritorio de verdad y no necesitan el archivo.
            let fondo = if modo == Modo::Fondo {
                Some(cargar_fondo(&d3d, &ctx).context("no se pudo leer el fondo de pantalla")?)
            } else {
                None
            };
            println!(
                "  memoria en MB: {en_blanco:.0} al abrir, {con_d3d:.0} con D3D11, {con_lienzo:.0} con lienzo, {con_shaders:.0} con shaders, {:.0} con fondo",
                memoria_mb()
            );
            let _ = ShowWindow(ventana, SW_SHOWNOACTIVATE);
            Ok(Self {
                modo,
                d3d,
                ctx,
                winrt,
                ventana,
                marco,
                pantalla: info.rcMonitor,
                escala,
                swap,
                salida: salida.context("salida")?,
                escena,
                fondo,
                constantes: constantes.context("constantes")?,
                ps_capa: ps_capa.context("ps_capa")?,
                ps_vidrio: ps_vidrio.context("ps_vidrio")?,
                mezcla: mezcla.context("mezcla")?,
                capas: Vec::new(),
                _comp: (dcomp, destino, visual),
            })
        }
    }

    unsafe fn capturar(
        &self,
        item: &GraphicsCaptureItem,
        ventana: HWND,
        zona: RECT,
    ) -> Result<Captura> {
        let medida = item.Size()?;
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
            &self.winrt,
            DirectXPixelFormat::B8G8R8A8UIntNormalized,
            2,
            medida,
        )?;
        let aviso = self.ventana.0 as isize;
        pool.FrameArrived(&TypedEventHandler::new(move |_, _| {
            // SAFETY: Solo publica un mensaje; una ventana cerrada da error.
            let _ = unsafe {
                PostMessageW(
                    Some(HWND(aviso as *mut c_void)),
                    LLEGA_CUADRO,
                    WPARAM(0),
                    LPARAM(0),
                )
            };
            Ok(())
        }))?;
        let sesion = pool.CreateCaptureSession(item)?;
        sesion.SetIsCursorCaptureEnabled(false)?;
        // Sin esto, Windows dibuja un marco amarillo alrededor de lo capturado.
        if let Err(error) = sesion.SetIsBorderRequired(false) {
            println!("  Windows no deja quitar el marco de captura: {error}");
        }
        // Windows 11 24H2: cada imagen dice qué partes cambiaron.
        let _ = sesion.SetDirtyRegionMode(GraphicsCaptureDirtyRegionMode::ReportOnly);
        sesion.StartCapture()?;
        Ok(Captura {
            ventana,
            zona,
            pool,
            sesion,
            medida,
            cuadro: None,
        })
    }

    /// Recoge las imágenes nuevas. Devuelve cuántas llegaron y, si alguna cambia
    /// lo que se ve por el vidrio, con cuántos milisegundos de ventaja llegó.
    unsafe fn recibir(&mut self) -> Result<(u32, Option<f64>)> {
        unsafe {
            let (mut llegan, mut retraso) = (0, None);
            let mirada = self.mirada();
            for capa in &mut self.capas {
                let mut ultimo = None;
                let mut toca = capa.cuadro.is_none();
                while let Ok(cuadro) = capa.pool.TryGetNextFrame() {
                    llegan += 1;
                    toca |= cambia(&cuadro, capa.zona, mirada);
                    ultimo = Some(cuadro);
                }
                let Some(cuadro) = ultimo else { continue };
                let medida = cuadro.ContentSize()?;
                let mut ahora = 0;
                QueryPerformanceCounter(&mut ahora)?;
                // Este contador va a 10 MHz, igual que SystemRelativeTime.
                let antes = cuadro.SystemRelativeTime()?.Duration - ahora;
                if toca {
                    retraso = Some(antes as f64 / 10_000.0);
                }
                let t: ID3D11Texture2D = cuadro
                    .Surface()?
                    .cast::<IDirect3DDxgiInterfaceAccess>()?
                    .GetInterface()?;
                let mut srv = None;
                self.d3d
                    .CreateShaderResourceView(&t, None, Some(&mut srv))?;
                capa.cuadro = Some((cuadro, srv.context("srv de captura")?));
                if medida != capa.medida {
                    capa.medida = medida;
                    capa.pool.Recreate(
                        &self.winrt,
                        DirectXPixelFormat::B8G8R8A8UIntNormalized,
                        2,
                        medida,
                    )?;
                }
            }
            Ok((llegan, retraso))
        }
    }

    /// Busca qué ventanas quedan detrás del vidrio. Devuelve si algo cambió.
    unsafe fn revisar_ventanas(&mut self) -> Result<bool> {
        unsafe {
            let detras = ventanas_detras(self.ventana, self.mirada(), self.modo);
            let iguales = detras.len() == self.capas.len()
                && detras
                    .iter()
                    .zip(&self.capas)
                    .all(|(a, b)| a.0 == b.ventana && a.1 == b.zona);
            if iguales {
                return Ok(false);
            }
            let mut antes = std::mem::take(&mut self.capas);
            for (ventana, zona) in detras {
                if let Some(i) = antes.iter().position(|c| c.ventana == ventana) {
                    let mut capa = antes.swap_remove(i);
                    capa.zona = zona;
                    self.capas.push(capa);
                    continue;
                }
                let interop = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
                // Algunas ventanas no se dejan capturar: se ve lo que tengan detrás.
                match interop
                    .CreateForWindow(ventana)
                    .map_err(anyhow::Error::from)
                    .and_then(|item| self.capturar(&item, ventana, zona))
                {
                    Ok(capa) => self.capas.push(capa),
                    Err(error) => println!("  no se pudo capturar una ventana: {error}"),
                }
            }
            Ok(true)
        }
    }

    unsafe fn capa(&self, srv: &ID3D11ShaderResourceView, zona: [f32; 4], recorte: [f32; 4]) {
        unsafe {
            let datos = Datos {
                destino: zona,
                lienzo: self.lienzo(),
                recorte,
                ..Default::default()
            };
            self.ctx
                .UpdateSubresource(&self.constantes, 0, None, (&raw const datos).cast(), 0, 0);
            self.ctx.PSSetShaderResources(0, Some(&[Some(srv.clone())]));
            self.ctx.Draw(4, 0);
        }
    }

    /// Lo único que el shader lee de la pantalla: la píldora y su desenfoque. La
    /// refracción mira hacia adentro y la sombra no necesita el fondo.
    fn mirada(&self) -> RECT {
        let px = |v: f32| (v * self.escala).round() as i32;
        RECT {
            left: self.marco.left + px(AIRE[0] - 3.0),
            top: self.marco.top + px(AIRE[1] - 3.0),
            right: self.marco.right - px(AIRE[2] - 3.0),
            bottom: self.marco.bottom - px(AIRE[3] - 3.0),
        }
    }

    fn lienzo(&self) -> [f32; 4] {
        let (w, h) = (
            self.marco.right - self.marco.left,
            self.marco.bottom - self.marco.top,
        );
        [w as f32, h as f32, self.escala, 0.0]
    }

    /// Dibuja un cuadro; con `medir`, espera a la GPU y devuelve cuánto tardó.
    unsafe fn dibujar(&self, onda: [f32; 2], medir: bool) -> Result<Option<f64>> {
        unsafe {
            let ctx = &self.ctx;
            let reloj = if medir {
                Some(Reloj::empezar(&self.d3d, ctx)?)
            } else {
                None
            };
            let [w, h, ..] = self.lienzo();
            let dx = |x: i32| (x - self.marco.left) as f32;
            let dy = |y: i32| (y - self.marco.top) as f32;

            // 1. Lo que hay detrás: el fondo y las ventanas, de abajo arriba.
            ctx.PSSetShaderResources(0, Some(&[None]));
            ctx.OMSetRenderTargets(Some(&[Some(self.escena.0.clone())]), None);
            ctx.OMSetBlendState(&self.mezcla, None, u32::MAX);
            ctx.PSSetShader(&self.ps_capa, None);
            ctx.ClearRenderTargetView(&self.escena.0, &[0.0, 0.0, 0.0, 1.0]);
            if let Some((srv, [iw, ih])) = &self.fondo {
                let p = self.pantalla;
                let (pw, ph) = ((p.right - p.left) as f32, (p.bottom - p.top) as f32);
                let k = (pw / iw).max(ph / ih);
                let (fw, fh) = (iw * k, ih * k);
                let (x, y) = (dx(p.left) + (pw - fw) / 2.0, dy(p.top) + (ph - fh) / 2.0);
                self.capa(srv, [x, y, fw, fh], [0.0, 0.0, 1.0, 1.0]);
            }
            for capa in self.capas.iter().rev() {
                let Some((_, srv)) = &capa.cuadro else {
                    continue;
                };
                let z = capa.zona;
                let zona = [
                    dx(z.left),
                    dy(z.top),
                    (z.right - z.left) as f32,
                    (z.bottom - z.top) as f32,
                ];
                self.capa(srv, zona, [0.0, 0.0, 1.0, 1.0]);
            }

            // 2. El vidrio, que lee esa escena.
            ctx.OMSetRenderTargets(Some(&[Some(self.salida.clone())]), None);
            ctx.GenerateMips(&self.escena.1);
            ctx.OMSetBlendState(None, None, u32::MAX);
            let datos = Datos {
                destino: [0.0, 0.0, w, h],
                lienzo: self.lienzo(),
                recorte: [0.0, 0.0, 1.0, 1.0],
                forma: [AIRE[0], AIRE[0] + ANCHO, AIRE[1], AIRE[1] + ALTO],
                ola: [AIRE[0] + onda[0], onda[1], 76.0, 28.0],
                tinta: [0.13, 0.09, 0.17, 0.10],
            };
            ctx.UpdateSubresource(&self.constantes, 0, None, (&raw const datos).cast(), 0, 0);
            ctx.PSSetShaderResources(0, Some(&[Some(self.escena.1.clone())]));
            ctx.PSSetShader(&self.ps_vidrio, None);
            ctx.Draw(4, 0);
            let tiempo = match reloj {
                Some(reloj) => reloj.terminar(ctx)?,
                None => None,
            };
            self.swap.Present(1, DXGI_PRESENT(0)).ok()?;
            Ok(tiempo)
        }
    }
}

/// Mide en la propia GPU cuánto tarda un dibujo.
struct Reloj([ID3D11Query; 3]);

impl Reloj {
    unsafe fn empezar(d3d: &ID3D11Device, ctx: &ID3D11DeviceContext) -> Result<Self> {
        unsafe {
            let crear = |tipo| -> Result<ID3D11Query> {
                let mut q = None;
                d3d.CreateQuery(
                    &D3D11_QUERY_DESC {
                        Query: tipo,
                        MiscFlags: 0,
                    },
                    Some(&mut q),
                )?;
                q.context("consulta de tiempo")
            };
            let q = [
                crear(D3D11_QUERY_TIMESTAMP_DISJOINT)?,
                crear(D3D11_QUERY_TIMESTAMP)?,
                crear(D3D11_QUERY_TIMESTAMP)?,
            ];
            ctx.Begin(&q[0]);
            ctx.End(&q[1]);
            Ok(Self(q))
        }
    }

    unsafe fn terminar(self, ctx: &ID3D11DeviceContext) -> Result<Option<f64>> {
        unsafe fn leer<T: Default>(ctx: &ID3D11DeviceContext, q: &ID3D11Query) -> Result<T> {
            unsafe {
                let mut dato = T::default();
                let limite = Instant::now() + Duration::from_millis(500);
                // GetData devuelve S_FALSE, que aquí cuenta como éxito: se
                // repite hasta que el reloj escriba algo.
                loop {
                    let hr = (Interface::vtable(ctx).GetData)(
                        Interface::as_raw(ctx),
                        Interface::as_raw(q),
                        (&raw mut dato).cast(),
                        size_of::<T>() as u32,
                        0,
                    );
                    hr.ok()?;
                    if hr.0 == 0 {
                        return Ok(dato);
                    }
                    if Instant::now() > limite {
                        bail!("la GPU no respondió");
                    }
                    std::thread::yield_now();
                }
            }
        }
        unsafe {
            ctx.End(&self.0[2]);
            ctx.End(&self.0[0]);
            let base: D3D11_QUERY_DATA_TIMESTAMP_DISJOINT = leer(ctx, &self.0[0])?;
            let (a, b): (u64, u64) = (leer(ctx, &self.0[1])?, leer(ctx, &self.0[2])?);
            Ok((!base.Disjoint.as_bool())
                .then(|| b.saturating_sub(a) as f64 * 1000.0 / base.Frequency as f64))
        }
    }
}

fn textura(w: u32, h: u32, niveles: u32) -> D3D11_TEXTURE2D_DESC {
    D3D11_TEXTURE2D_DESC {
        Width: w,
        Height: h,
        MipLevels: niveles,
        ArraySize: 1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0) as u32,
        MiscFlags: D3D11_RESOURCE_MISC_GENERATE_MIPS.0 as u32,
        ..Default::default()
    }
}

unsafe fn compilar(entrada: PCSTR, perfil: PCSTR) -> Result<Vec<u8>> {
    unsafe {
        let (mut codigo, mut errores): (Option<ID3DBlob>, Option<ID3DBlob>) = (None, None);
        let bytes = |b: &ID3DBlob| {
            std::slice::from_raw_parts(b.GetBufferPointer().cast::<u8>(), b.GetBufferSize())
                .to_vec()
        };
        let r = D3DCompile(
            SHADER.as_ptr().cast(),
            SHADER.len(),
            s!("vidrio.hlsl"),
            None,
            None,
            entrada,
            perfil,
            D3DCOMPILE_OPTIMIZATION_LEVEL3,
            0,
            &mut codigo,
            Some(&mut errores),
        );
        if let Err(error) = r {
            let detalle = errores.as_ref().map(bytes).unwrap_or_default();
            bail!("shader: {error}\n{}", String::from_utf8_lossy(&detalle));
        }
        codigo.as_ref().map(bytes).context("shader vacío")
    }
}

/// La imagen del fondo de pantalla y su tamaño original.
unsafe fn cargar_fondo(
    d3d: &ID3D11Device,
    ctx: &ID3D11DeviceContext,
) -> Result<(ID3D11ShaderResourceView, [f32; 2])> {
    unsafe {
        let mut ruta = [0u16; 1024];
        SystemParametersInfoW(
            SPI_GETDESKWALLPAPER,
            ruta.len() as u32,
            Some(ruta.as_mut_ptr().cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )?;
        // Con Wallpaper Engine o tras desinstalar una app, esa ruta puede no existir.
        let mut ruta = PathBuf::from(String::from_utf16_lossy(&ruta).trim_end_matches('\0'));
        if !ruta.is_file() {
            ruta = PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default())
                .join(r"Microsoft\Windows\Themes\TranscodedWallpaper");
        }
        let ruta = HSTRING::from(ruta.as_os_str());
        let wic: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let lector = wic.CreateDecoderFromFilename(
            &ruta,
            None,
            GENERIC_READ,
            WICDecodeMetadataCacheOnDemand,
        )?;
        let conv = wic.CreateFormatConverter()?;
        conv.Initialize(
            &lector.GetFrame(0)?,
            &GUID_WICPixelFormat32bppBGRA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeCustom,
        )?;
        let (mut w, mut h) = (0, 0);
        conv.GetSize(&mut w, &mut h)?;
        let mut pixeles = vec![0u8; w as usize * h as usize * 4];
        conv.CopyPixels(std::ptr::null(), w * 4, &mut pixeles)?;
        let mut t = None;
        d3d.CreateTexture2D(&textura(w, h, 0), None, Some(&mut t))?;
        let t: ID3D11Texture2D = t.context("fondo")?;
        ctx.UpdateSubresource(&t, 0, None, pixeles.as_ptr().cast(), w * 4, 0);
        let mut srv = None;
        d3d.CreateShaderResourceView(&t, None, Some(&mut srv))?;
        let srv: ID3D11ShaderResourceView = srv.context("fondo")?;
        ctx.GenerateMips(&srv);
        Ok((srv, [w as f32, h as f32]))
    }
}

/// Si la imagen trae cambios en lo que se ve por el vidrio.
fn cambia(cuadro: &Direct3D11CaptureFrame, zona: RECT, mirada: RECT) -> bool {
    let Ok(partes) = cuadro.DirtyRegions() else {
        return true;
    };
    partes.into_iter().any(|p| {
        let (x, y) = (zona.left + p.X, zona.top + p.Y);
        x < mirada.right
            && x + p.Width > mirada.left
            && y < mirada.bottom
            && y + p.Height > mirada.top
    })
}

/// Las ventanas que tocan `marco`, de arriba abajo, hasta la primera que lo tapa.
unsafe fn ventanas_detras(propia: HWND, marco: RECT, modo: Modo) -> Vec<(HWND, RECT)> {
    struct Busca {
        modo: Modo,
        propia: HWND,
        marco: RECT,
        lista: Vec<(HWND, RECT)>,
    }
    unsafe extern "system" fn una(ventana: HWND, dato: LPARAM) -> BOOL {
        // SAFETY: `dato` es el `Busca` de abajo, vivo durante EnumWindows.
        unsafe {
            let b = &mut *(dato.0 as *mut Busca);
            if ventana == b.propia
                || !IsWindowVisible(ventana).as_bool()
                || IsIconic(ventana).as_bool()
            {
                return true.into();
            }
            let mut oculta = 0u32;
            let _ = DwmGetWindowAttribute(ventana, DWMWA_CLOAKED, (&raw mut oculta).cast(), 4);
            let estilo = GetWindowLongPtrW(ventana, GWL_EXSTYLE) as u32;
            let fantasma = WS_EX_TRANSPARENT.0 | WS_EX_LAYERED.0;
            let mut nombre = [0u16; 32];
            let n = GetClassNameW(ventana, &mut nombre) as usize;
            let nombre = String::from_utf16_lossy(&nombre[..n]);
            if oculta != 0
                || estilo & fantasma == fantasma
                || nombre == "WorkerW"
                || (b.modo == Modo::Escritorio && nombre != "Progman")
            {
                return true.into();
            }
            let mut z = RECT::default();
            let tam = size_of::<RECT>() as u32;
            let dato = (&raw mut z).cast();
            // El escritorio (Progman) es la última «ventana»: así entran el fondo
            // de verdad, aunque sea animado, y los íconos.
            if DwmGetWindowAttribute(ventana, DWMWA_EXTENDED_FRAME_BOUNDS, dato, tam).is_err()
                && GetWindowRect(ventana, &mut z).is_err()
            {
                return true.into();
            }
            let m = b.marco;
            if z.left >= m.right || z.right <= m.left || z.top >= m.bottom || z.bottom <= m.top {
                return true.into();
            }
            if std::env::var_os("VIDRIO_DETALLE").is_some() {
                println!("  detrás: {nombre} {z:?} estilo {estilo:08x}");
            }
            b.lista.push((ventana, z));
            let tapa =
                z.left <= m.left && z.right >= m.right && z.top <= m.top && z.bottom >= m.bottom;
            // «En capas» no significa transparente: Chrome y Electron lo usan siendo opacas.
            let (mut alfa, mut como) = (255u8, LAYERED_WINDOW_ATTRIBUTES_FLAGS(0));
            let opaca = estilo & WS_EX_LAYERED.0 == 0
                || (GetLayeredWindowAttributes(ventana, None, Some(&mut alfa), Some(&mut como))
                    .is_ok()
                    && alfa == 255
                    && como.0 & LWA_COLORKEY.0 == 0);
            (!(tapa && opaca)).into()
        }
    }
    let mut busca = Busca {
        modo,
        propia,
        marco,
        lista: Vec::new(),
    };
    // SAFETY: La función termina antes de que `busca` salga de alcance.
    let _ = unsafe { EnumWindows(Some(una), LPARAM((&raw mut busca) as isize)) };
    busca.lista
}

/// Avisos de Windows, sin cargar nada en otros programas.
unsafe fn vigilar() -> Vec<HWINEVENTHOOK> {
    unsafe extern "system" fn aviso(
        _: HWINEVENTHOOK,
        _: u32,
        _: HWND,
        objeto: i32,
        hijo: i32,
        _: u32,
        _: u32,
    ) {
        AVISOS.set(AVISOS.get() + 1);
        // El puntero y el cursor de texto también «se mueven»: no interesan.
        if objeto == OBJID_WINDOW.0 && hijo == 0 {
            VENTANAS.set(true);
        }
    }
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
    .collect()
}

extern "system" fn wndproc(ventana: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: Reenvía los mismos argumentos que Windows entregó.
    unsafe { DefWindowProcW(ventana, msg, w, l) }
}

fn cpu_ms() -> f64 {
    let (mut a, mut b, mut kernel, mut usuario) = Default::default();
    // SAFETY: Seudoidentificador del propio proceso y cuatro salidas válidas.
    let _ = unsafe {
        GetProcessTimes(
            GetCurrentProcess(),
            &mut a,
            &mut b,
            &mut kernel,
            &mut usuario,
        )
    };
    let ms = |t: FILETIME| {
        ((u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime)) as f64 / 10_000.0
    };
    ms(kernel) + ms(usuario)
}

fn memoria_mb() -> f64 {
    // SAFETY: Estructura propia, con su tamaño declarado.
    unsafe {
        let mut m: PROCESS_MEMORY_COUNTERS_EX = zeroed();
        let tam = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
        let dato = (&raw mut m).cast::<PROCESS_MEMORY_COUNTERS>();
        let _ = GetProcessMemoryInfo(GetCurrentProcess(), dato, tam);
        m.PrivateUsage as f64 / 1_048_576.0
    }
}
