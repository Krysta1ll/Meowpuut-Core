//! The tracker: a pure state machine the desk-pet shell feeds, which counts
//! active minutes per category into the ledger.
//!
//! The shell reports what it already knows (FINAL §11.2): the foreground app's
//! identifier and display name, the system's idle seconds, whether the
//! foreground is full screen, the pause switch and whether recording is on;
//! then it calls [`Tracker::tick`] with the clock. Call `tick` on every
//! foreground change and every change of the switches, about once a minute
//! while [`Tracker::wake_after_ms`] asks for it, and when input is seen again
//! after it asked for nothing (the C ABI's `mp_activity_step` reports and
//! ticks in one call).
//!
//! # What counts
//!
//! A gap between two inputs counts as active when it is shorter than the idle
//! threshold: 3 minutes; 10 for [`Category::Media`] and for any app while it is
//! full screen (watching without touching anything, e.g. a video in a browser). This is the rule of ActivityWatch's AFK watcher, sampled at each
//! tick: the system idle time at a tick gives the last input, and time is
//! credited up to that last input. So when you walk away, the minutes before
//! the threshold ran out are not counted; when you come back, counting starts
//! from the first tick that sees you. Both edges are exact to one tick.
//!
//! Nothing counts while recording is off, while paused, while the foreground
//! app is hidden by the user, or when there is no foreground app. Full screen
//! counts (it only changes what friends see).
//!
//! The state that held *during* an interval decides it: `tick` first credits
//! the time since the previous tick to the category, switches and threshold of
//! that interval, then adopts what was reported since. Credited time goes to
//! the local day and day part of the tick, in whole minutes; the rest carries
//! over per category.
//!
//! # Clocks
//!
//! - A monotonic clock that goes backwards, or ticks further apart than the
//!   idle threshold (sleep, a suspended process, a shell that stopped
//!   ticking), starts a new run: nothing is credited across the jump, so time
//!   is never counted twice.
//! - A day index that goes backwards is the same day (clamped, as in
//!   `meowpuut-pets`); an unknown day (0) credits nothing. An unknown minute
//!   uses the last known day part.
//!
//! The app identifier is classified at once and dropped. The display name is
//! kept in memory for [`Tracker::current`] (the friends status line) and never
//! reaches the ledger.

use crate::ledger::{ActivityState, Delta};
use crate::table::{Rule, Rules};
use crate::{Category, Clock, DayPart, Target, CATEGORIES};

/// Idle threshold for most categories.
pub const IDLE_MS: u64 = 3 * 60_000;
/// Idle threshold while the foreground is [`Category::Media`] or full screen.
pub const MEDIA_IDLE_MS: u64 = 10 * 60_000;
/// Tick interval asked for while counting.
pub const TICK_MS: u32 = 60_000;
/// Longest display name kept, in bytes.
pub const APP_NAME_BYTES: usize = 255;

const MINUTE_MS: u64 = 60_000;

/// What the user is doing now, as far as the status line may know.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum Activity {
    /// Recording is off: nothing is detected.
    Off,
    /// Paused by the user.
    Paused,
    /// Away (idle past the threshold) or no foreground app.
    Idle,
    /// The foreground app is one the user chose not to record.
    Hidden,
    Active(Category),
}

/// What the presence builder needs. The display name is present only while
/// [`Activity::Active`]; it lives in memory only.
#[derive(Clone, Debug, Eq, PartialEq, Hash)]
pub struct Current {
    pub activity: Activity,
    pub app: Option<String>,
    pub fullscreen: bool,
}

impl Current {
    pub const fn category(&self) -> Option<Category> {
        match self.activity {
            Activity::Active(c) => Some(c),
            _ => None,
        }
    }
}

/// Reported inputs.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
struct Inputs {
    recording: bool,
    paused: bool,
    fullscreen: bool,
    /// None: no foreground app.
    target: Option<Target>,
    app: Option<String>,
    idle_s: u32,
}

impl Inputs {
    fn category(&self) -> Option<Category> {
        match self.target {
            Some(Target::Category(c)) if self.recording && !self.paused => Some(c),
            _ => None,
        }
    }

    fn threshold_ms(&self) -> u64 {
        if self.fullscreen || self.category() == Some(Category::Media) {
            MEDIA_IDLE_MS
        } else {
            IDLE_MS
        }
    }
}

/// The run of ticks since the last discontinuity.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
struct Run {
    last_tick: Option<u64>,
    /// Monotonic ms up to which time was credited (the last input seen).
    credited_to: Option<u64>,
    /// At the last tick: counting, and the user within the threshold.
    present: bool,
    day: u32,
    part: Option<DayPart>,
    carry_ms: [u32; CATEGORIES],
}

/// See the module documentation.
#[derive(Clone, Debug)]
pub struct Tracker {
    state: ActivityState,
    pending: Delta,
    rules: Rules,
    /// As reported since the last tick.
    live: Inputs,
    /// As adopted at the last tick: what holds during the current interval.
    held: Inputs,
    run: Run,
}

impl Default for Tracker {
    fn default() -> Self {
        Self::new(ActivityState::default())
    }
}

impl Tracker {
    /// A tracker over a loaded ledger. Recording starts off.
    pub fn new(state: ActivityState) -> Self {
        let pending = Delta { epoch: state.epoch(), ..Delta::default() };
        Self { state, pending, rules: Rules::default(), live: Inputs::default(), held: Inputs::default(), run: Run::default() }
    }

    pub fn state(&self) -> &ActivityState {
        &self.state
    }

    /// The user's overrides (copied, kept in memory). Applies from the next
    /// `foreground` report.
    pub fn set_rules(&mut self, rules: &[Rule<'_>]) {
        self.rules = Rules::new(rules);
    }

    /// The feature switch 「記錄時間花在哪裡」. Off: nothing is counted or shown.
    pub fn set_recording(&mut self, on: bool) {
        self.live.recording = on;
    }

    /// The foreground app: its identifier (bundle id or exe name; empty for
    /// none, e.g. the desktop or a locked screen) and display name. The
    /// identifier is classified here and not kept.
    pub fn foreground(&mut self, id: &str, display_name: Option<&str>) {
        if id.trim().is_empty() {
            self.live.target = None;
            self.live.app = None;
            return;
        }
        self.live.target = Some(self.rules.classify(id));
        self.live.app = display_name.map(str::trim).filter(|n| !n.is_empty()).map(|n| clip(n, APP_NAME_BYTES).to_owned());
    }

    /// Seconds since the last keyboard or pointer input, measured now.
    pub fn idle_seconds(&mut self, seconds: u32) {
        self.live.idle_s = seconds;
    }

    pub fn fullscreen(&mut self, on: bool) {
        self.live.fullscreen = on;
    }

    pub fn paused(&mut self, on: bool) {
        self.live.paused = on;
    }

    /// Credits the interval since the previous tick, then adopts the inputs
    /// reported since. Returns the whole minutes added to the ledger.
    pub fn tick(&mut self, clock: Clock) -> u32 {
        let held = core::mem::replace(&mut self.held, self.live.clone());
        let threshold = held.threshold_ms();
        let now = clock.mono_ms;
        let continuous = self.run.last_tick.is_some_and(|prev| now >= prev && now - prev < threshold);
        self.run.last_tick = Some(now);

        let day = clock.day.max(self.run.day);
        if day > self.run.day {
            self.run.day = day;
            self.state.prune(day);
        }
        if let Some(part) = DayPart::from_minute(clock.minute) {
            self.run.part = Some(part);
        }

        let idle_ms = u64::from(self.live.idle_s) * 1000;
        let last_input = now.saturating_sub(idle_ms);
        let mut added = 0;
        if continuous && self.run.present {
            if let (Some(from), Some(category)) = (self.run.credited_to, held.category()) {
                if last_input > from {
                    added = self.credit(category, last_input - from);
                }
            }
        }
        self.run.credited_to = Some(match self.run.credited_to {
            Some(c) if continuous => c.max(last_input),
            _ => last_input,
        });
        self.run.present = self.held.category().is_some() && idle_ms < self.held.threshold_ms();
        added
    }

    fn credit(&mut self, category: Category, ms: u64) -> u32 {
        let carry = &mut self.run.carry_ms[category.index()];
        let total = u64::from(*carry) + ms;
        *carry = (total % MINUTE_MS) as u32;
        let minutes = u16::try_from(total / MINUTE_MS).unwrap_or(u16::MAX);
        let (day, Some(part)) = (self.run.day, self.run.part) else { return 0 };
        if minutes == 0 || day == 0 {
            return 0;
        }
        self.state.add(day, category, part, minutes);
        if self.pending.epoch != self.state.epoch() {
            self.pending = Delta { epoch: self.state.epoch(), ..Delta::default() };
        }
        self.pending.add(day, category, part, minutes);
        u32::from(minutes)
    }

    /// What friends may see, from the latest reports.
    pub fn current(&self) -> Current {
        let l = &self.live;
        let activity = if !l.recording {
            Activity::Off
        } else if l.paused {
            Activity::Paused
        } else {
            match l.target {
                None => Activity::Idle,
                Some(Target::Hidden) => Activity::Hidden,
                Some(Target::Category(_)) if u64::from(l.idle_s) * 1000 >= l.threshold_ms() => Activity::Idle,
                Some(Target::Category(c)) => Activity::Active(c),
            }
        };
        let app = if matches!(activity, Activity::Active(_)) { l.app.clone() } else { None };
        Current { activity, app, fullscreen: l.fullscreen && matches!(activity, Activity::Active(_)) }
    }

    /// When the shell should tick next: every minute while time is being
    /// counted, otherwise `None` (no timer; tick on the next foreground change
    /// or when the shell sees input again).
    pub fn wake_after_ms(&self) -> Option<u32> {
        self.run.present.then_some(TICK_MS)
    }

    /// Moves the minutes added since the last call into a delta (see the
    /// flush protocol in [`crate::ledger`]).
    pub fn take_delta(&mut self) -> Delta {
        let epoch = self.state.epoch();
        let out = core::mem::replace(&mut self.pending, Delta { epoch, ..Delta::default() });
        if out.epoch == epoch {
            out
        } else {
            Delta { epoch, ..Delta::default() }
        }
    }

    /// Joins a stored copy (the file, after a flush or another process's write).
    pub fn merge(&mut self, other: &ActivityState) {
        let epoch = self.state.epoch();
        self.state.merge(other);
        self.after_epoch_change(epoch);
    }

    /// Adds another process's delta.
    pub fn apply_delta(&mut self, delta: &Delta) {
        let epoch = self.state.epoch();
        self.state.apply_delta(delta);
        self.after_epoch_change(epoch);
    }

    /// Clears every day (「清除貓咪紀錄」) and raises the epoch; flush afterwards.
    pub fn clear(&mut self) {
        self.state.clear();
        self.reset_pending();
    }

    /// "Keep the last N days" (0 = all, at most 400), pruned against `today`.
    pub fn set_keep_days(&mut self, days: u16, today: u32) -> bool {
        self.state.set_keep_days(days, today)
    }

    /// Minutes counted before the records were cleared elsewhere are dropped.
    fn after_epoch_change(&mut self, before: u32) {
        if self.state.epoch() != before {
            self.reset_pending();
        }
    }

    fn reset_pending(&mut self) {
        self.pending = Delta { epoch: self.state.epoch(), ..Delta::default() };
        self.run.carry_ms = [0; CATEGORIES];
    }
}

/// The longest prefix of `s` of at most `max` bytes, cut at a character boundary.
pub(crate) fn clip(s: &str, max: usize) -> &str {
    if s.len() <= max {
        return s;
    }
    let mut end = max;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

#[cfg(test)]
mod tests {
    use super::*;
    use Category::{Code, Media, Web};

    const DAY: u32 = 20_400;
    const S: u64 = 1000;
    const MIN: u64 = 60 * S;

    fn clock(ms: u64) -> Clock {
        // 12:00 local plus the elapsed minutes, rolling into the next day.
        let minutes = 720 + ms / MIN;
        Clock { mono_ms: ms, day: DAY + (minutes / 1440) as u32, minute: (minutes % 1440) as u16 }
    }

    fn recording() -> Tracker {
        let mut t = Tracker::default();
        t.set_recording(true);
        t
    }

    /// Feeds one tick per `step` from `from` to `to` (inclusive), with the
    /// idle seconds a user who last touched the machine at `last_input(t)` has.
    fn run(t: &mut Tracker, from: u64, to: u64, step: u64, last_input: impl Fn(u64) -> u64) -> u32 {
        let mut added = 0;
        let mut ms = from;
        while ms <= to {
            t.idle_seconds(((ms - last_input(ms).min(ms)) / S) as u32);
            added += t.tick(clock(ms));
            ms += step;
        }
        added
    }

    fn minutes(t: &Tracker, c: Category) -> u32 {
        t.state().days().map(|d| u32::from(d.minutes_of(c))).sum()
    }

    #[test]
    fn steady_typing_counts_every_minute() {
        let mut t = recording();
        t.foreground("com.microsoft.VSCode", Some("Visual Studio Code"));
        let added = run(&mut t, 0, 60 * MIN, MIN, |ms| ms);
        assert_eq!(added, 60);
        assert_eq!(minutes(&t, Code), 60);
        let today = t.state().get(DAY).unwrap();
        assert_eq!(today.parts[Code.index()], DayPart::Day.bit());
        assert_eq!(t.wake_after_ms(), Some(TICK_MS));
        let delta = t.take_delta();
        assert_eq!(delta.days.iter().map(|d| u32::from(d.minutes_of(Code))).sum::<u32>(), 60);
        assert!(t.take_delta().is_empty());
    }

    #[test]
    fn short_pauses_count_and_long_ones_stop_at_the_last_input() {
        let mut t = recording();
        t.foreground("code.exe", None);
        // Input every 2 minutes: all counted (gaps under 3 minutes).
        assert_eq!(run(&mut t, 0, 30 * MIN, 30 * S, |ms| ms / (2 * MIN) * (2 * MIN)), 30);
        // Then the user leaves at 30:00 for 20 minutes: nothing more counts,
        // not even the 3 minutes before the threshold ran out.
        assert_eq!(run(&mut t, 30 * MIN + 30 * S, 50 * MIN, 30 * S, |_| 30 * MIN), 0);
        assert_eq!(t.wake_after_ms(), None, "no timer while away");
        assert_eq!(t.current().activity, Activity::Idle);
        // Back at 50:10 and typing: counting resumes from the first tick that sees it.
        let back = run(&mut t, 50 * MIN + 30 * S, 60 * MIN, 30 * S, |ms| ms);
        assert_eq!(back, 9, "50:30 → 60:00 is 9.5 minutes; the half carries");
        assert_eq!(minutes(&t, Code), 39);
    }

    #[test]
    fn media_gets_ten_minutes() {
        // Watching with no input for 9 minutes, then a key: all 9 count.
        let mut t = recording();
        t.foreground("org.videolan.vlc", Some("VLC"));
        assert_eq!(run(&mut t, 0, 9 * MIN, MIN, |_| 0), 0, "nothing is confirmed before the next input");
        assert_eq!(t.current().activity, Activity::Active(Media));
        assert_eq!(run(&mut t, 9 * MIN + 30 * S, 9 * MIN + 30 * S, MIN, |ms| ms), 9);
        // The same pause in a browser window is idle after 3 minutes and does not count.
        let mut w = recording();
        w.foreground("chrome.exe", None);
        assert_eq!(run(&mut w, 0, 9 * MIN, MIN, |_| 0), 0);
        assert_eq!(w.current().activity, Activity::Idle);
        assert_eq!(run(&mut w, 9 * MIN + 30 * S, 12 * MIN, 30 * S, |ms| ms), 2);
        assert_eq!(minutes(&w, Web), 2);
    }

    #[test]
    fn full_screen_gets_ten_minutes_in_any_app() {
        // A full-screen video in a browser: 9 minutes without input, then a key.
        let mut t = recording();
        t.foreground("chrome.exe", Some("Google Chrome"));
        t.fullscreen(true);
        assert_eq!(run(&mut t, 0, 9 * MIN, MIN, |_| 0), 0);
        let now = t.current();
        assert_eq!((now.activity, now.fullscreen), (Activity::Active(Web), true), "still watching at 9 minutes");
        assert_eq!(t.wake_after_ms(), Some(TICK_MS));
        assert_eq!(run(&mut t, 9 * MIN + 30 * S, 9 * MIN + 30 * S, MIN, |ms| ms), 9);
        // Ten minutes without input is away, full screen or not.
        assert_eq!(run(&mut t, 10 * MIN, 20 * MIN, MIN, |_| 9 * MIN + 30 * S), 0);
        assert_eq!(t.current().activity, Activity::Idle);
        // Leaving full screen brings the 3-minute threshold back.
        let mut w = recording();
        w.foreground("chrome.exe", None);
        w.fullscreen(true);
        run(&mut w, 0, 2 * MIN, MIN, |_| 0);
        w.fullscreen(false);
        assert_eq!(run(&mut w, 3 * MIN, 9 * MIN, MIN, |_| 0), 0);
        assert_eq!(w.current().activity, Activity::Idle);
        assert_eq!(run(&mut w, 9 * MIN + 30 * S, 10 * MIN, 30 * S, |ms| ms), 0, "the 9-minute gap is not counted");
        assert_eq!(minutes(&w, Web), 0);
    }

    #[test]
    fn fullscreen_counts_but_pause_hidden_off_and_no_app_do_not() {
        let mut t = recording();
        t.foreground("com.apple.Safari", Some("Safari"));
        t.fullscreen(true);
        assert_eq!(run(&mut t, 0, 10 * MIN, MIN, |ms| ms), 10);
        assert!(t.current().fullscreen);
        t.paused(true);
        assert_eq!(run(&mut t, 11 * MIN, 20 * MIN, MIN, |ms| ms), 1, "the minute before the pause still counts");
        assert_eq!(t.current().activity, Activity::Paused);
        assert_eq!(t.current().app, None);
        t.paused(false);
        t.set_rules(&[Rule { id: "com.apple.safari", target: Target::Hidden }]);
        t.foreground("com.apple.Safari", Some("Safari"));
        assert_eq!(run(&mut t, 21 * MIN, 30 * MIN, MIN, |ms| ms), 0);
        assert_eq!(t.current().activity, Activity::Hidden);
        assert_eq!(t.current().app, None);
        t.foreground("", Some("Desktop"));
        assert_eq!(run(&mut t, 31 * MIN, 40 * MIN, MIN, |ms| ms), 0);
        assert_eq!(t.current().activity, Activity::Idle);
        t.set_rules(&[]);
        t.foreground("com.apple.Safari", None);
        assert_eq!(run(&mut t, 41 * MIN, 45 * MIN, MIN, |ms| ms), 4, "counting starts at the first tick that sees the app");
        t.set_recording(false);
        assert_eq!(run(&mut t, 46 * MIN, 50 * MIN, MIN, |ms| ms), 1, "the minute before switching off still counts");
        assert_eq!(t.current().activity, Activity::Off);
        assert_eq!(minutes(&t, Web), 16);
    }

    #[test]
    fn switching_apps_splits_the_time_at_the_tick() {
        let mut t = recording();
        t.foreground("Code.exe", Some("Code"));
        run(&mut t, 0, 5 * MIN, MIN, |ms| ms);
        t.foreground("Spotify.exe", Some("Spotify"));
        assert_eq!(t.current().activity, Activity::Active(Media), "current() follows the report at once");
        assert_eq!(t.current().app.as_deref(), Some("Spotify"));
        run(&mut t, 6 * MIN, 8 * MIN, MIN, |ms| ms);
        assert_eq!((minutes(&t, Code), minutes(&t, Media)), (6, 2));
    }

    #[test]
    fn day_rollover_and_a_day_that_goes_backwards() {
        let mut t = recording();
        t.foreground("code.exe", None);
        // 23:30 → 00:30 next day.
        let start = 11 * 60 * MIN + 30 * MIN;
        run(&mut t, start, start + 60 * MIN, MIN, |ms| ms);
        let (a, b) = (t.state().get(DAY).unwrap(), t.state().get(DAY + 1).unwrap());
        // Each minute goes to the day of the tick that confirms it.
        assert_eq!((a.minutes_of(Code), b.minutes_of(Code)), (29, 31));
        assert_eq!(a.parts[Code.index()], DayPart::LateNight.bit());
        // The time zone moves back a day: still counted on the later day.
        t.idle_seconds(0);
        t.tick(Clock { mono_ms: start + 61 * MIN, day: DAY, minute: 1400 });
        t.tick(Clock { mono_ms: start + 62 * MIN, day: DAY, minute: 1401 });
        assert_eq!(t.state().get(DAY + 1).unwrap().minutes_of(Code), 33);
        assert_eq!(t.state().get(DAY).unwrap().minutes_of(Code), 29);
        // An unknown day credits nothing; an unknown minute keeps the last part.
        let mut u = recording();
        u.foreground("code.exe", None);
        for (i, day) in [0u32, 0, 0].into_iter().enumerate() {
            u.tick(Clock { mono_ms: i as u64 * MIN, day, minute: 600 });
        }
        assert!(u.state().is_empty());
        u.tick(Clock { mono_ms: 3 * MIN, day: DAY, minute: 600 });
        u.tick(Clock { mono_ms: 4 * MIN, day: DAY, minute: 9999 });
        assert_eq!(u.state().get(DAY).unwrap().parts[Code.index()], DayPart::Day.bit());
    }

    #[test]
    fn clock_going_backwards_or_jumping_never_double_counts() {
        let mut t = recording();
        t.foreground("code.exe", None);
        run(&mut t, 0, 10 * MIN, MIN, |ms| ms);
        assert_eq!(minutes(&t, Code), 10);
        // Back to 2 minutes and over the same span again: only real elapsed time counts.
        let again = run(&mut t, 2 * MIN, 10 * MIN, MIN, |ms| ms);
        assert_eq!(again, 8, "the tick after the jump starts a new run: 8 real minutes");
        // A jump forward of an hour (sleep with the clock running) credits nothing.
        t.idle_seconds(0);
        assert_eq!(t.tick(clock(70 * MIN)), 0);
        assert_eq!(t.tick(clock(71 * MIN)), 1);
        // The same tick twice adds nothing.
        assert_eq!(t.tick(clock(71 * MIN)), 0);
        // Ticking every second for a minute adds one minute.
        let fine = run(&mut t, 71 * MIN + S, 72 * MIN, S, |ms| ms);
        assert_eq!(fine, 1);
    }

    #[test]
    fn current_never_names_hidden_idle_or_off_apps() {
        let mut t = Tracker::default();
        t.foreground("com.spotify.client", Some("Spotify"));
        assert_eq!(t.current(), Current { activity: Activity::Off, app: None, fullscreen: false });
        t.set_recording(true);
        assert_eq!(t.current().app.as_deref(), Some("Spotify"));
        t.idle_seconds(10 * 60);
        assert_eq!(t.current().activity, Activity::Idle, "ten minutes is the media threshold");
        t.idle_seconds(9 * 60);
        assert_eq!(t.current().category(), Some(Media));
        t.foreground("x.exe", None);
        assert_eq!(t.current().activity, Activity::Idle, "nine minutes is past the 3-minute threshold elsewhere");
        t.idle_seconds(0);
        t.foreground("x.exe", Some(&"名".repeat(200)));
        let name = t.current().app.unwrap();
        assert!(name.len() <= APP_NAME_BYTES && name.chars().all(|c| c == '名'));
        assert_eq!(t.current().category(), Some(Category::Other));
        t.foreground("x.exe", Some("   "));
        assert_eq!(t.current().app, None);
    }

    #[test]
    fn clear_and_merge_reset_pending_minutes_of_the_old_epoch() {
        let mut t = recording();
        t.foreground("code.exe", None);
        run(&mut t, 0, 5 * MIN, MIN, |ms| ms);
        let mut other = t.state().clone();
        other.clear();
        t.merge(&other);
        assert!(t.state().is_empty());
        assert!(t.take_delta().is_empty(), "minutes from before the clear are not flushed");
        assert_eq!(t.take_delta().epoch, 1);
        run(&mut t, 6 * MIN, 8 * MIN, MIN, |ms| ms);
        let d = t.take_delta();
        assert_eq!((d.epoch, d.days.iter().map(|x| u32::from(x.minutes_of(Code))).sum::<u32>()), (1, 3));
        t.clear();
        assert_eq!(t.state().epoch(), 2);
        assert!(t.take_delta().is_empty());
        assert!(t.set_keep_days(90, DAY));
        assert_eq!(t.state().keep().days, 90);
    }

    /// The ledger never holds the identifiers or names it saw.
    #[test]
    fn ledger_bytes_hold_no_identifiers_or_names() {
        let seen = [
            ("com.microsoft.VSCode", "Visual Studio Code"),
            ("com.tencent.xinWeChat", "微信"),
            (r"C:\Users\Alice\AppData\Local\Spotify\Spotify.exe", "Spotify"),
            ("cloudmusic.exe", "网易云音乐"),
            ("com.example.secret-diary", "My Secret Diary"),
        ];
        let mut t = recording();
        let mut ms = 0;
        for (id, name) in seen {
            t.foreground(id, Some(name));
            run(&mut t, ms, ms + 30 * MIN, MIN, |m| m);
            ms += 31 * MIN;
        }
        assert!(!t.state().is_empty());
        let state = t.state().to_bytes();
        let delta = t.take_delta().to_bytes();
        for bytes in [&state[..], &delta[..]] {
            for (id, name) in seen {
                for needle in [id.to_string(), id.to_lowercase(), name.to_string(), name.to_lowercase()] {
                    for part in needle.split(['.', '\\', ' ']).filter(|p| p.len() >= 4) {
                        assert!(!bytes.windows(part.len()).any(|w| w == part.as_bytes()), "{part:?} found");
                    }
                }
            }
            for word in ["alice", "Alice", "vscode", "spotify", "exe", "com."] {
                assert!(!bytes.windows(word.len()).any(|w| w == word.as_bytes()), "{word} found");
            }
        }
    }

    #[test]
    fn clip_cuts_at_char_boundaries() {
        assert_eq!(clip("abc", 5), "abc");
        assert_eq!(clip("貓貓", 4), "貓");
        assert_eq!(clip("貓貓", 0), "");
    }
}
