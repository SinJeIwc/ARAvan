//! The bar that moves with the voice, and the mark below which nobody hears it.

use std::time::{Duration, Instant};

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::{ActiveTheme as _, h_flex};
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Role, Task, Window, div, relative};

use crate::look::{self, dp};
use crate::motion::Motion;
use crate::room::meter::Meter;
use crate::words::sound as say;

const TICKS: usize = 48;
const FRAME: Duration = Duration::from_micros(33_400);

pub struct Level {
    meter: Meter,
    /// From 0 to 1, where the bar ends. Nothing is kept back at 0.
    threshold: f32,
    is_shown: bool,
    /// Runs while somebody speaks and somebody looks.
    clock: Option<Task<()>>,
    before: Instant,
}

impl Level {
    pub fn new(cx: &App) -> Level {
        Level {
            meter: Meter::default(),
            threshold: 0.,
            is_shown: false,
            clock: None,
            before: cx.background_executor().now(),
        }
    }

    pub fn show(&mut self, is_shown: bool, cx: &mut Context<Self>) {
        self.is_shown = is_shown;
        self.clock = None;
        self.meter.arrive();
        self.wake(cx);
    }

    pub fn hear(&mut self, level: f32, cx: &mut Context<Self>) {
        self.meter.hear(level);
        if !self.is_shown || look::taste(cx).motion.allowed(cx) == Motion::Still {
            self.meter.arrive();
            cx.notify();
        } else {
            self.wake(cx);
        }
    }

    pub fn mark(&mut self, threshold: f32, cx: &mut Context<Self>) {
        self.threshold = threshold;
        cx.notify();
    }

    fn wake(&mut self, cx: &mut Context<Self>) {
        if self.clock.is_some() || !self.is_shown || self.meter.is_quiet() {
            return;
        }
        self.before = cx.background_executor().now();
        self.clock = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(FRAME).await;
                if !this.update(cx, Self::tick).unwrap_or(false) {
                    return;
                }
            }
        }));
    }

    /// Returns whether to go on.
    fn tick(&mut self, cx: &mut Context<Self>) -> bool {
        let now = cx.background_executor().now();
        let passed = (now - self.before).min(FRAME * 4).as_secs_f32();
        self.before = now;
        self.meter.step(passed);
        cx.notify();
        let goes_on = !self.meter.is_quiet();
        if !goes_on {
            self.clock = None;
        }
        goes_on
    }
}

impl Render for Level {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let level = self.meter.value();
        let is_kept_back = level > 0. && level < self.threshold;
        let theme = cx.theme();
        let (on, off) = (theme.primary, theme.muted);
        let on = if is_kept_back { on.opacity(0.4) } else { on };
        let ticks = (0..TICKS).map(|n| {
            let is_lit = n as f32 / (TICKS as f32) < level;
            let tick = div().flex_1().h(dp(14.)).rounded_full();
            tick.bg(if is_lit { on } else { off })
        });
        let mark = (self.threshold > 0.).then(|| {
            let mark = div().absolute().top_0().left(relative(self.threshold));
            let mark = mark.ml(dp(-3.)).w(dp(4.)).h_full().rounded_full();
            mark.bg(theme.foreground)
        });
        let label = match is_kept_back {
            true => say::LEVEL_BELOW,
            false => say::LEVEL,
        };
        h_flex()
            .id("level")
            .role(Role::Meter)
            .test_support()
            .aria_label(label)
            .aria_min_numeric_value(0.)
            .aria_max_numeric_value(100.)
            .aria_numeric_value(f64::from((level * 100.).round()))
            .relative()
            .h(dp(24.))
            .w_full()
            .gap(dp(4.))
            .children(ticks)
            .children(mark)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use gpui_kit::TestAppContext;

    use super::*;

    #[gpui_kit::test]
    fn bar_does_not_work_for_nobody(cx: &mut TestAppContext) {
        cx.update(look::init);
        let bar = cx.new(|cx| Level::new(cx));
        let times = Rc::new(Cell::new(0));
        let counted = times.clone();
        let count = move |_, _: &mut App| counted.set(counted.get() + 1);
        let _watching = cx.update(|cx| cx.observe(&bar, count));
        let speak = |loud, cx: &mut TestAppContext| {
            bar.update(cx, |bar, cx| bar.hear(loud, cx));
            times.set(0);
            for _ in 0..20 {
                cx.executor().advance_clock(FRAME);
                cx.run_until_parked();
            }
            times.get()
        };
        assert_eq!(speak(0.8, cx), 0);
        bar.update(cx, |bar, cx| bar.show(true, cx));
        assert!(speak(0.3, cx) > 5);
    }
}
