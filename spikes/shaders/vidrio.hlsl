// Vidrio con refracción de Archipel. Misma fórmula que la maqueta (`iniciarGL` en maqueta/Main.dc.html).
cbuffer Datos : register(b0) {
    float4 destino;  // x, y, ancho y alto en píxeles del lienzo
    float4 lienzo;   // ancho, alto, escala, -
    float4 recorte;  // origen y tamaño en coordenadas de textura
    float4 forma;    // x0, x1, arriba, abajo (en puntos)
    float4 ola;      // centro, amplitud, ancho, radio (en puntos)
    float4 tinta;    // color y opacidad mínima
};
Texture2D imagen : register(t0);
SamplerState lineal : register(s0);

struct V { float4 pos : SV_Position; float2 uv : TEXCOORD0; };

V vs(uint i : SV_VertexID) {
    float2 e = float2(i & 1, i >> 1);
    float2 p = (destino.xy + e * destino.zw) / lienzo.xy;
    V v;
    v.pos = float4(p.x * 2 - 1, 1 - p.y * 2, 0, 1);
    v.uv = recorte.xy + e * recorte.zw;
    return v;
}

// Copia una capa (fondo o ventana) a la escena que hay detrás del vidrio.
float4 ps_capa(V v) : SV_Target { return imagen.Sample(lineal, v.uv); }

// Distancia al borde, con la parte de arriba levantada por la ola.
float sd(float2 p) {
    float q = (p.x - ola.x) / ola.z, T = forma.z, F = forma.w, R = ola.w;
    float t = T - ola.y * exp(-q * q), y = (p.y - t) / (F - t) * (F - T) + T;
    float2 h = float2(forma.y - forma.x, F - T) * .5;
    float2 k = abs(float2(p.x, y) - float2(forma.x + forma.y, T + F) * .5) - h + R;
    return length(max(k, 0)) + min(max(k.x, k.y), 0) - R;
}
float3 fondo(float2 p) { return imagen.SampleLevel(lineal, p * lienzo.z / lienzo.xy, 0).rgb; }
float3 suave(float2 p) {
    float3 c = fondo(p) * 2;
    [unroll] for (int i = 0; i < 8; i++) {
        float s, k; sincos(i * .7854, s, k);
        c += fondo(p + float2(k, s) * (i % 2 == 0 ? 2.6 : 1.5));
    }
    return c / 10;
}
float luminancia(float3 c) { return dot(pow(saturate(c), 2.2), float3(.2126, .7152, .0722)); }

float4 ps_vidrio(V v) : SV_Target {
    float esc = lienzo.z;
    float2 p = v.pos.xy / esc, ex = float2(.5, 0), ey = float2(0, .5);
    float d = sd(p);
    float2 g = float2(sd(p + ex) - sd(p - ex), sd(p + ey) - sd(p - ey));
    float lg = length(g);
    d /= max(lg, .4);
    float2 n = g / max(lg, .001);
    float cob = saturate(.5 - d * esc);
    float sombra = .26 * (1 - smoothstep(-14, 24, sd(p - float2(0, 10)))) * (1 - cob);
    if (cob <= 0) return float4(0, 0, 0, sombra);

    // Cerca del borde, la imagen se toma de más adentro; cada color se desvía un poco distinto.
    float u = saturate(1 + d / 23.5), q = (1 - sqrt(1 - u * u)) * 49 * smoothstep(0, .5, lg);
    float3 c = float3(suave(p - n * q).r, suave(p - n * q * .95).g, suave(p - n * q * .9).b);
    c = saturate(lerp(dot(c, float3(.2126, .7152, .0722)).xxx, c, 1.5));

    // Tinte adaptable: donde detrás hay claridad, sube lo justo para que el texto blanco se lea.
    float L = luminancia(imagen.SampleLevel(lineal, p * esc / lienzo.xy, 5).rgb), B = luminancia(tinta.rgb);
    c = lerp(c, tinta.rgb, clamp((sqrt(L) - sqrt(.14)) / max(sqrt(L) - sqrt(B), .001), tinta.a, .8));

    float f = (p.x - forma.x) / (forma.y - forma.x);
    c += (1 - c) * (.09 * (1 - smoothstep(0, .4, f)) + .05 * smoothstep(.7, 1, f) + .1 * exp(d / 6)
        + .1 * smoothstep(forma.w - 12, forma.w, p.y));
    float luz = .24 + .68 * pow(abs(dot(n, normalize(float2(-.75, -1)))), 3), filo = smoothstep(-1.9, -.9, d);
    c += (1 - c) * filo * luz;
    return float4(c * cob, cob + sombra);
}
