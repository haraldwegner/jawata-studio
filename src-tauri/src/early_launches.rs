//! The launches that reach the first studio before it has finished its construction. They are held, and delivered in
//! the order they arrived once the studio is open.

use std::sync::Mutex;

struct State {
    open: bool,
    held: Vec<Vec<String>>,
}

pub struct EarlyLaunches {
    state: Mutex<State>,
}

impl EarlyLaunches {
    pub fn new() -> EarlyLaunches {
        EarlyLaunches {
            state: Mutex::new(State { open: false, held: Vec::new() }),
        }
    }

    pub fn deliver(&self, argv: Vec<String>, run: impl Fn(Vec<String>)) {
        {
            let mut state = self.state.lock().unwrap();
            if !state.open {
                state.held.push(argv);
                return;
            }
        }
        run(argv);
    }

    pub fn open(&self, run: impl Fn(Vec<String>)) {
        loop {
            let batch = {
                let mut state = self.state.lock().unwrap();
                if state.held.is_empty() {
                    state.open = true;
                    return;
                }
                std::mem::take(&mut state.held)
            };
            for argv in batch {
                run(argv);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::EarlyLaunches;
    use std::sync::Mutex;

    fn argv(text: &str) -> Vec<String> {
        vec![text.to_string()]
    }

    #[test]
    fn a_launch_before_open_is_held_and_not_run() {
        let early = EarlyLaunches::new();
        let seen = Mutex::new(Vec::new());
        let run = |a: Vec<String>| seen.lock().unwrap().push(a);
        early.deliver(argv("first"), run);
        early.deliver(argv("second"), run);
        let ran = seen.lock().unwrap().clone();
        assert!(ran.is_empty(), "a launch before open was run: {:?}", ran);
    }

    #[test]
    fn open_runs_the_held_launches_in_arrival_order_once() {
        let early = EarlyLaunches::new();
        let seen = Mutex::new(Vec::new());
        let run = |a: Vec<String>| seen.lock().unwrap().push(a);
        early.deliver(argv("first"), run);
        early.deliver(argv("second"), run);
        early.open(run);
        assert_eq!(*seen.lock().unwrap(), vec![argv("first"), argv("second")], "held launches after open");
        early.open(run);
        assert_eq!(seen.lock().unwrap().len(), 2, "a second open ran launches again");
    }

    #[test]
    fn a_launch_after_open_runs_at_once() {
        let early = EarlyLaunches::new();
        let seen = Mutex::new(Vec::new());
        let run = |a: Vec<String>| seen.lock().unwrap().push(a);
        early.open(run);
        early.deliver(argv("late"), run);
        assert_eq!(*seen.lock().unwrap(), vec![argv("late")], "the launch was not run before deliver returned");
    }

    #[test]
    fn launches_delivered_while_it_opens_are_none_lost_and_none_twice() {
        let early = EarlyLaunches::new();
        let seen = Mutex::new(Vec::new());
        let run = |a: Vec<String>| seen.lock().unwrap().push(a);
        std::thread::scope(|scope| {
            for t in 0..8 {
                let early = &early;
                scope.spawn(move || {
                    for i in 0..25 {
                        early.deliver(argv(&format!("launch-{t}-{i}")), run);
                    }
                });
            }
            early.open(run);
        });
        let mut got = seen.lock().unwrap().clone();
        got.sort();
        got.dedup();
        let ran = seen.lock().unwrap().len();
        assert_eq!(ran, 200, "the launches run: {}", ran);
        assert_eq!(got.len(), 200, "distinct launches run");
    }
}
