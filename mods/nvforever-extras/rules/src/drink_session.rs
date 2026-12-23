// SPDX-License-Identifier: GPL-3.0-or-later
//! One drinking contest as a screen runs it: the contest ([`crate::drink_contest`])
//! against the clock, this player's steering and getting up, the standings and what is
//! paid. No game calls: the mod feeds it the time and the steering and draws what it
//! says. It follows NVForever's engine (`engine/nvf-play/src/drink_contest.rs` `step`,
//! `standings`, `finished_drinks`; `drink_coop.rs` `payout`), without co-op: every slot
//! but this player's is an NPC that steers itself.

use crate::drink_contest::{self as dc, Contest, Drinker, Event, Slot, Who, Why};

/// Seconds the result shows before the contest is over [design].
pub const RESULT_HOLD: f32 = 3.0;
/// Seconds before a drink that its ring shows [design].
pub const WARN: f32 = 2.0;
/// Most ticks run in one step (a long stall is not caught up all at once).
pub const MAX_CATCH_UP: u32 = 10;

/// What the screen shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    /// The countdown and the drinking.
    Play,
    /// Settled: the standings.
    Result,
}

/// A contest on this player's screen.
#[derive(Debug, Clone)]
pub struct Session {
    pub contest: Contest,
    /// This player's slot (none: only NPCs, as a test runs it).
    pub me: Option<usize>,
    pub page: Page,
    /// The clock's seconds at the contest's tick 0.
    pub started: f32,
    /// The clock's seconds it was settled.
    pub ended: Option<f32>,
    /// This player's steering now (each axis -1..1, y up).
    pub steer: [f32; 2],
    /// This player asked to get up.
    pub want_leave: bool,
}

impl Session {
    /// A contest of `drinkers` from `seed` at `stake` caps a player, starting at clock
    /// second `now`. This player's slot is the first player among them.
    pub fn start(drinkers: Vec<Drinker>, seed: u64, stake: u32, now: f32) -> Session {
        let contest = Contest::start(drinkers, seed, stake);
        let me = contest.drinkers.iter().position(|d| matches!(d.who, Who::Player(_)));
        Session { contest, me, page: Page::Play, started: now, ended: None, steer: [0.0; 2], want_leave: false }
    }

    /// Run the contest up to clock second `now`: this player's getting up first, then the
    /// ticks that are due, at most [`MAX_CATCH_UP`] (behind by more, the contest does not
    /// jump: its start moves on instead). The events of those ticks, in order.
    pub fn step(&mut self, now: f32) -> Vec<Event> {
        let mut events = Vec::new();
        if self.want_leave {
            self.want_leave = false;
            if let Some(me) = self.me.filter(|&i| self.contest.slots[i].out.is_none()) {
                events.extend(self.contest.leave(me));
            }
        }
        let due = ((now - self.started).max(0.0) * dc::TICK_HZ as f32) as u32;
        let mut steer = vec![[0.0; 2]; self.contest.slots.len()];
        if let Some(me) = self.me {
            steer[me] = self.steer;
        }
        let mut n = 0;
        while self.contest.winner.is_none() && self.contest.tick < due && n < MAX_CATCH_UP {
            events.extend(self.contest.tick(&steer));
            n += 1;
        }
        if self.contest.tick + MAX_CATCH_UP < due {
            self.started += (due - self.contest.tick - MAX_CATCH_UP) as f32 * dc::DT;
        }
        if self.contest.winner.is_some() && self.ended.is_none() {
            self.ended = Some(now);
            self.page = Page::Result;
        }
        events
    }

    /// Whether this player won, once settled; `None` before.
    pub fn won(&self) -> Option<bool> {
        self.contest.winner.map(|w| w.is_some() && w == self.me)
    }

    /// Whether nobody won (the last ones fell on the same tick), once settled.
    pub fn draw(&self) -> bool {
        self.contest.winner == Some(None)
    }

    /// Whether the result has shown long enough: the contest is over for the screen.
    pub fn over(&self, now: f32) -> bool {
        self.ended.is_some_and(|t| now - t >= RESULT_HOLD)
    }

    /// This player's slot, while it has one.
    pub fn my_slot(&self) -> Option<&Slot> {
        self.me.and_then(|i| self.contest.slots.get(i))
    }

    /// What this player is paid at the end ([`payout`]); 0 before it is settled.
    pub fn my_payout(&self) -> u32 {
        match self.won() {
            Some(won) => payout(won, self.draw(), self.contest.stake, self.contest.pot()),
            None => 0,
        }
    }
}

/// The drinks a slot finished: a drinker who passes out off centre does so on the drink
/// that shrank the target, and that drink is not counted [design: only finished drinks
/// count].
pub fn finished_drinks(s: &Slot) -> u32 {
    match s.out {
        Some((_, Why::OffCentre)) => s.step.saturating_sub(1),
        _ => s.step,
    }
}

/// The standings' order: the winner, then the rest by when they passed out, latest first.
pub fn standings(c: &Contest) -> Vec<usize> {
    let mut order: Vec<usize> = (0..c.slots.len()).collect();
    let winner = c.winner.flatten();
    order.sort_by_key(|&i| (Some(i) != winner, std::cmp::Reverse(c.slots[i].out.map_or(u32::MAX, |o| o.0)), i));
    order
}

/// What a player is paid at the end: the winner the pot, a draw the stake back, a loser
/// nothing. The stake is taken when the contest starts.
pub fn payout(won: bool, draw: bool, stake: u32, pot: u32) -> u32 {
    if won {
        pot
    } else if draw {
        stake
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drinkers(player_endurance: u8, npcs: &[u8]) -> Vec<Drinker> {
        let mut d = vec![Drinker { who: Who::Player(0), name: "you".into(), endurance: player_endurance }];
        d.extend(npcs.iter().enumerate().map(|(i, &e)| Drinker { who: Who::Npc(0x100 + i as u32), name: format!("npc{i}"), endurance: e }));
        d
    }

    /// Run to the end with this player never steering, a frame every 1/60 s.
    fn run(mut s: Session) -> (Session, Vec<Event>, f32) {
        let (mut now, mut all) = (s.started, Vec::new());
        while s.ended.is_none() && now < s.started + 600.0 {
            now += 1.0 / 60.0;
            all.extend(s.step(now));
        }
        (s, all, now)
    }

    #[test]
    fn a_contest_runs_to_a_winner_and_pays_only_the_player_who_won() {
        let (s, events, now) = run(Session::start(drinkers(5, &[5, 5, 5]), 7, 50, 10.0));
        assert_eq!(s.page, Page::Result);
        assert_eq!(s.me, Some(0));
        // A player who never steers is pushed out; an NPC is the last one standing.
        assert_eq!(s.won(), Some(false));
        assert!(!s.draw());
        assert_eq!(s.my_payout(), 0, "the loser gets nothing; the stake went at the start");
        assert!(events.iter().any(|e| matches!(e, Event::Winner { slot: Some(_), pot: 50 })), "one player's stake is the pot");
        // The standings: the winner first, then latest out first.
        let order = standings(&s.contest);
        assert_eq!(Some(order[0]), s.contest.winner.flatten());
        let outs: Vec<u32> = order[1..].iter().map(|&i| s.contest.slots[i].out.unwrap().0).collect();
        assert!(outs.windows(2).all(|w| w[0] >= w[1]), "{outs:?}");
        assert!(!s.over(now) && s.over(now + RESULT_HOLD));
    }

    #[test]
    fn the_same_seed_gives_the_same_contest_whatever_the_frame_rate() {
        let fast = run(Session::start(drinkers(5, &[3, 8]), 42, 0, 0.0)).0;
        let mut slow = Session::start(drinkers(5, &[3, 8]), 42, 0, 0.0);
        let mut now = 0.0;
        while slow.ended.is_none() && now < 600.0 {
            now += 1.0 / 20.0;
            slow.step(now);
        }
        assert_eq!(fast.contest.winner, slow.contest.winner);
        assert_eq!(fast.contest.tick, slow.contest.tick);
    }

    #[test]
    fn getting_up_passes_the_player_out_at_once() {
        let mut s = Session::start(drinkers(10, &[1]), 3, 20, 0.0);
        s.step(0.5);
        s.want_leave = true;
        let events = s.step(0.55);
        assert!(events.iter().any(|e| matches!(e, Event::PassedOut { slot: 0, why: Why::Left })));
        assert_eq!(s.won(), Some(false), "the other one wins as soon as it is alone");
        assert!(!s.want_leave);
    }

    #[test]
    fn a_long_stall_is_not_caught_up_all_at_once() {
        let mut s = Session::start(drinkers(5, &[5]), 1, 0, 0.0);
        s.step(30.0);
        assert_eq!(s.contest.tick, MAX_CATCH_UP, "ten ticks, not six hundred");
        // The start moved on: what is left to catch up is one more burst at most, and
        // after it the contest keeps step with the clock.
        s.step(30.0 + dc::DT);
        assert!(s.contest.tick <= 2 * MAX_CATCH_UP + 1, "{}", s.contest.tick);
        let before = s.contest.tick;
        s.step(30.0 + 2.0 * dc::DT);
        assert!(s.contest.tick - before <= 2, "in step with the clock again");
    }

    #[test]
    fn finished_drinks_and_payout() {
        assert_eq!(payout(true, false, 50, 150), 150);
        assert_eq!(payout(false, true, 50, 150), 50);
        assert_eq!(payout(false, false, 50, 150), 0);
        let mut slot = Slot::new(1, 0, 5, true);
        slot.step = 4;
        assert_eq!(finished_drinks(&slot), 4);
        slot.out = Some((100, Why::OffCentre));
        assert_eq!(finished_drinks(&slot), 3, "the drink that put it out is not counted");
        slot.out = Some((100, Why::Outside));
        assert_eq!(finished_drinks(&slot), 4);
    }
}
