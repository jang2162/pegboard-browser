//! Rate limits in memory (phase 4 design, "서버"): token buckets per key (an IP or an account) and a
//! failure counter that blocks a key for a while.

use std::collections::HashMap;
use std::sync::Mutex;

/// A token bucket per key: `cap` tokens, refilled evenly over `per_secs`.
pub struct Bucket {
    cap: f64,
    per_sec: f64,
    map: Mutex<HashMap<String, (f64, f64)>>,
}

impl Bucket {
    pub fn new(cap: u32, per_secs: u32) -> Bucket {
        Bucket {
            cap: cap as f64,
            per_sec: cap as f64 / per_secs as f64,
            map: Mutex::new(HashMap::new()),
        }
    }

    /// Takes one token for `key` at `now` (seconds, fractional); false when empty.
    pub fn take(&self, key: &str, now: f64) -> bool {
        let mut m = self.map.lock().unwrap();
        let e = m.entry(key.to_owned()).or_insert((self.cap, now));
        e.0 = (e.0 + (now - e.1).max(0.0) * self.per_sec).min(self.cap);
        e.1 = now;
        if e.0 >= 1.0 {
            e.0 -= 1.0;
            true
        } else {
            false
        }
    }

    /// Drops keys that are full again.
    pub fn prune(&self, now: f64) {
        let (cap, per) = (self.cap, self.per_sec);
        self.map
            .lock()
            .unwrap()
            .retain(|_, (t, at)| *t + (now - *at) * per < cap);
    }
}

/// Counts failures per key; `max` failures within `window` block the key for `block`.
pub struct Failures {
    max: u32,
    window: i64,
    block: i64,
    map: Mutex<HashMap<String, (u32, i64, i64)>>,
}

impl Failures {
    pub fn new(max: u32, window_secs: i64, block_secs: i64) -> Failures {
        Failures {
            max,
            window: window_secs,
            block: block_secs,
            map: Mutex::new(HashMap::new()),
        }
    }

    pub fn blocked(&self, key: &str, now: i64) -> bool {
        self.map
            .lock()
            .unwrap()
            .get(key)
            .is_some_and(|&(_, _, until)| until > now)
    }

    pub fn fail(&self, key: &str, now: i64) {
        let mut m = self.map.lock().unwrap();
        let e = m.entry(key.to_owned()).or_insert((0, now, 0));
        if now - e.1 > self.window {
            *e = (0, now, e.2);
        }
        e.0 += 1;
        if e.0 >= self.max {
            e.2 = now + self.block;
            e.0 = 0;
            e.1 = now;
        }
    }

    pub fn prune(&self, now: i64) {
        let w = self.window;
        self.map
            .lock()
            .unwrap()
            .retain(|_, &mut (_, start, until)| until > now || now - start <= w);
    }
}

/// The server's limits (phase 4 design, "만드는 쪽에 맡긴 것과 정한 값").
pub struct Limits {
    /// Pairing channels opened, per IP: 10 an hour.
    pub pair_open: Bucket,
    /// Auth challenges, per IP: 60 a minute.
    pub challenge: Bucket,
    /// Failed auth (token, bootstrap), per IP: 20 in 15 minutes block it for 15 minutes.
    pub auth_failures: Failures,
    /// Log appends, per account: 30 an hour.
    pub log_append: Bucket,
    /// Pairing channels an approving member joins: 10 an hour.
    pub pair_join: Bucket,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            pair_open: Bucket::new(10, 3600),
            challenge: Bucket::new(60, 60),
            auth_failures: Failures::new(20, 900, 900),
            log_append: Bucket::new(30, 3600),
            pair_join: Bucket::new(10, 3600),
        }
    }
}

/// The key an address is limited by: the address, or its /64 for IPv6 (one host usually
/// has a whole /64).
pub fn key_of(ip: &str) -> String {
    match ip.parse::<std::net::IpAddr>() {
        Ok(std::net::IpAddr::V6(v6)) if v6.to_ipv4_mapped().is_none() => {
            let s = v6.segments();
            format!("{:x}:{:x}:{:x}:{:x}::/64", s[0], s[1], s[2], s[3])
        }
        Ok(std::net::IpAddr::V6(v6)) => v6.to_ipv4_mapped().expect("mapped").to_string(),
        _ => ip.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn ipv6_is_limited_by_its_64() {
        assert_eq!(super::key_of("2001:db8:1:2:aaaa::1"), "2001:db8:1:2::/64");
        assert_eq!(super::key_of("2001:db8:1:2:bbbb::9"), "2001:db8:1:2::/64");
        assert_eq!(super::key_of("::ffff:203.0.113.9"), "203.0.113.9");
        assert_eq!(super::key_of("203.0.113.9"), "203.0.113.9");
    }

    use super::*;

    #[test]
    fn bucket_refills() {
        let b = Bucket::new(2, 10);
        assert!(b.take("a", 0.0));
        assert!(b.take("a", 0.0));
        assert!(!b.take("a", 0.0));
        assert!(b.take("b", 0.0));
        assert!(!b.take("a", 4.0));
        assert!(b.take("a", 5.0));
        b.prune(100.0);
        assert!(b.map.lock().unwrap().is_empty());
    }

    #[test]
    fn failures_block_then_expire() {
        let f = Failures::new(3, 60, 100);
        for _ in 0..2 {
            f.fail("ip", 0);
        }
        assert!(!f.blocked("ip", 1));
        f.fail("ip", 1);
        assert!(f.blocked("ip", 2));
        assert!(!f.blocked("other", 2));
        assert!(!f.blocked("ip", 102));
        // Failures spread beyond the window do not add up.
        let f = Failures::new(3, 60, 100);
        f.fail("ip", 0);
        f.fail("ip", 30);
        f.fail("ip", 200);
        assert!(!f.blocked("ip", 201));
    }
}
