//! Decides what to ask OBS next and what to tell the app. Pure logic: `main` carries out the steps.
//!
//! OBS only remembers *that* a split was asked for, not how often, and it drops a split that is
//! still waiting for its keyframe when it is told to stop. So requests are handed over one at a
//! time, each after OBS has answered the one before.
use skulltape_types::recorder::Event;
use std::{collections::VecDeque, path::PathBuf};

#[derive(Debug)]
pub enum Input {
    // From the app.
    Split,
    /// Also sent when stdin closes.
    Stop,
    // Answers from OBS.
    /// The first keyframe of the first file has been written.
    FirstKeyframe {
        at: u64,
    },
    /// The old file is closed, and `next` holds its first keyframe.
    FileChanged {
        next: PathBuf,
        at: u64,
    },
    /// The output is over and its file closed. `code` is 0 unless something broke.
    Ended {
        code: i32,
    },
}

#[derive(Debug, PartialEq)]
pub enum Step {
    AskSplit,
    AskStop,
    Tell(Event),
    /// All done, exit with code 0.
    Finish(Event),
    /// OBS ended the recording by itself.
    Broken {
        code: i32,
    },
}

pub struct Session {
    file: PathBuf,
    encoder: String,
    requests: VecDeque<Step>,
    /// OBS still owes an answer. True from the start, for the first keyframe.
    waiting: bool,
    stopping: bool,
}

impl Session {
    pub fn new(first_file: PathBuf, encoder: String) -> Self {
        Self {
            file: first_file,
            encoder,
            requests: VecDeque::new(),
            waiting: true,
            stopping: false,
        }
    }

    pub fn waiting(&self) -> bool {
        self.waiting
    }

    /// The steps to carry out, in order.
    pub fn handle(&mut self, input: Input) -> Vec<Step> {
        let mut steps = vec![];
        match input {
            Input::Split => self.requests.push_back(Step::AskSplit),
            Input::Stop => self.requests.push_back(Step::AskStop),
            Input::FirstKeyframe { at } => {
                self.waiting = false;
                steps.push(Step::Tell(Event::Started {
                    file: self.file.clone(),
                    started_at: at,
                    encoder: self.encoder.clone(),
                }));
            }
            Input::FileChanged { next, at } => {
                self.waiting = false;
                let file = std::mem::replace(&mut self.file, next.clone());
                steps.push(Step::Tell(Event::FileClosed {
                    file,
                    next,
                    next_started_at: at,
                }));
            }
            Input::Ended { code: 0 } if self.stopping => {
                return vec![Step::Finish(Event::Stopped {
                    file: self.file.clone(),
                })];
            }
            Input::Ended { code } => return vec![Step::Broken { code }],
        }
        if !self.waiting {
            if let Some(request) = self.requests.pop_front() {
                self.waiting = true;
                self.stopping = request == Step::AskStop;
                steps.push(request);
            }
        }
        steps
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session() -> Session {
        Session::new("a".into(), "enc".into())
    }

    fn changed(next: &str, at: u64) -> Input {
        Input::FileChanged {
            next: next.into(),
            at,
        }
    }

    fn started() -> Step {
        Step::Tell(Event::Started {
            file: "a".into(),
            started_at: 5,
            encoder: "enc".into(),
        })
    }

    fn closed(file: &str, next: &str, at: u64) -> Step {
        Step::Tell(Event::FileClosed {
            file: file.into(),
            next: next.into(),
            next_started_at: at,
        })
    }

    #[test]
    fn a_split_before_the_first_keyframe_waits_for_it() {
        let mut s = session();
        assert_eq!(s.handle(Input::Split), []);
        assert_eq!(
            s.handle(Input::FirstKeyframe { at: 5 }),
            [started(), Step::AskSplit]
        );
        assert_eq!(s.handle(changed("b", 9)), [closed("a", "b", 9)]);
    }

    #[test]
    fn quick_splits_each_get_their_own_file() {
        let mut s = session();
        s.handle(Input::FirstKeyframe { at: 5 });
        assert_eq!(s.handle(Input::Split), [Step::AskSplit]);
        assert_eq!(s.handle(Input::Split), []);
        assert_eq!(
            s.handle(changed("b", 9)),
            [closed("a", "b", 9), Step::AskSplit]
        );
        assert_eq!(s.handle(changed("c", 10)), [closed("b", "c", 10)]);
        assert!(!s.waiting());
    }

    #[test]
    fn stop_waits_for_the_splits_before_it() {
        let mut s = session();
        s.handle(Input::FirstKeyframe { at: 5 });
        s.handle(Input::Split);
        assert_eq!(s.handle(Input::Stop), []);
        assert_eq!(
            s.handle(changed("b", 9)),
            [closed("a", "b", 9), Step::AskStop]
        );
        let last = Step::Finish(Event::Stopped { file: "b".into() });
        assert_eq!(s.handle(Input::Ended { code: 0 }), [last]);
    }

    #[test]
    fn nothing_is_asked_after_stop() {
        let mut s = session();
        s.handle(Input::FirstKeyframe { at: 5 });
        assert_eq!(s.handle(Input::Stop), [Step::AskStop]);
        assert_eq!(s.handle(Input::Split), []);
        assert_eq!(s.handle(Input::Stop), []); // stdin closes after a Stop
    }

    #[test]
    fn an_end_nobody_asked_for_is_a_failure() {
        let mut s = session();
        s.handle(Input::FirstKeyframe { at: 5 });
        assert_eq!(
            s.handle(Input::Ended { code: 0 }),
            [Step::Broken { code: 0 }]
        );

        let mut s = session();
        s.handle(Input::FirstKeyframe { at: 5 });
        s.handle(Input::Stop);
        assert_eq!(
            s.handle(Input::Ended { code: -4 }),
            [Step::Broken { code: -4 }]
        );
    }
}
