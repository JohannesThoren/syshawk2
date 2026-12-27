use shawk_common::{ProbeSummary, Range, Snapshot, TrendPoint};
use std::collections::HashMap;
use uuid::Uuid;

/// Samples kept per probe; more than any terminal is wide.
const HISTORY: usize = 600;

#[derive(Default)]
pub struct App {
    pub probes: Vec<ProbeSummary>,
    selected: Option<Uuid>,
    history: HashMap<Uuid, Vec<Snapshot>>,
    /// `None` shows live data.
    pub range: Option<Range>,
    /// History for `range` and the selected probe.
    pub trend: Vec<TrendPoint>,
    /// Shown in the footer when the last refresh failed.
    pub error: Option<String>,
}

impl App {
    pub fn update(&mut self, probes: Vec<ProbeSummary>) {
        for p in &probes {
            let Some(latest) = &p.latest else { continue };
            let h = self.history.entry(p.id).or_default();
            if h.last().map_or(true, |s| latest.timestamp > s.timestamp) {
                h.push(latest.clone());
                if h.len() > HISTORY {
                    h.remove(0);
                }
            }
        }
        if !probes.iter().any(|p| Some(p.id) == self.selected) {
            self.selected = probes.first().map(|p| p.id);
        }
        self.probes = probes;
    }

    /// Puts the server's stored history in front of what was collected live.
    pub fn backfill(&mut self, id: Uuid, mut older: Vec<Snapshot>) {
        let h = self.history.entry(id).or_default();
        if let Some(first) = h.first() {
            older.retain(|s| s.timestamp < first.timestamp);
        }
        older.append(h);
        let skip = older.len().saturating_sub(HISTORY);
        *h = older.split_off(skip);
    }

    pub fn selected_index(&self) -> Option<usize> {
        self.probes.iter().position(|p| Some(p.id) == self.selected)
    }

    pub fn selected_probe(&self) -> Option<&ProbeSummary> {
        self.selected_index().map(|i| &self.probes[i])
    }

    pub fn select(&mut self, step: isize) {
        let Some(i) = self.selected_index() else { return };
        let next = i.saturating_add_signed(step).min(self.probes.len() - 1);
        self.selected = Some(self.probes[next].id);
        self.trend.clear();
    }

    pub fn next_range(&mut self) {
        self.range = match self.range {
            None => Some(Range::Day),
            Some(Range::Day) => Some(Range::Week),
            Some(Range::Week) => Some(Range::Month),
            Some(Range::Month) => None,
        };
        self.trend.clear();
    }

    pub fn history(&self) -> &[Snapshot] {
        self.selected
            .and_then(|id| self.history.get(&id))
            .map_or(&[], Vec::as_slice)
    }
}

/// Download and upload in bytes per second for each snapshot.
pub fn rates(history: &[Snapshot]) -> (Vec<f64>, Vec<f64>) {
    let rate = |i: usize, delta: fn(&shawk_common::NetworkInfo) -> u64| {
        if i == 0 {
            return 0.0;
        }
        let secs = (history[i].timestamp - history[i - 1].timestamp).num_milliseconds() as f64 / 1000.0;
        if secs <= 0.0 {
            return 0.0;
        }
        history[i].network.iter().map(delta).sum::<u64>() as f64 / secs
    };
    (
        (0..history.len()).map(|i| rate(i, |n| n.bytes_received_delta)).collect(),
        (0..history.len()).map(|i| rate(i, |n| n.bytes_transmitted_delta)).collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::{probe, snap};

    #[test]
    fn history_only_grows_with_newer_snapshots() {
        let mut app = App::default();
        app.update(vec![probe("a", 1, Some(snap(0, 10, 5)))]);
        app.update(vec![probe("a", 1, Some(snap(0, 10, 5)))]);
        app.update(vec![probe("a", 1, Some(snap(5, 20, 5)))]);
        assert_eq!(app.history().len(), 2);
    }

    #[test]
    fn rates_are_bytes_per_second_between_snapshots() {
        let h = vec![snap(0, 500, 100), snap(5, 500, 100), snap(15, 500, 100)];
        assert_eq!(rates(&h), (vec![0.0, 100.0, 50.0], vec![0.0, 20.0, 10.0]));
    }

    #[test]
    fn selection_follows_the_probe_when_the_list_changes() {
        let mut app = App::default();
        app.update(vec![probe("b", 2, None), probe("c", 3, None)]);
        app.select(1);
        app.update(vec![probe("a", 1, None), probe("b", 2, None), probe("c", 3, None)]);
        assert_eq!(app.selected_probe().unwrap().name, "c");
        app.select(1);
        assert_eq!(app.selected_probe().unwrap().name, "c", "stops at the end");
    }
}
