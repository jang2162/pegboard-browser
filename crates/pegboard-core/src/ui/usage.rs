//! What the recordings take on disk, remembered for a while. Counting reads every manifest and
//! every file of a running recording (about 80 ms with 2,000 recordings and five sessions of 2,000
//! frames each), and the built-in page asks for its overview every two seconds from each window
//! that shows the sessions.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// How long a count is good for: only running recordings grow meanwhile.
const GOOD_FOR: Duration = Duration::from_secs(30);

/// Bytes of all recordings and of the kept ones.
pub type Usage = (u64, u64);

#[derive(Default)]
pub struct UsageMemo {
    /// Counts the changes of the recordings: a count from before the last one is not good.
    changes: AtomicU64,
    last: Mutex<Option<(u64, Instant, Usage)>>,
}

impl UsageMemo {
    /// A recording came, ended, went, or is kept or not any more. Never waits for a count.
    pub fn forget(&self) {
        self.changes.fetch_add(1, Ordering::SeqCst);
    }

    /// The last count while it is good, else what `count` says. One count at a time: who asks
    /// meanwhile gets its result.
    pub fn get<E>(
        &self,
        now: impl Fn() -> Instant,
        count: impl FnOnce() -> Result<Usage, E>,
    ) -> Result<Usage, E> {
        let mut last = self.last.lock().unwrap_or_else(|e| e.into_inner());
        let changes = self.changes.load(Ordering::SeqCst);
        if let Some((of, at, usage)) = *last {
            if of == changes && now().duration_since(at) < GOOD_FOR {
                return Ok(usage);
            }
        }
        let usage = count()?;
        *last = Some((changes, now(), usage));
        Ok(usage)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn a_count_is_remembered_until_a_change_or_for_a_while() {
        let memo = UsageMemo::default();
        let start = Instant::now();
        let at = Cell::new(start);
        let counts = Cell::new(0u64);
        let ask = || {
            memo.get::<()>(
                || at.get(),
                || {
                    counts.set(counts.get() + 1);
                    Ok((counts.get(), 0))
                },
            )
        };
        assert_eq!(ask(), Ok((1, 0)));
        at.set(start + GOOD_FOR - Duration::from_millis(1));
        assert_eq!(ask(), Ok((1, 0)));
        at.set(start + GOOD_FOR);
        assert_eq!(ask(), Ok((2, 0)));
        memo.forget();
        assert_eq!(ask(), Ok((3, 0)));
        assert_eq!(ask(), Ok((3, 0)));
    }

    #[test]
    fn a_change_during_a_count_is_counted_next_time() {
        let memo = UsageMemo::default();
        let during = memo.get::<()>(Instant::now, || {
            memo.forget();
            Ok((1, 0))
        });
        assert_eq!(during, Ok((1, 0)));
        assert_eq!(memo.get::<()>(Instant::now, || Ok((2, 0))), Ok((2, 0)));
    }

    #[test]
    fn a_count_that_failed_is_not_remembered() {
        let memo = UsageMemo::default();
        assert_eq!(memo.get(Instant::now, || Err("disk")), Err("disk"));
        assert_eq!(memo.get::<&str>(Instant::now, || Ok((5, 1))), Ok((5, 1)));
    }

    #[test]
    fn two_windows_at_once_count_once() {
        let memo = UsageMemo::default();
        let counts = AtomicU64::new(0);
        std::thread::scope(|s| {
            for _ in 0..2 {
                s.spawn(|| {
                    memo.get::<()>(Instant::now, || {
                        std::thread::sleep(Duration::from_millis(50));
                        Ok((counts.fetch_add(1, Ordering::SeqCst), 0))
                    })
                });
            }
        });
        assert_eq!(counts.load(Ordering::SeqCst), 1);
    }
}
