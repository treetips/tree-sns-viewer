//! 重要な状態を示す流光デザインの枠。
//!
//! Google / Gemini の流光デザイン（虹色の光が縁を巡り、外側へ柔らかく滲む表現）を
//! GPUI で再現する。色は青→シアン→緑→黄→橙→桃→紫→青のスペクトラムで、
//! 中心からの角度に応じて色が変わる角度グラデーションを7秒で1周させる。

use std::f32::consts::TAU;
use std::time::Duration;

use gpui_kit::*;

/// 流光の縁の太さ。
const FLOWING_BORDER_WIDTH: Pixels = px(2.0);
/// 流光が1周する時間。
const FLOWING_DURATION: Duration = Duration::from_secs(7);
/// 滲みの疑似ぼかしに使う帯の幅。
const GLOW_BAND_WIDTH: f32 = 2.5;
/// 滲みの境界ぼかしの強さ（ガウス分布の標準偏差に相当）。
const GLOW_SIGMA: f32 = 4.0;
/// 滲みの最大不透明度。
const GLOW_PEAK_OPACITY: f32 = 0.85;
/// 滲みを描く範囲（縁の外側から内側へ）。
const GLOW_OUTER_REACH: f32 = 7.5;
const GLOW_INNER_REACH: f32 = 11.25;

/// Google / Gemini 風のスペクトラム（RGB 0-1）。
/// 端と端を青で揃え、回転しても継ぎ目が目立たないようにする。
const FLOWING_SPECTRUM: [[f32; 3]; 8] = [
    [0.26, 0.52, 0.96],
    [0.20, 0.80, 0.85],
    [0.35, 0.85, 0.45],
    [0.98, 0.85, 0.35],
    [0.98, 0.60, 0.35],
    [0.95, 0.45, 0.60],
    [0.65, 0.45, 0.95],
    [0.26, 0.52, 0.96],
];

/// 流光枠で子要素を囲むラッパー。
///
/// 強調しないときは透明な余白だけを確保し、見た目と大きさを変えない。
/// 強調するときは虹色の光が縁を巡り、外側へ滲む。
/// 動きの不要な設定ではGPUIのアニメーション基盤がアニメーションを
/// スケジュールせず開始状態のまま描画するため、静止したグラデーションになる。
#[derive(IntoElement)]
pub(crate) struct FlowingLightFrame {
    animation_id: ElementId,
    highlighted: bool,
    radius: Pixels,
    child: AnyElement,
}

impl FlowingLightFrame {
    /// `id` はアニメーションの識別子のもとになる文字列。
    pub(crate) fn with_radius(
        id: impl Into<SharedString>,
        highlighted: bool,
        radius: Pixels,
        child: impl IntoElement,
    ) -> Self {
        Self {
            animation_id: ElementId::from(format!("{}-flowing-light", id.into())),
            highlighted,
            radius,
            child: child.into_any_element(),
        }
    }
}

impl RenderOnce for FlowingLightFrame {
    fn render(self, _: &mut Window, _cx: &mut App) -> impl IntoElement {
        let frame = div()
            .relative()
            .p(FLOWING_BORDER_WIDTH)
            .rounded(self.radius + FLOWING_BORDER_WIDTH);

        if !self.highlighted {
            return frame.child(self.child).into_any_element();
        }

        let radius = self.radius.as_f32();

        frame
            .child(
                div()
                    .rounded(self.radius)
                    .overflow_hidden()
                    .child(self.child),
            )
            .with_animation(
                self.animation_id,
                Animation::new(FLOWING_DURATION).repeat(),
                move |this, delta| {
                    this.child(
                        canvas(
                            |_, _, _| (),
                            move |bounds, _, window, _| {
                                paint_flowing_light(bounds, radius, delta, window);
                            },
                        )
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full(),
                    )
                },
            )
            .into_any_element()
    }
}

#[derive(Clone, Copy)]
struct PointF {
    x: f32,
    y: f32,
}

/// 位相 `phase`（0.0〜1.0）でのスペクトラム色。
fn spectrum_color(phase: f32) -> Hsla {
    let scaled = phase.rem_euclid(1.0) * (FLOWING_SPECTRUM.len() - 1) as f32;
    let index = (scaled.floor() as usize).min(FLOWING_SPECTRUM.len() - 2);
    let t = scaled - index as f32;
    let from = FLOWING_SPECTRUM[index];
    let to = FLOWING_SPECTRUM[index + 1];
    Hsla::from(Rgba {
        r: from[0] + (to[0] - from[0]) * t,
        g: from[1] + (to[1] - from[1]) * t,
        b: from[2] + (to[2] - from[2]) * t,
        a: 1.0,
    })
}

/// 境界ぼかしを模した滲みの不透明度。
fn glow_opacity(distance_from_outer_edge: f32) -> f32 {
    let normal = |x: f32| {
        // Abramowitz-Stegun の近似式。
        let sign = if x < 0.0 { -1.0 } else { 1.0 };
        let x = x.abs() / std::f32::consts::SQRT_2;
        let t = 1.0 / (1.0 + 0.3275911 * x);
        let y = 1.0
            - (((((1.061_405_4 * t - 1.453_152) * t) + 1.421_413_7) * t - 0.284_496_72) * t
                + 0.254_829_6)
                * t
                * (-x * x).exp();
        0.5 * (1.0 + sign * y)
    };
    let stroke = 3.0;
    let z = distance_from_outer_edge / GLOW_SIGMA;
    let profile = normal(z) - normal((distance_from_outer_edge - stroke) / GLOW_SIGMA);
    GLOW_PEAK_OPACITY * profile
}

/// 流光の滲みと縁を描く。
fn paint_flowing_light(bounds: Bounds<Pixels>, radius: f32, phase: f32, window: &mut Window) {
    let rect = RectF {
        left: bounds.origin.x.as_f32(),
        top: bounds.origin.y.as_f32(),
        right: bounds.origin.x.as_f32() + bounds.size.width.as_f32(),
        bottom: bounds.origin.y.as_f32() + bounds.size.height.as_f32(),
    };
    let base_radius = radius + FLOWING_BORDER_WIDTH.as_f32();
    let width = rect.right - rect.left;
    let height = rect.bottom - rect.top;
    if width <= 0.0 || height <= 0.0 {
        return;
    }

    let segments = SegmentCounts::for_rect(width, height);

    // 滲みは縁の外側と内側へ広がる。
    let outer_end = GLOW_INNER_REACH;
    let mut d = -GLOW_OUTER_REACH;
    while d < outer_end - 0.001 {
        let d0 = d;
        let d1 = (d + GLOW_BAND_WIDTH).min(outer_end);
        let center = (d0 + d1) / 2.0;
        let alpha = glow_opacity(center);
        if alpha > 0.002 {
            paint_band(
                &rect,
                base_radius,
                Band {
                    outer_inset: d0,
                    inner_inset: d1,
                    opacity: alpha,
                },
                phase,
                segments,
                window,
            );
        }
        d = d1;
    }

    // 縁の光。
    paint_band(
        &rect,
        base_radius,
        Band {
            outer_inset: 0.0,
            inner_inset: FLOWING_BORDER_WIDTH.as_f32(),
            opacity: 1.0,
        },
        phase,
        segments,
        window,
    );
}

#[derive(Clone, Copy)]
struct SegmentCounts {
    horizontal: usize,
    vertical: usize,
    corner: usize,
}

impl SegmentCounts {
    fn for_rect(width: f32, height: f32) -> Self {
        Self {
            horizontal: ((width / 24.0).ceil() as usize).clamp(8, 56),
            vertical: ((height / 24.0).ceil() as usize).clamp(2, 16),
            corner: 6,
        }
    }
}

struct RectF {
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
}

/// 縮小・拡大した角丸矩形の周上の点を、各辺と角で同じ分割数になるように返す。
fn boundary_points(
    rect: &RectF,
    base_radius: f32,
    inset: f32,
    counts: SegmentCounts,
    corner_segments: usize,
) -> Vec<PointF> {
    let left = rect.left + inset;
    let top = rect.top + inset;
    let right = rect.right - inset;
    let bottom = rect.bottom - inset;
    let width = right - left;
    let height = bottom - top;
    let radius = (base_radius - inset).clamp(0.0, width.min(height) / 2.0);
    let mut points = Vec::new();

    // 上辺 → 右上角 → 右辺 → 右下角 → 下辺 → 左下角 → 左辺 → 左上角。
    push_line(
        &mut points,
        PointF {
            x: left + radius,
            y: top,
        },
        PointF {
            x: right - radius,
            y: top,
        },
        counts.horizontal,
    );
    push_arc(
        &mut points,
        right - radius,
        top + radius,
        radius,
        -std::f32::consts::FRAC_PI_2,
        corner_segments,
    );
    push_line(
        &mut points,
        PointF {
            x: right,
            y: top + radius,
        },
        PointF {
            x: right,
            y: bottom - radius,
        },
        counts.vertical,
    );
    push_arc(
        &mut points,
        right - radius,
        bottom - radius,
        radius,
        0.0,
        corner_segments,
    );
    push_line(
        &mut points,
        PointF {
            x: right - radius,
            y: bottom,
        },
        PointF {
            x: left + radius,
            y: bottom,
        },
        counts.horizontal,
    );
    push_arc(
        &mut points,
        left + radius,
        bottom - radius,
        radius,
        std::f32::consts::FRAC_PI_2,
        corner_segments,
    );
    push_line(
        &mut points,
        PointF {
            x: left,
            y: bottom - radius,
        },
        PointF {
            x: left,
            y: top + radius,
        },
        counts.vertical,
    );
    push_arc(
        &mut points,
        left + radius,
        top + radius,
        radius,
        std::f32::consts::PI,
        corner_segments,
    );
    points
}

fn push_line(points: &mut Vec<PointF>, from: PointF, to: PointF, segments: usize) {
    for i in 0..segments {
        let t = i as f32 / segments as f32;
        points.push(PointF {
            x: from.x + (to.x - from.x) * t,
            y: from.y + (to.y - from.y) * t,
        });
    }
}

fn push_arc(points: &mut Vec<PointF>, cx: f32, cy: f32, radius: f32, start: f32, segments: usize) {
    for i in 0..segments {
        let angle = start + (std::f32::consts::FRAC_PI_2) * i as f32 / segments as f32;
        points.push(PointF {
            x: cx + radius * angle.cos(),
            y: cy + radius * angle.sin(),
        });
    }
}

/// 滲みまたは縁の1本の帯。
#[derive(Clone, Copy)]
struct Band {
    outer_inset: f32,
    inner_inset: f32,
    opacity: f32,
}

fn paint_band(
    rect: &RectF,
    base_radius: f32,
    band: Band,
    phase: f32,
    counts: SegmentCounts,
    window: &mut Window,
) {
    let Band {
        outer_inset,
        inner_inset,
        opacity,
    } = band;
    let inner_margin = outer_inset.max(inner_inset);
    if rect.right - rect.left <= inner_margin * 2.0 || rect.bottom - rect.top <= inner_margin * 2.0
    {
        return;
    }
    let corner_segments = if opacity < 0.999 {
        counts.corner.min(4)
    } else {
        counts.corner
    };
    let outer_points = boundary_points(rect, base_radius, outer_inset, counts, corner_segments);
    let inner_points = boundary_points(rect, base_radius, inner_inset, counts, corner_segments);
    let count = outer_points.len();
    let cx = (rect.left + rect.right) / 2.0;
    let cy = (rect.top + rect.bottom) / 2.0;

    for i in 0..count {
        let next = (i + 1) % count;
        let o0 = outer_points[i];
        let o1 = outer_points[next];
        let i0 = inner_points[i];
        let i1 = inner_points[next];
        let mx = (o0.x + o1.x + i0.x + i1.x) / 4.0;
        let my = (o0.y + o1.y + i0.y + i1.y) / 4.0;
        let angle = (my - cy).atan2(mx - cx);
        let color = spectrum_color(angle / TAU - phase).opacity(opacity);

        let mut builder = PathBuilder::fill();
        builder.add_polygon(
            &[
                point(px(o0.x), px(o0.y)),
                point(px(o1.x), px(o1.y)),
                point(px(i1.x), px(i1.y)),
                point(px(i0.x), px(i0.y)),
            ],
            true,
        );
        if let Ok(path) = builder.build() {
            window.paint_path(path, color);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{boundary_points, glow_opacity, spectrum_color, SegmentCounts, FLOWING_SPECTRUM};

    #[test]
    fn spectrum_color_wraps_at_one_cycle() {
        let blue = spectrum_color(0.0);
        assert_eq!(blue, spectrum_color(1.0));
        assert_eq!(spectrum_color(2.5), spectrum_color(0.5));
    }

    #[test]
    fn spectrum_color_interpolates_rgb_entries() {
        let step = 1.0 / (FLOWING_SPECTRUM.len() - 1) as f32;
        let middle = spectrum_color(step / 2.0);
        let from = spectrum_color(0.0);
        assert!(middle.h != from.h);
        assert!((middle.a - 1.0).abs() < f32::EPSILON);
    }

    #[test]
    fn glow_is_strongest_near_the_edge_and_fades_outward() {
        let near = glow_opacity(0.0);
        let far = glow_opacity(-7.5);
        assert!(near > 0.2);
        assert!(far < 0.03);
    }

    #[test]
    fn boundary_points_have_matching_counts_for_outer_and_inner() {
        let rect = super::RectF {
            left: 0.0,
            top: 0.0,
            right: 400.0,
            bottom: 120.0,
        };
        let counts = SegmentCounts::for_rect(400.0, 120.0);
        let outer = boundary_points(&rect, 20.0, -2.0, counts, 4);
        let inner = boundary_points(&rect, 20.0, 2.0, counts, 4);
        assert_eq!(outer.len(), inner.len());
        assert!(!outer.is_empty());
    }
}
