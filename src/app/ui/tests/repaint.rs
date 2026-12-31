use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use adrenaline_ui::*;
use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Platform, PlatformError, WindowAdapter, WindowEvent};
use slint::{
    ComponentHandle, Image, LogicalPosition, ModelRc, PhysicalSize, Rgb8Pixel, SharedPixelBuffer,
    VecModel,
};

const SIZE: PhysicalSize = PhysicalSize {
    width: 1500,
    height: 1000,
};
const HOVERS: usize = 60;
const PAGES: [Page; 9] = [
    Page::Songs,
    Page::Albums,
    Page::Artists,
    Page::Playlist,
    Page::Inbox,
    Page::Checkup,
    Page::Settings,
    Page::Statistics,
    Page::Changes,
];

#[derive(Debug, Clone, Copy)]
enum View {
    Page(Page),
    Large,
    Mini,
}

struct Screen {
    window: Rc<MinimalSoftwareWindow>,
    time: Rc<Cell<Duration>>,
}

impl Platform for Screen {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        Ok(self.window.clone())
    }

    fn duration_since_start(&self) -> Duration {
        self.time.get()
    }
}

/// Whatever is hovered, repainting only what changed has to look like repainting everything.
#[test]
fn hovering_never_damages_what_lies_beside() {
    let window = MinimalSoftwareWindow::new(RepaintBufferType::ReusedBuffer);
    let time = Rc::new(Cell::new(Duration::ZERO));
    slint::platform::set_platform(Box::new(Screen {
        window: window.clone(),
        time: time.clone(),
    }))
    .unwrap();
    let app = App::new().unwrap();
    app.show().unwrap();
    fill(&app);

    let mut whole = vec![Rgb8Pixel::default(); (SIZE.width * SIZE.height) as usize];
    let mut screens = [whole.clone(), whole.clone()];
    let paint = |buffer: &mut [Rgb8Pixel], kind| {
        time.set(time.get() + Duration::from_secs(1));
        slint::platform::update_timers_and_animations();
        window.request_redraw();
        window.draw_if_needed(|renderer| {
            renderer.set_repaint_buffer_type(kind);
            renderer.render(buffer, SIZE.width as usize);
        });
    };
    for scale_factor in [1.0, 1.1, 1.25, 1.5] {
        app.global::<Shell>().set_deck_open(false);
        app.global::<Shell>().set_mini(false);
        window.dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor });
        window.set_size(SIZE);
        let pages = PAGES.map(View::Page).into_iter();
        for view in pages.chain([View::Large, View::Mini]) {
            let shell = app.global::<Shell>();
            match view {
                View::Page(page) => shell.set_page(page),
                View::Large => shell.set_deck_open(true),
                View::Mini => shell.set_mini(true),
            }
            for hover in 0..HOVERS {
                let along = |step: usize, length: u32| {
                    (hover * step % 100) as f32 / 100.0 * length as f32 / scale_factor
                };
                let position = LogicalPosition::new(along(37, SIZE.width), along(61, SIZE.height));
                window.dispatch_event(WindowEvent::PointerMoved { position });
                if hover % 9 == 0 {
                    window.dispatch_event(WindowEvent::PointerScrolled {
                        position,
                        delta_x: 0.0,
                        delta_y: -13.3,
                    });
                }
                paint(&mut screens[hover % 2], RepaintBufferType::SwappedBuffers);
            }
            paint(&mut whole, RepaintBufferType::NewBuffer);
            let last = &screens[(HOVERS - 1) % 2];
            let damaged = std::iter::zip(last, &whole)
                .filter(|(shown, wanted)| shown != wanted)
                .count();
            assert_eq!(damaged, 0, "damaged pixels in {view:?} at {scale_factor}");
        }
    }
}

fn fill(app: &App) {
    let mut cover = SharedPixelBuffer::<Rgb8Pixel>::new(8, 8);
    cover.make_mut_slice().fill(Rgb8Pixel::new(200, 120, 90));
    let cover = Image::from_rgb8(cover);
    let songs = ModelRc::new(VecModel::from_iter((0..40).map(|number| SongRow {
        title: format!("Song {number}").into(),
        artist: "Artist".into(),
        has_cover: true,
        cover: cover.clone(),
        ..Default::default()
    })));
    app.global::<Songs>().set_rows(songs.clone());
    app.global::<Songs>().set_count(40);
    app.global::<Queue>().set_rows(songs);
    let groups = app.global::<Groups>();
    groups.set_cards(ModelRc::new(VecModel::from_iter((0..40).map(|number| {
        GroupCard {
            title: format!("Album {number}").into(),
            has_cover: true,
            cover: cover.clone(),
            ..Default::default()
        }
    }))));
    groups.set_count(40);
    groups.set_open(1);
    groups.set_album_length(3);
    groups.set_colour(slint::Color::from_rgb_u8(190, 120, 110));
    let deck = app.global::<Deck>();
    deck.set_has_song(true);
    deck.set_title("Song".into());
    deck.set_artist("Artist".into());
    deck.set_has_cover(true);
    deck.set_cover(cover);
}
