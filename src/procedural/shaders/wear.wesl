// Prozeduraler Staub- & Verschleiß-Shader (Erweiterung des Bevy-StandardMaterials).
//
// wear_params.x = Staubmenge   (0 = sauber .. 1 = dicke Staubschicht)
// wear_params.y = Verschleiß   (0 = neu    .. 1 = zerkratzt / verschmutzt)
// wear_params.z = Seed         (verschiebt das Rauschen pro Material-Variante)
//
// Staub setzt sich vor allem auf nach oben zeigenden Flächen ab (Weltnormale.y), bildet
// fleckige Ansammlungen (grobes fBm) und eine feine Körnung. Verschleiß erzeugt gerichtete
// Kratzer, die blankes Metall freilegen, sowie dunkle Schmutzflecken.
// Die Beleuchtung bleibt vollständig PBR (apply_pbr_lighting).

import bevy_pbr::render::{
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::alpha_discard,
};
import bevy_pbr::render::mesh_view_bindings::view;

// Deferred (Reflexionen) und Forward teilen sich diesen Shader.
@if(PREPASS_PIPELINE)
import bevy_pbr::{
    prepass::io::{VertexOutput, FragmentOutput},
    deferred::functions::deferred_output,
};
@else
import bevy_pbr::render::{
    forward_io::{VertexOutput, FragmentOutput},
    pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
};

@group(constants::MATERIAL_BIND_GROUP) @binding(100)
var<uniform> wear_params: vec4<f32>;

fn hash3(p: vec3<f32>) -> f32 {
    var q = fract(p * 0.1031);
    q = q + dot(q, q.yzx + 33.33);
    return fract((q.x + q.y) * q.z);
}

fn value_noise(p: vec3<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);

    let n000 = hash3(i + vec3<f32>(0.0, 0.0, 0.0));
    let n100 = hash3(i + vec3<f32>(1.0, 0.0, 0.0));
    let n010 = hash3(i + vec3<f32>(0.0, 1.0, 0.0));
    let n110 = hash3(i + vec3<f32>(1.0, 1.0, 0.0));
    let n001 = hash3(i + vec3<f32>(0.0, 0.0, 1.0));
    let n101 = hash3(i + vec3<f32>(1.0, 0.0, 1.0));
    let n011 = hash3(i + vec3<f32>(0.0, 1.0, 1.0));
    let n111 = hash3(i + vec3<f32>(1.0, 1.0, 1.0));

    let x00 = mix(n000, n100, u.x);
    let x10 = mix(n010, n110, u.x);
    let x01 = mix(n001, n101, u.x);
    let x11 = mix(n011, n111, u.x);
    return mix(mix(x00, x10, u.y), mix(x01, x11, u.y), u.z);
}

fn fbm(p: vec3<f32>) -> f32 {
    var sum = 0.0;
    var amp = 0.5;
    var q = p;
    for (var i = 0; i < 4; i = i + 1) {
        sum = sum + amp * value_noise(q);
        q = q * 2.03 + vec3<f32>(1.7, 9.2, 4.1);
        amp = amp * 0.5;
    }
    return sum / 0.9375;
}

@fragment
fn fragment(
    in: VertexOutput,
    @builtin(front_facing) is_front: bool,
) -> FragmentOutput {
    var pbr_input = pbr_input_from_standard_material(in, is_front);

    let dust = wear_params.x;
    let wear = wear_params.y;

    // Saubere Teile (der Großteil im Spiel) brauchen keinerlei Rauschen: spart pro Pixel
    // gut 80 Hash-Auswertungen.
    if (dust > 0.004 || wear > 0.004) {
        let p = pbr_input.world_position.xyz + vec3<f32>(wear_params.z * 13.7);
        let up = clamp(pbr_input.world_normal.y, 0.0, 1.0);
        let dist = length(view.world_position - pbr_input.world_position.xyz);

        // Feine Strukturen blenden mit dem Abstand zum Mittelwert aus – sonst flimmern sie, weil
        // ein Pixel viele Rauschzellen überdeckt (und die Details sieht man dort ohnehin nicht).
        let fade_fine = 1.0 - smoothstep(0.6, 2.2, dist);
        let fade_grain = 1.0 - smoothstep(1.5, 5.0, dist);

        var base = pbr_input.material.base_color.rgb;
        var roughness = pbr_input.material.perceptual_roughness;
        var metallic = pbr_input.material.metallic;

        // --- Verschleiß: Schmutzflecken + gerichtete Kratzer ---------------------------------
        let grime = wear * smoothstep(0.45, 0.80, fbm(p * 14.0)) * 0.55;
        base = base * (1.0 - grime);
        roughness = mix(roughness, 0.95, grime);

        // Langgezogenes Rauschen ergibt feine Kratzlinien (nur aus der Nähe sichtbar).
        if (wear > 0.15 && fade_fine > 0.0) {
            let scratch_noise = value_noise(p * vec3<f32>(900.0, 60.0, 35.0));
            let scratch = smoothstep(0.86, 0.97, scratch_noise) * smoothstep(0.15, 0.6, wear) * fade_fine;
            base = mix(base, vec3<f32>(0.62, 0.62, 0.64), scratch * 0.7);
            metallic = mix(metallic, 1.0, scratch * 0.8);
            roughness = mix(roughness, 0.35, scratch);
        }

        // --- Staub: bevorzugt auf Oberseiten, fleckig, mit feiner Körnung --------------------
        let coverage = 0.30 + 0.70 * smoothstep(0.2, 0.9, up);
        let clumps = fbm(p * 9.0);
        let grain = mix(0.5, value_noise(p * 260.0), fade_grain);
        let dust_mask = clamp(dust * coverage * (0.45 + 0.9 * clumps) + (grain - 0.5) * 0.25 * dust, 0.0, 1.0);
        let dust_color = vec3<f32>(0.47, 0.44, 0.39) * (0.85 + 0.3 * grain);
        base = mix(base, dust_color, dust_mask * 0.9);
        roughness = mix(roughness, 1.0, dust_mask);
        metallic = mix(metallic, 0.0, dust_mask);

        pbr_input.material.base_color = vec4<f32>(base, pbr_input.material.base_color.a);
        pbr_input.material.perceptual_roughness = clamp(roughness, 0.045, 1.0);
        pbr_input.material.metallic = clamp(metallic, 0.0, 1.0);
    }

    pbr_input.material.base_color = alpha_discard(
        pbr_input.material.flags,
        pbr_input.material.alpha_cutoff,
        pbr_input.material.base_color
    );

    var out: FragmentOutput;
@if(PREPASS_PIPELINE) {
    out = deferred_output(in, pbr_input);
} @else {
    out.color = apply_pbr_lighting(pbr_input);
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
}
    return out;
}
