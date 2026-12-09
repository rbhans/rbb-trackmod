//! The compositor: every `El::effect` slot in a view becomes one rune-fx layer. The slot's mark
//! says which effect, its `effect_data` carries a few numbers, and its presented rect and
//! corner radius are the effect's shape. Shared by the window and the overlay.

use rune::compose::{Compositor, DeviceKey, Frame};
use rune::render::{EffectPhase, EffectSite, KIND_EFFECT};
use rune_fx::*;

/// Slow waves in the brand greens behind the header.
pub const WAVES: u32 = 1;
/// A heartbeat halo. Data: [colour].
pub const HEARTBEAT: u32 = 2;
/// A neon outline. Data: [colour, intensity, radius].
pub const NEON: u32 = 3;
/// One burst of sparkles. Data: [start time, colour].
pub const SPARKLES: u32 = 4;
/// A ripple inside the shape, from its middle. Data: [start time, colour].
pub const RIPPLE: u32 = 5;
/// A charge running round the shape. Data: [colour].
pub const CHARGED: u32 = 6;
/// Fine film grain.
pub const GRAIN: u32 = 7;
/// Radar rings spreading from the shape. Data: [colour].
pub const RADAR: u32 = 8;
/// A drifting aura. Data: [colour, intensity, radius].
pub const AURA: u32 = 9;
/// A moving gradient drawn only as the shape's border. Data: [width].
pub const LIVE_BORDER: u32 = 10;
/// A soft glow. Data: [colour, intensity, radius].
pub const GLOW: u32 = 11;
/// A band of light sweeping across the shape.
pub const SHIMMER: u32 = 12;
/// A dark grained gradient: the trackpad's glass.
pub const GLASS: u32 = 13;
/// Lightning between two points. Data: [from x, from y, to x, to y], from the slot's top left.
pub const ARC: u32 = 14;
/// A bubble of liquid glass, bending what is under it. Needs `effect_backdrop(true)`.
pub const LENS: u32 = 15;
/// A shockwave through what is under it. Needs `effect_backdrop(true)`.
/// Data: [x, y from the slot's top left, start time, strength].
pub const SHOCK: u32 = 16;
/// Slowly turning ink in the brand greens: the launcher's dial.
pub const SWIRL: u32 = 17;
/// A glossy green dome: the launcher's hub.
pub const PLASTIC: u32 = 18;
/// Northern lights in the brand greens. Data: [intensity].
pub const AURORA: u32 = 19;
/// Electricity crawling round the shape's edge: the launcher's inner ring.
pub const VOLTAGE: u32 = 20;
/// Flames licking round the shape's edge: the launcher's outer ring. Data: [height].
pub const FLAMES: u32 = 21;
/// Flowing liquid metal: chrome, or copper when data[0] is 1.
pub const METAL: u32 = 22;
/// Ripples rolling across the shape toward a direction, one every `WAKE_EVERY` seconds.
/// Data: [dx, dy] (a unit vector), [phase offset, s].
pub const WAKE: u32 = 23;
pub const WAKE_EVERY: f32 = 0.5;

pub const GREEN: f32 = 0.0;
pub const AMBER: f32 = 1.0;
pub const INK: f32 = 2.0;
/// A pale mint, for electricity.
pub const MINT: f32 = 3.0;
const COLORS: [u32; 4] = [0x6d9b7f, 0xd9805f, 0xf0f0e9, 0x9fd8c3];

fn col(i: f32) -> Rgb {
    rgb(COLORS[(i.max(0.0) as usize).min(COLORS.len() - 1)])
}

/// An effect slot for the compositor: `kind` is one of the constants above.
pub fn fx(kind: u32, data: [f32; 4]) -> rune::El {
    rune::effect(kind).effect_data(data)
}

fn layer(kind: u32, d: [f32; 4], [x, y, w, h]: [f32; 4], radius: f32, t: f32) -> Option<FxLayer> {
    let shape = Shape::rounded(x, y, w, h, radius);
    let fx = match kind {
        WAVES => Fx::fill(WaveParams {
            colors: Stops::hex(&[0x2f5a44, 0x26473a, 0x1d3229, 0x1a211d, 0x161716]),
            amplitude: 0.09,
            frequency: 1.25,
            speed: 0.22,
            angle: 0.35,
            softness: 0.02,
        }),
        HEARTBEAT => Fx::pulse(PulseParams { style: PulseStyle::Heartbeat, color: col(d[0]), period: 2.2, reach: 10.0, intensity: 0.9, ..Default::default() }),
        NEON => Fx::glow(GlowParams { style: GlowStyle::Neon, color: col(d[0]), core: rgb(0xe9f5ee), intensity: d[1], radius: d[2], ..Default::default() }),
        SPARKLES => Fx::sparkles(SparkleParams { burst: Some(d[0]), count: 12, size: 7.0, color: col(d[1]), margin: 6.0, ..Default::default() }),
        RIPPLE => {
            let at = [x + w / 2.0, y + h / 2.0];
            Fx::pulse(PulseParams { style: PulseStyle::Ripple { at }, color: col(d[1]), t0: d[0], duration: 0.7, intensity: 0.8, ..Default::default() })
        }
        CHARGED => Fx::electric(ElectricParams { color: col(d[0]), core: rgb(0xf6efe6), cool: col(d[0]), ..ElectricParams::charged() }),
        GRAIN => Fx::grain(GrainParams { amount: 0.035, fps: 12.0, ..Default::default() }),
        RADAR => Fx::pulse(PulseParams { style: PulseStyle::Radar, color: col(d[0]), count: 2, period: 1.6, reach: 18.0, width: 1.0, intensity: 0.5, ..Default::default() }),
        AURA => Fx::glow(GlowParams { style: GlowStyle::Aura, color: col(d[0]), core: rgb(0x315c45), third: rgb(0x9fc4ae), intensity: d[1], radius: d[2], aura_speed: 0.2, ..Default::default() }),
        LIVE_BORDER => Fx::fill(
            MeshGradientParams { colors: Stops::hex(&[0x6d9b7f, 0x315c45, 0xf0f0e9, 0x26473a, 0x9fc4ae]), drift: 0.5, speed: 0.55, sharpness: 1.6, warp: 0.5, ..MeshGradientParams::dusk() }
                .border(d[0].max(1.0)),
        ),
        GLOW => Fx::glow(GlowParams { style: GlowStyle::Soft, color: col(d[0]), intensity: d[1], radius: d[2], ..Default::default() }),
        SHIMMER => Fx::shimmer(ShimmerParams { color: rgb(0xcfe6d8), period: 2.6, band: 46.0, angle: 0.5, intensity: 0.1, pause: 0.45, ..Default::default() }),
        GLASS => Fx::fill(GrainGradientParams {
            kind: GradientKind::Radial,
            colors: Stops::hex(&[0x262b28, 0x1c1e1d, 0x141514]),
            center: [0.5, 0.35],
            amount: 0.1,
            ..Default::default()
        }),
        ARC => Fx::electric(ElectricParams {
            style: ElectricStyle::Arc { a: [x + d[0], y + d[1]], b: [x + d[2], y + d[3]] },
            color: rgb(0x9fd8c3),
            core: rgb(0xf6f8f2),
            cool: rgb(0x6d9b7f),
            amplitude: 6.0,
            frequency: 2.2,
            strands: 2,
            forks: 0.45,
            glow: 5.0,
            intensity: 0.95,
            ..Default::default()
        }),
        LENS => Fx::lens(LensParams { bevel: 9.0, depth: 12.0, dispersion: 0.2, magnification: 1.12, shadow: 0.4, rim: 1.8, ..Default::default() }),
        SHOCK => Fx::distort(DistortParams::Shockwave { at: [x + d[0], y + d[1]], reach: w.max(h) * 0.9, width: 26.0, amount: d[3], chroma: 0.5, t0: d[2], duration: 0.9 }),
        SWIRL => Fx::fill(SwirlParams { colors: Stops::hex(&[0x121513, 0x1d3229, 0x315c45, 0x6d9b7f]), scale: 170.0, speed: 0.1, twist: 0.8, warp: 1.1 }),
        PLASTIC => Fx::fill(PlasticParams { color: rgb(0x315c45), roughness: 0.22, dome: 0.55, bevel: 8.0, angle: -0.6 }),
        AURORA => Fx::aurora(AuroraParams { a: rgb(0x6d9b7f), b: rgb(0x315c45), c: rgb(0x9fc4ae), scale: 150.0, speed: 0.3, intensity: d[0], feather: 60.0 }),
        WAKE => {
            // Each wave starts at the trailing edge and sweeps across toward the direction.
            // The clock picks the wave, so they keep coming without the view redrawing.
            let t0 = ((t - d[2]) / WAKE_EVERY).floor() * WAKE_EVERY + d[2];
            let r = w.min(h) * 0.5;
            Fx::distort(DistortParams::Shockwave {
                at: [x + r - d[0] * r * 1.05, y + r - d[1] * r * 1.05],
                reach: r * 2.6,
                width: r * 0.3,
                amount: r * 0.16,
                chroma: 0.25,
                t0,
                duration: WAKE_EVERY * 1.8,
            })
        }
        METAL => Fx::fill(LiquidMetalParams {
            flow: 0.75,
            scale: 70.0,
            speed: 0.45,
            bevel: 10.0,
            dome: 0.7,
            iridescence: 0.14,
            anchor: FillAnchor::Element,
            ..if d[0] > 0.5 {
                LiquidMetalParams { tint: rgb(0xe8a07e), light: rgb(0xfff0e0), ..LiquidMetalParams::chrome() }
            } else {
                LiquidMetalParams::chrome()
            }
        }),
        VOLTAGE => Fx::electric(ElectricParams {
            style: ElectricStyle::Border,
            color: rgb(0x9fd8c3),
            core: rgb(0xf6f8f2),
            cool: rgb(0x6d9b7f),
            amplitude: 3.5,
            frequency: 3.0,
            speed: 3.6,
            glow: 5.0,
            forks: 0.5,
            flicker: 0.35,
            intensity: 0.9,
            ..Default::default()
        }),
        FLAMES => Fx::fire(FireParams {
            style: FireStyle::Border,
            low: rgb(0x6b1d0c),
            mid: rgb(0xd9805f),
            hot: rgb(0xffd9a8),
            height: d[0].max(4.0),
            scale: (d[0] * 0.6).max(6.0),
            speed: 1.4,
            intensity: 0.9,
            embers: 10,
            ember_rise: d[0] * 1.6,
            ember_size: 0.6,
            sides: 0.6,
            base_glow: 0.45,
            smoke: 0.15,
            ..Default::default()
        }),
        _ => return None,
    };
    Some(fx.on(shape).at(t))
}

struct FxCache {
    device_key: DeviceKey,
    format: wgpu::TextureFormat,
    fx: FxRenderer,
}

#[derive(Default)]
pub struct Gfx {
    fx: Option<FxCache>,
}

impl<S: 'static> Compositor<S> for Gfx {
    // The header waves, the status halo and the grain move slowly the whole time a surface is
    // shown (the window paced by `ambient_fps` in main.rs). A hidden one draws nothing.
    fn animating(&self) -> bool {
        true
    }

    fn release_gpu(&mut self) {
        self.fx = None;
    }

    fn render(&mut self, f: &mut Frame<'_, S>) {
        let (device, queue, size) = (f.device, f.queue, f.size);
        let t = f.rt.t as f32;
        let marks = &f.rt.marks;
        let mut at: Vec<u32> = Vec::new();
        let mut layers: Vec<FxLayer> = Vec::new();
        let mut placements: Vec<FxSlot> = Vec::new();
        for (n, i) in f.rt.instances.iter().enumerate() {
            if i.params[1] != KIND_EFFECT {
                continue;
            }
            let kind = marks.get(n).copied().unwrap_or(0) & 0xff;
            let k = i.params[3];
            let [x, y, w, h] = i.rect.map(|v| v / k);
            let r = i.radii.iter().fold(0.0f32, |a, v| a.max(v.abs())) / k;
            let Some(l) = layer(kind, i.uv, [x, y, w, h], r, t) else { continue };
            at.push(n as u32);
            layers.push(l);
            placements.push(FxSlot::default().scale(k).clip(i.clip, i.fade));
        }
        let device_key = f.device_key();
        if self.fx.as_ref().is_none_or(|c| c.device_key != device_key || c.format != f.format) {
            self.fx = None;
            let mut fx = FxRenderer::new(device, f.format, FxOptions { dither: true });
            fx.add_format(device, wgpu::TextureFormat::Rgba16Float);
            self.fx = Some(FxCache { device_key, format: f.format, fx });
        }
        let fx = &mut self.fx.as_mut().unwrap().fx;
        fx.set_srgb_blend(f.srgb_blend());
        fx.prepare_with_encoder(
            device,
            queue,
            f.encoder,
            &FxFrame { viewport: [size.0, size.1], scale: 1.0, layers: &layers, backdrop: None, sources: &[] },
            &placements,
        );
        let clear = f.rt.clear_color();
        f.ui.prepare(device, queue, &mut f.rt.text.atlas, &f.rt.instances, size);
        f.ui.draw_with_backdrop(f.encoder, f.target, clear, &mut |phase, s: &EffectSite<'_>| {
            let Some(k) = at.iter().position(|n| *n == s.index) else { return };
            match phase {
                EffectPhase::Backdrop(enc) => {
                    if let Some(bd) = s.backdrop {
                        fx.blur_backdrop(device, queue, enc, bd, k);
                    }
                }
                EffectPhase::Draw(pass) => fx.draw_layer_in(pass, s.format, s.origin, k),
            }
        });
    }
}
