//! Compila los shaders con la app, para no cargar el compilador al abrirla.

use std::{env, fs, path::Path, slice};

use windows::{
    Win32::Graphics::Direct3D::{
        Fxc::{D3DCOMPILE_OPTIMIZATION_LEVEL3, D3DCompile},
        ID3DBlob,
    },
    core::{PCSTR, s},
};

fn bytes(blob: &ID3DBlob) -> &[u8] {
    // SAFETY: El bloque describe su propia memoria y vive más que la vista.
    unsafe { slice::from_raw_parts(blob.GetBufferPointer().cast(), blob.GetBufferSize()) }
}

fn main() {
    const ORIGEN: &str = "shaders/vidrio.hlsl";
    println!("cargo:rerun-if-changed={ORIGEN}");
    println!("cargo:rerun-if-changed=build.rs");
    let codigo = fs::read(ORIGEN).unwrap_or_else(|error| panic!("{ORIGEN}: {error}"));
    let destino = env::var("OUT_DIR").unwrap_or_default();
    let partes: [(&str, PCSTR, PCSTR); 3] = [
        ("vs", s!("vs"), s!("vs_5_0")),
        ("ps_capa", s!("ps_capa"), s!("ps_5_0")),
        ("ps_vidrio", s!("ps_vidrio"), s!("ps_5_0")),
    ];
    for (nombre, entrada, perfil) in partes {
        let (mut listo, mut errores) = (None, None);
        // SAFETY: `codigo` vive durante la llamada y las salidas son válidas.
        let r = unsafe {
            D3DCompile(
                codigo.as_ptr().cast(),
                codigo.len(),
                s!("vidrio.hlsl"),
                None,
                None,
                entrada,
                perfil,
                D3DCOMPILE_OPTIMIZATION_LEVEL3,
                0,
                &mut listo,
                Some(&mut errores),
            )
        };
        let detalle = errores
            .as_ref()
            .map(|e| String::from_utf8_lossy(bytes(e)).into_owned());
        let (Ok(()), Some(listo)) = (r, listo) else {
            panic!("{nombre}: {}", detalle.unwrap_or_default());
        };
        fs::write(
            Path::new(&destino).join(format!("{nombre}.cso")),
            bytes(&listo),
        )
        .unwrap_or_else(|error| panic!("{nombre}: {error}"));
    }
}
