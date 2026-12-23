//! El hilo que dibuja. Hay dos pasos y casi siempre basta con uno: la escena
//! (lo que hay detrás) se rehace solo si cambia; el vidrio, si cambia la forma.

use std::{
    mem::size_of,
    sync::{Arc, PoisonError, atomic::Ordering},
};

use anyhow::{Context, Result};
use windows::{
    Foundation::TypedEventHandler,
    Graphics::{
        Capture::{
            Direct3D11CaptureFramePool, GraphicsCaptureDirtyRegionMode, GraphicsCaptureItem,
        },
        DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat},
    },
    Win32::{
        Foundation::{HANDLE, HMODULE, HWND},
        Graphics::{
            Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP},
            Direct3D11::*,
            Dxgi::{Common::*, *},
        },
        System::{
            Threading::{INFINITE, WaitForSingleObject},
            WinRT::{
                Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess},
                Graphics::Capture::IGraphicsCaptureItemInterop,
                RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize,
            },
        },
        UI::{
            HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext},
            WindowsAndMessaging::{
                DispatchMessageW, MSG, MWMO_INPUTAVAILABLE, MsgWaitForMultipleObjectsEx, PM_REMOVE,
                PeekMessageW, QS_ALLINPUT,
            },
        },
    },
    core::{Interface, factory},
};

use crate::{
    Comun,
    detras::{self, Captura, Detras, Vigia},
    forma::Forma,
};

const MARCAS: DXGI_SWAP_CHAIN_FLAG = DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT;
const FORMATO: DirectXPixelFormat = DirectXPixelFormat::B8G8R8A8UIntNormalized;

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

/// Se cierra después que todo lo que creó el hilo.
struct Apartamento;
impl Drop for Apartamento {
    fn drop(&mut self) {
        // SAFETY: Equilibra el RoInitialize de este hilo.
        unsafe { RoUninitialize() };
    }
}

pub fn trabajar(comun: &Arc<Comun>, entregar: impl FnOnce(IDXGISwapChain1)) -> Result<()> {
    // SAFETY: Todos los recursos nacen y mueren en este hilo; las esperas usan
    // identificadores vivos y los mensajes son los de este mismo hilo.
    unsafe {
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        RoInitialize(RO_INIT_MULTITHREADED)?;
        let _apartamento = Apartamento;
        let mut pintor = Pintor::nuevo(comun)?;
        entregar(pintor.swap.cast()?);
        let vigia = Vigia::nuevo();
        let mut ultima: Option<Forma> = None;
        let mut mirada = Default::default();
        loop {
            let espera = [comun.timbre.0];
            MsgWaitForMultipleObjectsEx(Some(&espera), INFINITE, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&msg);
            }
            if comun.fin.load(Ordering::Acquire) {
                return Ok(());
            }
            let leer = || *comun.forma.lock().unwrap_or_else(PoisonError::into_inner);
            let Some(forma) = leer().filter(|forma| forma.visible) else {
                // Escondido no mira nada: sin capturas, Windows no trabaja.
                if ultima.take().is_some() {
                    pintor.capas.clear();
                }
                continue;
            };
            let mide = ultima.is_none_or(|u| u.medida() != forma.medida());
            if mide {
                pintor.medir(forma)?;
            }
            let mueve = ultima.is_none_or(|u| u.zona != forma.zona || u.ventana != forma.ventana);
            // La ola mueve la mirada un poco en cada cuadro: solo se vuelve a
            // buscar cuando se sale de lo ya revisado.
            let nueva = forma.mirada();
            let sale = !contiene(mirada, nueva);
            if vigia.cambio() || mueve || sale {
                mirada = holgada(nueva, forma.escala);
                pintor.escena_vieja |= pintor.revisar(detras::buscar(forma.ventana, mirada));
            }
            pintor.escena_vieja |= pintor.recibir(mirada)? || mide || mueve;
            if pintor.escena_vieja || ultima != Some(forma) {
                // Espera a que haya sitio y toma la forma más reciente: así no
                // se acumulan cuadros atrasados.
                WaitForSingleObject(pintor.turno, 100);
                let forma = leer()
                    .filter(|f| f.visible && f.zona == forma.zona && f.ventana == forma.ventana)
                    .unwrap_or(forma);
                pintor.dibujar(&forma)?;
                ultima = Some(forma);
                comun.dibujos.fetch_add(1, Ordering::Relaxed);
                comun.listo.store(true, Ordering::Release);
            }
        }
    }
}

type Zona = windows::Win32::Foundation::RECT;

fn contiene(a: Zona, b: Zona) -> bool {
    a.left <= b.left && a.top <= b.top && a.right >= b.right && a.bottom >= b.bottom
}

fn holgada(z: Zona, escala: f32) -> Zona {
    let m = (24.0 * escala) as i32;
    Zona {
        left: z.left - m,
        top: z.top - m,
        right: z.right + m,
        bottom: z.bottom,
    }
}

struct Pintor {
    comun: Arc<Comun>,
    d3d: ID3D11Device,
    ctx: ID3D11DeviceContext,
    winrt: IDirect3DDevice,
    swap: IDXGISwapChain2,
    /// Avisa cuando Windows puede recibir otro cuadro.
    turno: HANDLE,
    /// D3D11 apunta siempre al búfer que toca: basta crearla al medir.
    salida: Option<ID3D11RenderTargetView>,
    escena: Option<(ID3D11RenderTargetView, ID3D11ShaderResourceView)>,
    escena_vieja: bool,
    constantes: ID3D11Buffer,
    ps_capa: ID3D11PixelShader,
    ps_vidrio: ID3D11PixelShader,
    mezcla: ID3D11BlendState,
    /// De arriba abajo.
    capas: Vec<Captura>,
}

impl Drop for Pintor {
    fn drop(&mut self) {
        // SAFETY: El identificador es nuestro y ya nadie lo espera.
        let _ = unsafe { windows::Win32::Foundation::CloseHandle(self.turno) };
    }
}

impl Pintor {
    unsafe fn nuevo(comun: &Arc<Comun>) -> Result<Self> {
        unsafe {
            let (mut d3d, mut ctx) = (None, None);
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                // Dibujos tan pequeños no aprovechan los hilos del controlador.
                D3D11_CREATE_DEVICE_BGRA_SUPPORT
                    | D3D11_CREATE_DEVICE_PREVENT_INTERNAL_THREADING_OPTIMIZATIONS,
                None,
                D3D11_SDK_VERSION,
                Some(&mut d3d),
                None,
                Some(&mut ctx),
            )
            .context("tarjeta gráfica")?;
            let d3d: ID3D11Device = d3d.context("sin dispositivo D3D11")?;
            let ctx: ID3D11DeviceContext = ctx.context("sin contexto D3D11")?;
            // Las capturas llegan por otro hilo y comparten el dispositivo.
            let _ = ctx
                .cast::<ID3D11Multithread>()?
                .SetMultithreadProtected(true);
            let dxgi: IDXGIDevice = d3d.cast()?;
            let winrt = CreateDirect3D11DeviceFromDXGIDevice(&dxgi)?.cast()?;
            let fabrica: IDXGIFactory2 = dxgi.GetAdapter()?.GetParent()?;
            let swap: IDXGISwapChain2 = fabrica
                .CreateSwapChainForComposition(
                    &d3d,
                    &DXGI_SWAP_CHAIN_DESC1 {
                        Width: 1,
                        Height: 1,
                        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                        SampleDesc: UNA_MUESTRA,
                        BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                        BufferCount: 2,
                        Scaling: DXGI_SCALING_STRETCH,
                        SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                        AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
                        Flags: MARCAS.0 as u32,
                        ..Default::default()
                    },
                    None,
                )?
                .cast()?;
            swap.SetMaximumFrameLatency(1)?;
            let turno = swap.GetFrameLatencyWaitableObject();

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
            let (mut vs, mut ps_capa, mut ps_vidrio) = (None, None, None);
            let codigo = include_bytes!(concat!(env!("OUT_DIR"), "/vs.cso"));
            d3d.CreateVertexShader(codigo, None, Some(&mut vs))?;
            let codigo = include_bytes!(concat!(env!("OUT_DIR"), "/ps_capa.cso"));
            d3d.CreatePixelShader(codigo, None, Some(&mut ps_capa))?;
            let codigo = include_bytes!(concat!(env!("OUT_DIR"), "/ps_vidrio.cso"));
            d3d.CreatePixelShader(codigo, None, Some(&mut ps_vidrio))?;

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
            Ok(Self {
                comun: Arc::clone(comun),
                d3d,
                ctx,
                winrt,
                swap,
                turno,
                salida: None,
                escena: None,
                escena_vieja: true,
                constantes: constantes.context("constantes")?,
                ps_capa: ps_capa.context("ps_capa")?,
                ps_vidrio: ps_vidrio.context("ps_vidrio")?,
                mezcla: mezcla.context("mezcla")?,
                capas: Vec::new(),
            })
        }
    }

    /// Ajusta el lienzo y la escena al tamaño de la superficie.
    unsafe fn medir(&mut self, forma: Forma) -> Result<()> {
        unsafe {
            let (ancho, alto) = forma.medida();
            self.ctx.PSSetShaderResources(0, Some(&[None]));
            self.ctx.OMSetRenderTargets(None, None);
            (self.salida, self.escena) = (None, None);
            // Los búferes se sueltan de verdad al vaciar la cola.
            self.ctx.Flush();
            self.swap
                .ResizeBuffers(2, ancho, alto, DXGI_FORMAT_UNKNOWN, MARCAS)
                .context("medida del lienzo")?;
            let buffer: ID3D11Texture2D = self.swap.GetBuffer(0)?;
            self.d3d
                .CreateRenderTargetView(&buffer, None, Some(&mut self.salida))?;
            let mut t = None;
            self.d3d.CreateTexture2D(
                &D3D11_TEXTURE2D_DESC {
                    Width: ancho,
                    Height: alto,
                    // El shader usa el quinto nivel para saber cuánta luz hay.
                    MipLevels: 0,
                    ArraySize: 1,
                    Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    SampleDesc: UNA_MUESTRA,
                    Usage: D3D11_USAGE_DEFAULT,
                    BindFlags: (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0) as u32,
                    MiscFlags: D3D11_RESOURCE_MISC_GENERATE_MIPS.0 as u32,
                    ..Default::default()
                },
                None,
                Some(&mut t),
            )?;
            let t: ID3D11Texture2D = t.context("escena")?;
            let (mut rtv, mut srv) = (None, None);
            self.d3d.CreateRenderTargetView(&t, None, Some(&mut rtv))?;
            self.d3d
                .CreateShaderResourceView(&t, None, Some(&mut srv))?;
            self.escena = rtv.zip(srv);
            self.ctx.RSSetViewports(Some(&[D3D11_VIEWPORT {
                Width: ancho as f32,
                Height: alto as f32,
                MaxDepth: 1.0,
                ..Default::default()
            }]));
            Ok(())
        }
    }

    unsafe fn capturar(&self, d: &Detras) -> Result<Captura> {
        let interop = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
        // SAFETY: Un identificador viejo devuelve error.
        let item: GraphicsCaptureItem =
            unsafe { interop.CreateForWindow(HWND(d.ventana as *mut _))? };
        let medida = item.Size()?;
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&self.winrt, FORMATO, 2, medida)?;
        let comun = Arc::clone(&self.comun);
        pool.FrameArrived(&TypedEventHandler::new(move |_, _| {
            comun.timbre.tocar();
            Ok(())
        }))?;
        let sesion = pool.CreateCaptureSession(&item)?;
        let _ = sesion.SetIsCursorCaptureEnabled(false);
        // Sin esto, Windows dibuja un marco amarillo alrededor de lo capturado:
        // si no lo permite, es mejor el respaldo.
        sesion
            .SetIsBorderRequired(false)
            .context("Windows no deja quitar el marco de captura")?;
        let ritmo = if d.escritorio {
            detras::RITMO_ESCRITORIO
        } else {
            detras::RITMO_VENTANA
        };
        let _ = sesion.SetMinUpdateInterval(ritmo);
        let _ = sesion.SetDirtyRegionMode(GraphicsCaptureDirtyRegionMode::ReportOnly);
        sesion.StartCapture()?;
        Ok(Captura {
            ventana: d.ventana,
            zona: d.zona,
            pool,
            sesion,
            medida,
            cuadro: None,
        })
    }

    /// Ajusta las capturas a lo que hay detrás. Devuelve si algo cambió.
    unsafe fn revisar(&mut self, detras: Vec<Detras>) -> bool {
        let iguales = detras.len() == self.capas.len()
            && detras
                .iter()
                .zip(&self.capas)
                .all(|(a, b)| a.ventana == b.ventana && a.zona == b.zona);
        if iguales {
            return false;
        }
        let mut antes = std::mem::take(&mut self.capas);
        for d in &detras {
            if let Some(i) = antes.iter().position(|c| c.ventana == d.ventana) {
                let mut capa = antes.swap_remove(i);
                capa.zona = d.zona;
                self.capas.push(capa);
            // SAFETY: Mismo hilo y dispositivo que las demás capturas. Una
            // ventana que no se deja capturar no aparece en el vidrio.
            } else if let Ok(capa) = unsafe { self.capturar(d) } {
                self.capas.push(capa);
            }
        }
        true
    }

    /// Recoge las imágenes nuevas. Devuelve si cambia lo que se ve.
    unsafe fn recibir(&mut self, mirada: Zona) -> Result<bool> {
        let mut toca = false;
        for capa in &mut self.capas {
            let mut ultimo = None;
            while let Ok(cuadro) = capa.pool.TryGetNextFrame() {
                toca |= capa.cuadro.is_none() || detras::cambia(&cuadro, capa.zona, mirada);
                ultimo = Some(cuadro);
            }
            let Some(cuadro) = ultimo else { continue };
            let medida = cuadro.ContentSize()?;
            // SAFETY: La textura pertenece al cuadro, que se guarda con ella.
            unsafe {
                let t: ID3D11Texture2D = cuadro
                    .Surface()?
                    .cast::<IDirect3DDxgiInterfaceAccess>()?
                    .GetInterface()?;
                let mut srv = None;
                self.d3d
                    .CreateShaderResourceView(&t, None, Some(&mut srv))?;
                capa.cuadro = Some((cuadro, srv.context("imagen de una ventana")?));
            }
            if medida != capa.medida {
                capa.medida = medida;
                capa.pool.Recreate(&self.winrt, FORMATO, 2, medida)?;
            }
        }
        Ok(toca)
    }

    unsafe fn pasar(&self, datos: &Datos, imagen: &ID3D11ShaderResourceView) {
        // SAFETY: `Datos` tiene el tamaño declarado al crear el búfer.
        unsafe {
            let dato = (&raw const *datos).cast();
            self.ctx
                .UpdateSubresource(&self.constantes, 0, None, dato, 0, 0);
            self.ctx
                .PSSetShaderResources(0, Some(&[Some(imagen.clone())]));
            self.ctx.Draw(4, 0);
        }
    }

    unsafe fn dibujar(&mut self, forma: &Forma) -> Result<()> {
        let (Some(salida), Some(escena)) = (&self.salida, &self.escena) else {
            return Ok(());
        };
        let (ancho, alto) = forma.medida();
        let (e, z) = (forma.escala, forma.zona);
        let lienzo = [ancho as f32, alto as f32, e, 0.0];
        let recorte = [0.0, 0.0, 1.0, 1.0];
        // SAFETY: Los recursos enlazados están vivos y son de este dispositivo.
        unsafe {
            let ctx = &self.ctx;
            if self.escena_vieja {
                ctx.PSSetShaderResources(0, Some(&[None]));
                ctx.OMSetRenderTargets(Some(&[Some(escena.0.clone())]), None);
                ctx.OMSetBlendState(&self.mezcla, None, u32::MAX);
                ctx.PSSetShader(&self.ps_capa, None);
                ctx.ClearRenderTargetView(&escena.0, &[0.0, 0.0, 0.0, 1.0]);
                for capa in self.capas.iter().rev() {
                    let Some((_, imagen)) = &capa.cuadro else {
                        continue;
                    };
                    let c = capa.zona;
                    let destino = [
                        (c.left - z.left) as f32,
                        (c.top - z.top) as f32,
                        (c.right - c.left) as f32,
                        (c.bottom - c.top) as f32,
                    ];
                    let datos = Datos {
                        destino,
                        lienzo,
                        recorte,
                        ..Default::default()
                    };
                    self.pasar(&datos, imagen);
                }
                ctx.OMSetRenderTargets(None, None);
                ctx.GenerateMips(&escena.1);
                self.escena_vieja = false;
            }
            ctx.OMSetRenderTargets(Some(&[Some(salida.clone())]), None);
            ctx.OMSetBlendState(None, None, u32::MAX);
            ctx.PSSetShader(&self.ps_vidrio, None);
            let datos = Datos {
                destino: [0.0, 0.0, lienzo[0], lienzo[1]],
                lienzo,
                recorte,
                forma: [
                    forma.izquierda / e,
                    forma.derecha / e,
                    forma.arriba / e,
                    forma.abajo / e,
                ],
                ola: [forma.ola.0 / e, forma.ola.1 / e, 76.0, forma.radio / e],
                // Provisional: en la etapa 2 lo decide el color del fondo.
                tinta: [0.13, 0.09, 0.17, 0.10],
            };
            self.pasar(&datos, &escena.1);
            self.swap.Present(1, DXGI_PRESENT(0)).ok()?;
            Ok(())
        }
    }
}

const UNA_MUESTRA: DXGI_SAMPLE_DESC = DXGI_SAMPLE_DESC {
    Count: 1,
    Quality: 0,
};
