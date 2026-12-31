use std::sync::{Arc, Weak};

use crate::session::{Session, with_session};

/// Work in the background, which ends early when this is dropped.
#[derive(Default)]
pub struct Task(Arc<()>);

#[derive(Clone)]
pub struct Wanted(Weak<()>);

impl Task {
    pub fn wanted(&self) -> Wanted {
        Wanted(Arc::downgrade(&self.0))
    }
}

impl Wanted {
    pub fn holds(&self) -> bool {
        self.0.strong_count() > 0
    }

    pub fn with_session(&self, action: impl FnOnce(&Session) + Send + 'static) {
        let wanted = self.clone();
        with_session(move |session| {
            if wanted.holds() {
                action(session);
            }
        });
    }
}
