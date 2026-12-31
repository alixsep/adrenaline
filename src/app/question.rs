use std::rc::Rc;

use slint::ComponentHandle;

use crate::session::Session;
use crate::{App, Question};

pub type WhenAgreed = Box<dyn FnOnce(&Session)>;

impl Session {
    pub fn connect_question(self: &Rc<Self>, app: &App) {
        app.global::<Question>().on_agreed(self.on(|session| {
            let when_agreed = session.question.take();
            if let Some(when_agreed) = when_agreed {
                when_agreed(session);
            }
        }));
    }

    /// The answer repeats what will happen, so that nobody has to read the question twice.
    pub fn ask(
        &self,
        title: &str,
        message: &str,
        answer: &str,
        when_agreed: impl FnOnce(&Self) + 'static,
    ) {
        let Some(app) = self.app.upgrade() else {
            return;
        };
        let question = app.global::<Question>();
        question.set_title(title.into());
        question.set_message(message.into());
        question.set_answer(answer.into());
        *self.question.borrow_mut() = Some(Box::new(when_agreed));
        question.set_open(true);
        self.focus_keys();
    }
}
