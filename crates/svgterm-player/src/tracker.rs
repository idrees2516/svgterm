//! Diff-based element tracking.
//!
//! Instead of emitting one full-screen snapshot per event (the naive
//! approach), the tracker keeps one element per *unique* run and records
//! when it appears and disappears. Runs that reappear within a small
//! merge window (e.g. full-screen redraws in htop/vim that repaint the
//! same content) are resurrected instead of duplicated. This is the core
//! fusion optimization that keeps svgterm output compact.

use std::collections::HashMap;

use svgterm_core::{Error, Result, Run, Style};

/// A text element with its lifetime on the session timeline.
#[derive(Clone, Debug)]
pub(crate) struct Element {
    pub row: usize,
    pub col: usize,
    pub text: String,
    pub style: Style,
    /// Number of grid columns the (possibly trimmed) text covers.
    pub cells: usize,
    /// Absolute time (seconds) when the element first appears.
    pub born: f64,
    /// Absolute time when the element disappears, if it does.
    pub died: Option<f64>,
}

type Key = (usize, usize, String, Style);

pub(crate) struct Tracker {
    elements: Vec<Element>,
    current: HashMap<Key, usize>,
    recent: HashMap<Key, (usize, f64)>,
    merge_window: f64,
    max_elements: usize,
}

impl Tracker {
    pub(crate) fn new(merge_window: f64, max_elements: usize) -> Tracker {
        Tracker {
            elements: Vec::new(),
            current: HashMap::new(),
            recent: HashMap::new(),
            merge_window,
            max_elements,
        }
    }

    /// Record the state of the screen at time `t`.
    pub(crate) fn update(&mut self, t: f64, runs: &[Run]) -> Result<()> {
        let mut next: HashMap<Key, usize> = HashMap::with_capacity(runs.len());
        for r in runs {
            let key = (r.row, r.col, r.text.clone(), r.style);
            if let Some(&idx) = self.current.get(&key) {
                next.insert(key, idx);
                continue;
            }
            // Resurrect a run that died within the merge window: the same
            // content reappeared, treat it as one continuous element.
            if let Some(&(idx, died_t)) = self.recent.get(&key) {
                if t - died_t <= self.merge_window {
                    self.elements[idx].died = None;
                    self.recent.remove(&key);
                    next.insert(key, idx);
                    continue;
                }
            }
            if self.elements.len() >= self.max_elements {
                return Err(Error::LimitExceeded(format!(
                    "SVG would exceed {} animated elements; shorten the session, \
                     raise --merge-window, or render with --static",
                    self.max_elements
                )));
            }
            self.elements.push(Element {
                row: r.row,
                col: r.col,
                text: r.text.clone(),
                style: r.style,
                cells: r.cells,
                born: t,
                died: None,
            });
            next.insert(key, self.elements.len() - 1);
        }
        let old = std::mem::replace(&mut self.current, next);
        for (k, &idx) in &old {
            if !self.current.contains_key(k) {
                self.elements[idx].died = Some(t);
                self.recent.insert(k.clone(), (idx, t));
            }
        }
        self.recent
            .retain(|_, &mut (_, dt)| t - dt <= self.merge_window + 1.0);
        Ok(())
    }

    pub(crate) fn elements(&self) -> &[Element] {
        &self.elements
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use svgterm_core::{Color, Grid, Style};

    fn run(row: usize, col: usize, text: &str) -> Run {
        Run {
            row,
            col,
            text: text.to_string(),
            style: Style::default(),
            cells: text.chars().count(),
        }
    }

    #[test]
    fn tracks_birth_and_death() {
        let mut tr = Tracker::new(0.12, 1000);
        tr.update(0.1, &[run(0, 0, "hello")]).unwrap();
        assert_eq!(tr.elements().len(), 1);
        tr.update(0.2, &[]).unwrap();
        assert_eq!(tr.elements()[0].died, Some(0.2));
    }

    #[test]
    fn identical_content_is_not_duplicated() {
        let mut tr = Tracker::new(0.12, 1000);
        tr.update(0.1, &[run(0, 0, "hi")]).unwrap();
        tr.update(0.2, &[run(0, 0, "hi")]).unwrap();
        assert_eq!(tr.elements().len(), 1);
        assert_eq!(tr.elements()[0].died, None);
    }

    #[test]
    fn resurrection_within_merge_window() {
        let mut tr = Tracker::new(0.12, 1000);
        tr.update(0.1, &[run(0, 0, "A")]).unwrap();
        tr.update(0.2, &[run(0, 0, "B")]).unwrap(); // A dies
        tr.update(0.25, &[run(0, 0, "A")]).unwrap(); // A back within window
        assert_eq!(tr.elements().len(), 2); // A + B, not A + B + A'
        assert_eq!(tr.elements()[0].died, None);
        assert_eq!(tr.elements()[1].died, Some(0.25));
    }

    #[test]
    fn no_resurrection_outside_merge_window() {
        let mut tr = Tracker::new(0.12, 1000);
        tr.update(0.1, &[run(0, 0, "A")]).unwrap();
        tr.update(0.2, &[run(0, 0, "B")]).unwrap();
        tr.update(0.9, &[run(0, 0, "A")]).unwrap(); // far outside window
        assert_eq!(tr.elements().len(), 3);
    }

    #[test]
    fn respects_element_limit() {
        let mut tr = Tracker::new(0.0, 2);
        assert!(tr.update(0.1, &[run(0, 0, "a"), run(1, 0, "b")]).is_ok());
        assert!(tr.update(0.2, &[run(0, 0, "c")]).is_err());
    }

    #[test]
    fn styled_spaces_distinct_keys() {
        let mut tr = Tracker::new(0.0, 1000);
        let mut a = run(0, 0, " ");
        a.style.bg = Color::Indexed(4);
        let mut b = run(0, 0, " ");
        b.style.bg = Color::Indexed(5);
        tr.update(0.1, &[a]).unwrap();
        tr.update(0.2, &[b]).unwrap();
        assert_eq!(tr.elements().len(), 2);
    }

    #[test]
    fn runs_from_real_grid() {
        let mut g = Grid::new(10, 2);
        g.set(
            0,
            0,
            svgterm_core::Cell {
                ch: 'x',
                style: Style::default(),
            },
        );
        let mut tr = Tracker::new(0.12, 1000);
        tr.update(0.0, &g.runs()).unwrap();
        assert_eq!(tr.elements().len(), 1);
        assert_eq!(tr.elements()[0].text, "x");
    }
}
