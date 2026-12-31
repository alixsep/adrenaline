use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use slint::ComponentHandle;

use crate::session::Session;
use crate::{App, Places};

/// Where every list was left, counted in rows from its top.
#[derive(Default)]
pub struct LeftPlaces(RefCell<HashMap<String, f32>>);

impl LeftPlaces {
    pub fn row(&self, place: &str) -> f32 {
        self.0.borrow().get(place).copied().unwrap_or_default()
    }

    pub fn set(&self, place: &str, row: f32) {
        self.0.borrow_mut().insert(place.to_owned(), row);
    }

    pub fn set_if_new(&self, place: &str, row: f32) {
        self.0.borrow_mut().entry(place.to_owned()).or_insert(row);
    }
}

impl Session {
    pub fn connect_places(self: &Rc<Self>, app: &App) {
        let places = app.global::<Places>();
        let session = self.clone();
        places.on_left(move |place| session.places.row(&place));
        let session = self.clone();
        places.on_leave(move |place, row| session.places.set(&place, row));
    }
}
