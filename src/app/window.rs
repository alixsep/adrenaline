use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use slint::platform::{PointerEventButton, WindowEvent};
use slint::winit_030::WinitWindowAccessor;
use slint::winit_030::winit::error::ExternalError;
use slint::winit_030::winit::event::WindowEvent as SystemEvent;
use slint::winit_030::winit::window::{ResizeDirection, Window};
use slint::{
    CloseRequestResponse, ComponentHandle, LogicalPosition, LogicalSize, PhysicalSize, Weak,
};

use crate::errors::report;
use crate::session::{Session, with_session};
use crate::system;
use crate::touchpad::Touchpad;
use crate::{App, Shell};

const RESIZE_DIRECTIONS: [ResizeDirection; 8] = [
    ResizeDirection::North,
    ResizeDirection::South,
    ResizeDirection::West,
    ResizeDirection::East,
    ResizeDirection::NorthWest,
    ResizeDirection::NorthEast,
    ResizeDirection::SouthWest,
    ResizeDirection::SouthEast,
];

const SQUARE: [f32; 2] = [160.0, 160.0];
const BAR: [f32; 2] = [480.0, 136.0];
const COLUMN: [f32; 2] = [260.0, 700.0];
const TIME_TO_SETTLE: Duration = Duration::from_millis(600);

pub type AskedSize = Cell<Option<(LogicalSize, Instant)>>;

pub fn connect(app: &App, session: &Rc<Session>) {
    let shell = app.global::<Shell>();
    let with_app = |action: fn(&App)| {
        let app = app.as_weak();
        move || {
            if let Some(app) = app.upgrade() {
                action(&app);
            }
        }
    };
    shell.on_minimize(with_app(|app| set_minimized(app, true)));
    shell.on_toggle_maximize(with_app(|app| {
        app.window()
            .with_winit_window(|window| window.set_maximized(!window.is_maximized()));
    }));
    shell.on_toggle_mini(session.on(Session::toggle_mini));
    shell.on_scale_changed(session.on(Session::renew_covers));
    shell.on_change_shape(session.on(Session::change_mini_shape));
    let weak = app.as_weak();
    let closing = session.clone();
    shell.on_close(move || {
        if let Some(app) = weak.upgrade().filter(|_| closing.may_close()) {
            closing.hide_texture(true);
            let _ = app.hide();
            closing.quit_unless_in_tray();
        }
    });
    let closing = session.clone();
    app.window()
        .on_close_requested(move || match closing.may_close() {
            true => {
                closing.hide_texture(true);
                closing.quit_unless_in_tray();
                CloseRequestResponse::HideWindow
            }
            false => CloseRequestResponse::KeepWindowShown,
        });
    shell.on_drag(with_app(|app| {
        hand_pointer_to_system(app, Window::drag_window)
    }));
    let weak = app.as_weak();
    shell.on_resize(move |edge| {
        let direction = RESIZE_DIRECTIONS[edge as usize];
        if let Some(app) = weak.upgrade() {
            hand_pointer_to_system(&app, |window| window.drag_resize_window(direction));
        }
    });
    let weak = app.as_weak();
    let session = session.clone();
    let mut touchpad = Touchpad::new(app.as_weak());
    app.window().on_winit_window_event(move |window, event| {
        if let SystemEvent::Occluded(hidden) = event {
            session.hide_texture(*hidden);
        }
        if let SystemEvent::Focused(in_use) = event {
            session.use_texture(*in_use);
        }
        if let SystemEvent::Resized(size) = event
            && let Some(app) = weak.upgrade()
            && let Some(maximized) = window.with_winit_window(Window::is_maximized)
        {
            app.global::<Shell>().set_maximized(maximized);
            let size = PhysicalSize::new(size.width, size.height).to_logical(window.scale_factor());
            with_session(move |session| session.note_size(size, maximized));
        }
        touchpad.handle(window, event)
    });
}

impl Session {
    pub fn show_mini(&self) {
        self.show_window();
        if !self.settings.borrow().window.mini {
            self.toggle_mini();
        }
    }

    fn toggle_mini(&self) {
        self.settings.borrow_mut().window.mini ^= true;
        self.restore_size();
    }

    fn restore_size(&self) {
        let Some(app) = self.app.upgrade() else {
            return;
        };
        let (window, mini_size) = {
            let settings = self.settings.borrow();
            (settings.window.clone(), settings.mini_size)
        };
        app.global::<Shell>().set_mini(window.mini);
        set_maximized(&app, false);
        if window.mini {
            self.resize(logical(mini_size));
        } else {
            self.resize(logical(window.size));
            set_maximized(&app, window.maximized);
        }
    }

    fn change_mini_shape(&self) {
        let [width, height] = self.settings.borrow().mini_size;
        let shape = match width / height {
            ratio if ratio > 1.5 => COLUMN,
            ratio if ratio < 0.67 => SQUARE,
            _ => BAR,
        };
        self.settings.borrow_mut().mini_size = shape;
        self.resize(logical(shape));
    }

    fn note_size(&self, size: LogicalSize, maximized: bool) {
        let Some(app) = self.app.upgrade() else {
            return;
        };
        let mut settings = self.settings.borrow_mut();
        let is_mini = settings.window.mini;
        if maximized {
            settings.window.maximized |= !is_mini;
            return;
        }
        let was_maximized = !is_mini && std::mem::take(&mut settings.window.maximized);
        let earlier = logical(settings.window.size);
        let asked = self.asked_size.get();
        let asked = asked.filter(|(_, moment)| moment.elapsed() < TIME_TO_SETTLE);
        match asked {
            Some((asked, _)) if differs(asked, size) => {
                drop(settings);
                app.window().set_size(asked);
            }
            None if was_maximized && differs(earlier, size) => {
                drop(settings);
                self.resize(earlier);
            }
            _ if is_mini => settings.mini_size = [size.width, size.height],
            _ => settings.window.size = [size.width, size.height],
        }
    }

    /// The desktop can still answer with an earlier size afterwards, which `note_size` then corrects.
    fn resize(&self, size: LogicalSize) {
        if let Some(app) = self.app.upgrade() {
            self.asked_size.set(Some((size, Instant::now())));
            app.window().set_size(size);
        }
    }

    /// Wayland has no hidden windows: one that comes back from the tray is a new one.
    pub fn open_window(&self) {
        if let Some(app) = self.app.upgrade() {
            if !app.window().has_winit_window() {
                self.restore_size();
                self.asked_size.set(None);
            }
            report("window", app.show());
            show_icon_once_open(&app);
        }
    }

    pub fn show_window(&self) {
        self.open_window();
        let Some(app) = self.app.upgrade() else {
            return;
        };
        set_minimized(&app, false);
        app.window().with_winit_window(Window::focus_window);
        self.reveal_texture();
    }
}

fn show_icon_once_open(app: &App) {
    let app = app.as_weak();
    let opened = slint::spawn_local(async move {
        let app = app.upgrade()?;
        system::show_icon(app.window().winit_window().await.ok()?.as_ref());
        Some(())
    });
    report("window", opened);
}

/// Slint takes a request back when an earlier resize arrives after it, so an open window is asked directly.
/// Asks the system itself: Slint keeps taking a window for minimized once it was, because Wayland never tells when it
/// comes back.
fn set_minimized(app: &App, minimized: bool) {
    app.window()
        .with_winit_window(|window| window.set_minimized(minimized));
}

fn set_maximized(app: &App, maximized: bool) {
    let asked = app
        .window()
        .with_winit_window(|window| window.set_maximized(maximized));
    if asked.is_none() {
        app.window().set_maximized(maximized);
    }
}

fn logical([width, height]: [f32; 2]) -> LogicalSize {
    LogicalSize::new(width, height)
}

fn differs(one: LogicalSize, other: LogicalSize) -> bool {
    (one.width - other.width).abs() > 1.0 || (one.height - other.height).abs() > 1.0
}

fn hand_pointer_to_system(app: &App, start: impl FnOnce(&Window) -> Result<(), ExternalError>) {
    if let Some(Err(error)) = app.window().with_winit_window(start) {
        eprintln!("window: {error}");
    }
    release_pointer_later(app.as_weak());
}

fn release_pointer_later(app: Weak<App>) {
    let _ = app.upgrade_in_event_loop(|app| {
        let button = PointerEventButton::Left;
        app.window().dispatch_event(WindowEvent::PointerReleased {
            position: LogicalPosition::default(),
            button,
        });
        app.window().dispatch_event(WindowEvent::PointerExited);
    });
}
