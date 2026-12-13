//! 選択中メニューなど重要な状態を囲む流光枠。
//!
//! Google の流光デザイン（グラデーションの縁が巡る表現）を、GPUI で再現する。
//! 強調しないときは透明な枠を確保して見た目と大きさを変えず、レイアウトシフトを起こさない。
//! 動きの不要な設定ではアニメーションが開始状態のまま描画され、静止したグラデーションになる。

use std::time::Duration;

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::*;

/// 流光枠の太さ。
const FLOWING_BORDER_WIDTH: Pixels = px(3.0);
/// 流光が1周する時間。
const FLOWING_DURATION: Duration = Duration::from_secs(4);
/// グラデーションの始点色。`#217bfe`。
const FLOWING_BLUE: Hsla = hsla(0.5988, 0.9910, 0.5627, 1.0);
/// グラデーションの中間色。`#078efb`。
const FLOWING_SKY: Hsla = hsla(0.5745, 0.9683, 0.5059, 1.0);
/// グラデーションの終点色。`#ac87eb`。
const FLOWING_PURPLE: Hsla = hsla(0.7283, 0.7143, 0.7255, 1.0);
/// 流光が巡る色の並び。
const FLOWING_COLORS: [Hsla; 3] = [FLOWING_BLUE, FLOWING_SKY, FLOWING_PURPLE];

/// 流光枠で子要素を囲むラッパー。
#[derive(IntoElement)]
pub struct FlowingLightFrame {
    animation_id: ElementId,
    highlighted: bool,
    radius: Pixels,
    child: AnyElement,
}

impl FlowingLightFrame {
    pub fn with_radius(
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
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let frame = div()
            .p(FLOWING_BORDER_WIDTH)
            .rounded(self.radius + FLOWING_BORDER_WIDTH);

        if !self.highlighted {
            return frame.child(self.child).into_any_element();
        }

        // 子要素の塗りが半透明でもグラデーションが内部まで透けないよう、
        // 不透明な背景で背後を覆う。
        let inner = div()
            .rounded(self.radius)
            .overflow_hidden()
            .bg(cx.theme().background)
            .child(self.child);

        frame
            .child(inner)
            .shadow_sm()
            .with_animation(
                self.animation_id,
                Animation::new(FLOWING_DURATION).repeat(),
                |this, delta| this.bg(flowing_background(delta)),
            )
            .into_any_element()
    }
}

/// 位相 `delta`（0.0〜1.0）での流光グラデーション。
///
/// 色は青・空色・紫を巡り、角度は1周で360度回るため、端点では滑らかにつながる。
fn flowing_background(delta: f32) -> Background {
    linear_gradient(
        135.0 + delta * 360.0,
        linear_color_stop(flowing_color(delta), 0.0),
        linear_color_stop(flowing_color(delta + 0.5), 1.0),
    )
}

/// 位相 `phase` での色。巡回するため 1.0 は 0.0 と同じ色になる。
fn flowing_color(phase: f32) -> Hsla {
    let scaled = phase.rem_euclid(1.0) * FLOWING_COLORS.len() as f32;
    let index = scaled.floor() as usize % FLOWING_COLORS.len();
    let next = (index + 1) % FLOWING_COLORS.len();
    lerp_hsla(FLOWING_COLORS[index], FLOWING_COLORS[next], scaled.fract())
}

fn lerp_hsla(from: Hsla, to: Hsla, t: f32) -> Hsla {
    Hsla {
        h: from.h + (to.h - from.h) * t,
        s: from.s + (to.s - from.s) * t,
        l: from.l + (to.l - from.l) * t,
        a: from.a + (to.a - from.a) * t,
    }
}
