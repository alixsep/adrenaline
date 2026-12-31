use std::collections::VecDeque;
use std::time::{Duration, Instant};

use slint::platform::{WindowEvent, WindowEventDispatchResult};
use slint::winit_030::EventResult;
use slint::winit_030::winit::event::{MouseScrollDelta, TouchPhase, WindowEvent as SystemEvent};
use slint::{ComponentHandle, LogicalPosition, Timer, Weak, Window};

use crate::{App, Wheel};

/// Wayland reports how far the fingers went, and Firefox and KDE's programs scroll this many times as far.
const REACH: f32 = 4.0;
/// The fingers' speed is their way within this time. Events that waited for a frame arrive at once, so the time between two of them says nothing.
const MEMORY: Duration = Duration::from_millis(80);
/// How far a glide goes, as the time its first speed would take.
const GLIDE_SECONDS: f32 = 0.325;
/// In pixels per second.
const SLOWEST_GLIDE: f32 = 40.0;
/// A window that was hidden for longer does not go on where it stopped.
const LONGEST_FRAME: Duration = Duration::from_millis(100);
const POINTER_REST: f32 = 8.0;

type Way = [f32; 2];

/// Scrolls with two fingers, and glides on when they leave the touchpad.
pub struct Touchpad {
    app: Weak<App>,
    pointer: LogicalPosition,
    swipe: Swipe,
    glide: Option<Glide>,
}

#[derive(Default)]
struct Swipe {
    moves: VecDeque<(Instant, Way)>,
}

struct Glide {
    speed: Way,
    place: LogicalPosition,
    last_frame: Instant,
}

impl Touchpad {
    pub fn new(app: Weak<App>) -> Self {
        Self {
            app,
            pointer: LogicalPosition::default(),
            swipe: Swipe::default(),
            glide: None,
        }
    }

    pub fn handle(&mut self, window: &Window, event: &SystemEvent) -> EventResult {
        let scale = f64::from(window.scale_factor());
        match event {
            SystemEvent::MouseWheel {
                delta: MouseScrollDelta::PixelDelta(way),
                phase,
                ..
            } => {
                let way = way.to_logical::<f32>(scale);
                self.follow(window, [way.x * REACH, way.y * REACH], *phase);
                return EventResult::PreventDefault;
            }
            SystemEvent::CursorMoved { position, .. } => {
                let position = position.to_logical(scale);
                self.pointer = LogicalPosition::new(position.x, position.y);
                self.glide.take_if(|glide| {
                    let (x, y) = (position.x - glide.place.x, position.y - glide.place.y);
                    x.hypot(y) > POINTER_REST
                });
            }
            SystemEvent::RedrawRequested => self.glide_on(window),
            SystemEvent::MouseWheel { .. }
            | SystemEvent::MouseInput { .. }
            | SystemEvent::KeyboardInput { .. }
            | SystemEvent::CursorLeft { .. } => self.glide = None,
            _ => {}
        }
        EventResult::Propagate
    }

    fn follow(&mut self, window: &Window, way: Way, phase: TouchPhase) {
        let Some(app) = self.app.upgrade() else {
            return;
        };
        let wheel = app.global::<Wheel>();
        let now = Instant::now();
        self.glide = None;
        if phase == TouchPhase::Started {
            self.swipe = Swipe::default();
            wheel.invoke_start_swipe();
        }
        if way != Way::default() {
            self.swipe.add(now, way);
            scroll(window, self.pointer, way);
        }
        if phase == TouchPhase::Ended && !wheel.get_turns_control() {
            self.glide = Some(Glide {
                speed: self.swipe.speed(now),
                place: self.pointer,
                last_frame: now,
            })
            .filter(Glide::is_moving);
            window.request_redraw();
        }
    }

    fn glide_on(&mut self, window: &Window) {
        let Some(glide) = &mut self.glide else {
            return;
        };
        let way = glide.advance(Instant::now());
        let goes_on = way.is_some_and(|way| scroll(window, glide.place, way));
        if !goes_on || !glide.is_moving() {
            self.glide = None;
            return;
        }
        let app = self.app.clone();
        // A request made before this frame is painted would count as done with it.
        Timer::single_shot(Duration::ZERO, move || {
            if let Some(app) = app.upgrade() {
                app.window().request_redraw();
            }
        });
    }
}

impl Swipe {
    fn add(&mut self, now: Instant, way: Way) {
        self.forget_before(now);
        self.moves.push_back((now, way));
    }

    fn speed(&mut self, now: Instant) -> Way {
        self.forget_before(now);
        [0, 1].map(|axis| {
            let way: f32 = self.moves.iter().map(|(_, way)| way[axis]).sum();
            way / MEMORY.as_secs_f32()
        })
    }

    fn forget_before(&mut self, now: Instant) {
        while (self.moves.front()).is_some_and(|(time, _)| now.duration_since(*time) > MEMORY) {
            self.moves.pop_front();
        }
    }
}

impl Glide {
    fn is_moving(&self) -> bool {
        self.speed[0].hypot(self.speed[1]) > SLOWEST_GLIDE
    }

    fn advance(&mut self, now: Instant) -> Option<Way> {
        let passed = now.duration_since(self.last_frame);
        self.last_frame = now;
        let kept = (-passed.as_secs_f32() / GLIDE_SECONDS).exp();
        let way = self.speed.map(|speed| speed * GLIDE_SECONDS * (1.0 - kept));
        self.speed = self.speed.map(|speed| speed * kept);
        (passed < LONGEST_FRAME).then_some(way)
    }
}

/// Tells whether anything took it.
fn scroll(window: &Window, position: LogicalPosition, [delta_x, delta_y]: Way) -> bool {
    let event = WindowEvent::PointerScrolled {
        position,
        delta_x,
        delta_y,
    };
    matches!(
        window.dispatch_event_with_result(event),
        Ok(WindowEventDispatchResult::Accepted)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const EVENT: Duration = Duration::from_millis(8);
    const STEP: Way = [0.0, 10.0];

    #[test]
    fn events_that_arrive_at_once_are_no_faster_than_the_fingers() {
        let start = Instant::now();
        let (mut steady, mut late) = (Swipe::default(), Swipe::default());
        for event in 0..20 {
            steady.add(start + EVENT * event, STEP);
            late.add(start + EVENT * (event / 4 * 4 + 3), STEP);
        }
        let end = start + EVENT * 19;
        let fingers = STEP[1] / EVENT.as_secs_f32();
        for swipe in [&mut steady, &mut late] {
            let speed = swipe.speed(end)[1];
            assert!((speed / fingers - 1.0).abs() < 0.25, "{speed}");
        }
        assert_eq!(steady.speed(end + 2 * MEMORY), Way::default());
    }

    #[test]
    fn a_glide_goes_as_far_whatever_the_frame_rate() {
        let start = Instant::now();
        let distance = |frame: Duration| {
            let mut glide = Glide {
                speed: [0.0, -2_000.0],
                place: LogicalPosition::default(),
                last_frame: start,
            };
            let mut now = start;
            let mut distance = 0.0;
            while glide.is_moving() {
                now += frame;
                distance += glide.advance(now).unwrap()[1];
            }
            distance
        };
        let (fast, slow) = (
            distance(Duration::from_millis(7)),
            distance(Duration::from_millis(33)),
        );
        assert!((fast / slow - 1.0).abs() < 0.01, "{fast} and {slow}");
        assert!((-650.0..-600.0).contains(&fast), "{fast}");
    }
}
