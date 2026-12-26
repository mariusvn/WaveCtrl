//! Heavy pictures are worked out off the threads that ask for them. Only the last question matters: while one is worked on, those that
//! follow replace one another, and the picture before stays on show until the next one is ready.

use std::sync::{Arc, Condvar, Mutex};

struct Waiting<Question> {
    question: Option<Question>,
    is_over: bool,
}

/// A thread that answers the last question asked. It ends with this.
pub struct Latest<Question> {
    shared: Arc<(Mutex<Waiting<Question>>, Condvar)>,
}

const NO_PANIC: &str = "working out a picture does not panic";

impl<Question: Send + 'static> Latest<Question> {
    pub fn new(mut answer: impl FnMut(Question) + Send + 'static) -> Latest<Question> {
        let shared = Arc::new((Mutex::new(Waiting { question: None, is_over: false }), Condvar::new()));
        let of_thread = shared.clone();
        std::thread::spawn(move || {
            let (waiting, called) = &*of_thread;
            loop {
                let question = {
                    let mut waiting = waiting.lock().expect(NO_PANIC);
                    loop {
                        if waiting.is_over {
                            return;
                        }
                        if let Some(question) = waiting.question.take() {
                            break question;
                        }
                        waiting = called.wait(waiting).expect(NO_PANIC);
                    }
                };
                answer(question);
            }
        });
        Latest { shared }
    }

    /// In place of a question that still waits.
    pub fn ask(&self, question: Question) {
        let (waiting, called) = &*self.shared;
        waiting.lock().expect(NO_PANIC).question = Some(question);
        called.notify_one();
    }
}

impl<Question> Drop for Latest<Question> {
    fn drop(&mut self) {
        let (waiting, called) = &*self.shared;
        if let Ok(mut waiting) = waiting.lock() {
            waiting.is_over = true;
        }
        called.notify_one();
    }
}

type Work = Box<dyn FnOnce() + Send>;
type Made<Key, Picture> = Arc<Mutex<Option<(Key, Arc<Picture>)>>>;

/// A picture that the interface needs, and what it was made for.
pub struct Sketch<Key, Picture> {
    /// Its thread starts with the first question.
    worker: Option<Latest<Work>>,
    asked: Option<Key>,
    made: Made<Key, Picture>,
}

impl<Key, Picture> Default for Sketch<Key, Picture> {
    fn default() -> Self {
        Sketch { worker: None, asked: None, made: Made::default() }
    }
}

impl<Key: PartialEq + Clone + Send + 'static, Picture: Send + Sync + 'static> Sketch<Key, Picture> {
    /// The last picture that is ready, with what it was made for: maybe not yet `key`, for which `make` is then called on another thread.
    /// The window is drawn again once it is ready.
    pub fn follow<Make: FnOnce() -> Picture + Send + 'static>(&mut self, ctx: &egui::Context, key: Key, prepare: impl FnOnce() -> Make) -> Option<(Key, Arc<Picture>)> {
        if self.asked.as_ref() != Some(&key) {
            self.asked = Some(key.clone());
            let (made, ctx, make) = (self.made.clone(), ctx.clone(), prepare());
            self.worker.get_or_insert_with(|| Latest::new(|work: Work| work())).ask(Box::new(move || {
                let picture = Arc::new(make());
                *made.lock().expect(NO_PANIC) = Some((key, picture));
                ctx.request_repaint();
            }));
        }
        self.made.lock().expect(NO_PANIC).clone()
    }

    /// The picture on show is not the one that was asked.
    pub fn is_late(&self) -> bool {
        self.asked.is_some() && self.made.lock().expect(NO_PANIC).as_ref().map(|(key, _)| key) != self.asked.as_ref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::player::tests::until;
    use std::sync::mpsc::channel;

    #[test]
    fn only_the_last_question_is_answered() {
        let (started, starts) = channel();
        let (release, released) = channel();
        let (answers, answered) = channel();
        let worker = Latest::new(move |question: u32| {
            started.send(()).unwrap();
            released.recv().unwrap();
            answers.send(question).unwrap();
        });
        worker.ask(1);
        starts.recv().unwrap();
        // asked while the first one is worked on
        (2..100).for_each(|question| worker.ask(question));
        release.send(()).unwrap();
        release.send(()).unwrap();
        assert_eq!([answered.recv().unwrap(), answered.recv().unwrap()], [1, 99]);
    }

    #[test]
    fn the_picture_before_stays_until_the_next_one() {
        let ctx = egui::Context::default();
        let mut sketch: Sketch<u32, String> = Sketch::default();
        let wait_for = |sketch: &mut Sketch<u32, String>, key: u32| {
            until("the picture is made", || sketch.follow(&ctx, key, || move || format!("picture {key}")).filter(|(made_for, _)| *made_for == key)).1
        };
        assert_eq!(*wait_for(&mut sketch, 1), "picture 1");
        let (release, released) = channel::<()>();
        let before = sketch.follow(&ctx, 2, || move || { released.recv().unwrap(); "picture 2".to_string() }).unwrap();
        assert_eq!((before.0, before.1.as_str(), sketch.is_late()), (1, "picture 1", true));
        release.send(()).unwrap();
        assert_eq!(*wait_for(&mut sketch, 2), "picture 2");
        assert!(!sketch.is_late());
    }
}
