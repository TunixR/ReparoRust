use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};

type Links<'a> = HashMap<&'a str, Vec<&'a str>>;

#[derive(Default)]
pub struct Flow<'a> {
    nodes: HashSet<&'a str>,
    next: Links<'a>,
    previous: Links<'a>,
}

pub struct Cycle<'a> {
    pub header: &'a str,
    pub body: HashSet<&'a str>,
}

impl<'a> Flow<'a> {
    pub fn add(&mut self, node: &'a str) {
        self.nodes.insert(node);
    }

    pub fn connect(&mut self, source: &'a str, target: &'a str) {
        self.nodes.extend([source, target]);
        self.next.entry(source).or_default().push(target);
        self.previous.entry(target).or_default().push(source);
    }

    pub fn cycles(&self) -> Option<Vec<Cycle<'a>>> {
        let entries: Vec<_> = self
            .nodes
            .iter()
            .copied()
            .filter(|node| !self.previous.contains_key(node))
            .collect();
        if reached(&entries, &self.next, None).len() < self.nodes.len() {
            return None;
        }
        let mut cycles = Vec::new();
        let mut onward = Links::new();
        for (&target, sources) in &self.previous {
            let without_target = reached(&entries, &self.next, Some(target));
            let (outside, returning): (Vec<_>, Vec<_>) = sources
                .iter()
                .partition(|source| without_target.contains(*source));
            if !returning.is_empty() {
                let mut body = reached(&returning, &self.previous, Some(target));
                body.insert(target);
                cycles.push(Cycle {
                    header: target,
                    body,
                });
            }
            for source in outside {
                onward.entry(source).or_default().push(target);
            }
        }
        cycles.sort_by_key(|cycle| Reverse(cycle.body.len()));
        self.ends(&onward).then_some(cycles)
    }

    fn ends(&self, links: &Links<'a>) -> bool {
        let mut waiting_for: HashMap<_, usize> = HashMap::new();
        for target in links.values().flatten() {
            *waiting_for.entry(*target).or_default() += 1;
        }
        let mut ready: Vec<_> = self
            .nodes
            .iter()
            .copied()
            .filter(|node| !waiting_for.contains_key(node))
            .collect();
        let mut passed = 0;
        while let Some(node) = ready.pop() {
            passed += 1;
            for target in links.get(node).into_iter().flatten() {
                let waiting = waiting_for.entry(*target).or_default();
                *waiting -= 1;
                if *waiting == 0 {
                    ready.push(target);
                }
            }
        }
        passed == self.nodes.len()
    }
}

fn reached<'a>(from: &[&'a str], links: &Links<'a>, without: Option<&str>) -> HashSet<&'a str> {
    let mut reached = HashSet::new();
    let mut pending = from.to_vec();
    while let Some(node) = pending.pop() {
        if Some(node) != without && reached.insert(node) {
            pending.extend(links.get(node).into_iter().flatten());
        }
    }
    reached
}
