
struct LcdOutput {
    @location(0) @blend_src(0) color: vec4<f32>,
    @location(0) @blend_src(1) mask: vec4<f32>,
};

@fragment
fn fs_lcd(in: VSOut) -> LcdOutput {
    let raw_cov = textureSampleLevel(glyph_tex, glyph_sampler, glyph_uv(in), 0.0).rgb;
    let cov = pow(clamp(raw_cov, vec3(0.0), vec3(1.0)), vec3(coverage_gamma(in.color.rgb)));
    let alpha_rgb = cov * in.color.a;
    let alpha = max(alpha_rgb.r, max(alpha_rgb.g, alpha_rgb.b));
    return LcdOutput(vec4(in.color.rgb * alpha_rgb, alpha), vec4(alpha_rgb, alpha));
}
