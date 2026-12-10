//! Resolves a connected group of series into clusters, instead of merging pair by pair.
//!
//! A chain of individually plausible pairs is how one hub ends up holding ten works: `A~B` and
//! `B~C` each clear the bar while `A` and `C` share nothing. Average linkage makes a join answer
//! to every scored pair across it, so one strong edge cannot carry a cluster whose other members
//! disagree.

use std::collections::{BTreeMap, BTreeSet};

use tankovault_domain::title_keys::folded_key;

use crate::PairSide;
use crate::pair::strong_ids;

/// Most distinct folded listing keys one cluster may hold before it is frozen.
///
/// A prior, not a fitted value: the labelled hubs that turned out to be one work held well under
/// this many spellings, the contaminated ones well over.
pub const HUB_MAX_KEYS: usize = 12;

/// Largest group resolved; a larger one joins nothing automatically.
pub const MAX_NODES: usize = 64;

/// One series in the group.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Node {
    /// Folded keys of its listing titles.
    pub keys: BTreeSet<String>,
    /// Trusted strong ids, by kind.
    pub ids: BTreeMap<String, BTreeSet<String>>,
}

impl Node {
    /// Builds a node from the facts the pair scorer reads.
    #[must_use]
    pub fn of(side: PairSide<'_>) -> Self {
        let mut ids: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for id in strong_ids(side).into_iter().filter(|i| i.trusted) {
            ids.entry(id.kind.to_owned())
                .or_default()
                .insert(id.id.to_owned());
        }
        Self {
            keys: side
                .source_titles
                .iter()
                .map(|t| folded_key(t))
                .filter(|k| !k.is_empty())
                .collect(),
            ids,
        }
    }

    fn absorb(&mut self, other: &Self) {
        self.keys.extend(other.keys.iter().cloned());
        for (kind, ids) in &other.ids {
            self.ids
                .entry(kind.clone())
                .or_default()
                .extend(ids.iter().cloned());
        }
    }

    /// Whether `self` and `other` together break the hub guard.
    fn guard_trips(&self, other: &Self) -> bool {
        let keys = self.keys.union(&other.keys).count();
        // A kind held on one side only still counts: a node can already carry two ids.
        let ids_split = self.ids.keys().chain(other.ids.keys()).any(|kind| {
            let mine = self.ids.get(kind).into_iter().flatten();
            let theirs = other.ids.get(kind).into_iter().flatten();
            mine.chain(theirs).collect::<BTreeSet<_>>().len() > 1
        });
        keys > HUB_MAX_KEYS || ids_split
    }
}

/// One scored pair of the group.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Edge {
    /// Index into the nodes.
    pub a: usize,
    /// Index into the nodes.
    pub b: usize,
    /// The pair's v2 score.
    pub score: f32,
    /// A hard block or a cannot-link: no cluster may hold both ends.
    pub blocked: bool,
}

/// Assigns each node a cluster label; equal labels belong together.
///
/// Agglomerative, highest mean first: two clusters join while the mean of the scored pairs
/// across them is at least `link`, none of those pairs is blocked, and the union passes the hub
/// guard ([`HUB_MAX_KEYS`] keys, one trusted id per kind). Unscored pairs do not count toward the
/// mean. A group over [`MAX_NODES`] stays as singletons.
///
/// ```
/// use tankovault_matcher::cluster::{Edge, Node, resolve};
///
/// // A~B and B~C are strong, A~C is scored against: the chain does not close.
/// let nodes = vec![Node::default(); 3];
/// let edge = |a, b, score| Edge { a, b, score, blocked: false };
/// let labels = resolve(&nodes, &[edge(0, 1, 12.0), edge(1, 2, 10.0), edge(0, 2, -6.0)], 9.0);
/// assert_eq!(labels[0], labels[1]);
/// assert_ne!(labels[1], labels[2]);
/// ```
#[must_use]
pub fn resolve(nodes: &[Node], edges: &[Edge], link: f32) -> Vec<usize> {
    let n = nodes.len();
    let mut label: Vec<usize> = (0..n).collect();
    if n > MAX_NODES {
        return label;
    }
    let mut merged: Vec<Node> = nodes.to_vec();
    let edges: Vec<&Edge> = edges
        .iter()
        .filter(|e| e.a < n && e.b < n && e.a != e.b)
        .collect();
    loop {
        // (sum, count, blocked) of the scored pairs between each two current clusters.
        let mut across: BTreeMap<(usize, usize), (f32, u16, bool)> = BTreeMap::new();
        for e in &edges {
            let (x, y) = (label[e.a], label[e.b]);
            if x == y {
                continue;
            }
            let entry = across.entry((x.min(y), x.max(y))).or_default();
            entry.0 += e.score;
            entry.1 = entry.1.saturating_add(1);
            entry.2 |= e.blocked;
        }
        let best = across
            .into_iter()
            .filter(|&((x, y), (_, _, blocked))| !blocked && !merged[x].guard_trips(&merged[y]))
            .map(|(pair, (sum, count, _))| (pair, sum / f32::from(count)))
            .filter(|&(_, mean)| mean >= link)
            .max_by(|a, b| a.1.total_cmp(&b.1).then_with(|| b.0.cmp(&a.0)));
        let Some(((x, y), _)) = best else {
            return label;
        };
        let other = merged[y].clone();
        merged[x].absorb(&other);
        for l in &mut label {
            if *l == y {
                *l = x;
            }
        }
    }
}

fn find(root: &mut [usize], mut i: usize) -> usize {
    while root[i] != i {
        root[i] = root[root[i]];
        i = root[i];
    }
    i
}

/// [`resolve`] over each connected group of `nodes` separately.
///
/// Groups are joined by unblocked pairs scoring at least `connect`, so a batch of unrelated
/// pairs is not one oversized group; every pair inside a group still counts toward its means.
/// Labels are node indexes, comparable across groups.
#[must_use]
pub fn resolve_groups(nodes: &[Node], edges: &[Edge], link: f32, connect: f32) -> Vec<usize> {
    let n = nodes.len();
    let mut root: Vec<usize> = (0..n).collect();
    for e in edges.iter().filter(|e| e.a < n && e.b < n) {
        if !e.blocked && e.score >= connect {
            let (x, y) = (find(&mut root, e.a), find(&mut root, e.b));
            root[x.max(y)] = x.min(y);
        }
    }
    let mut groups: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for i in 0..n {
        let r = find(&mut root, i);
        groups.entry(r).or_default().push(i);
    }
    let mut label: Vec<usize> = (0..n).collect();
    for members in groups.values().filter(|m| m.len() > 1) {
        let local: BTreeMap<usize, usize> =
            members.iter().enumerate().map(|(l, &g)| (g, l)).collect();
        let sub_nodes: Vec<Node> = members.iter().map(|&g| nodes[g].clone()).collect();
        let sub_edges: Vec<Edge> = edges
            .iter()
            .filter_map(|e| {
                Some(Edge {
                    a: *local.get(&e.a)?,
                    b: *local.get(&e.b)?,
                    ..*e
                })
            })
            .collect();
        for (l, cluster) in resolve(&sub_nodes, &sub_edges, link)
            .into_iter()
            .enumerate()
        {
            label[members[l]] = members[cluster];
        }
    }
    label
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edge(a: usize, b: usize, score: f32) -> Edge {
        Edge {
            a,
            b,
            score,
            blocked: false,
        }
    }

    fn keyed(keys: &[&str]) -> Node {
        Node {
            keys: keys.iter().map(|k| (*k).to_owned()).collect(),
            ids: BTreeMap::new(),
        }
    }

    fn with_id(kind: &str, id: &str) -> Node {
        Node {
            keys: BTreeSet::new(),
            ids: BTreeMap::from([(kind.to_owned(), BTreeSet::from([id.to_owned()]))]),
        }
    }

    /// A node that already holds two ids of a kind must not join one that holds none.
    ///
    /// The guard compared only kinds present on both sides, so a contaminated hub with two
    /// anilist ids kept absorbing id-less series.
    #[test]
    fn a_node_with_two_ids_of_a_kind_joins_nothing_in_either_order() {
        let mut hub = with_id("anilist", "1");
        hub.ids
            .get_mut("anilist")
            .expect("kind")
            .insert("2".to_owned());
        for nodes in [
            vec![hub.clone(), Node::default()],
            vec![Node::default(), hub.clone()],
        ] {
            let labels = resolve(&nodes, &[edge(0, 1, 12.0)], 9.0);
            assert_ne!(labels[0], labels[1]);
        }
    }

    /// A chain of strong pairs must not pull in a member scored against the rest.
    ///
    /// Pair-by-pair merging joined `A~B`, then `B~C` once `B` held `A`'s titles, which is how
    /// hubs collected unrelated works one plausible step at a time.
    #[test]
    fn a_chain_does_not_close_over_a_disagreeing_member() {
        let nodes = vec![Node::default(); 3];
        let labels = resolve(
            &nodes,
            &[edge(0, 1, 12.0), edge(1, 2, 10.0), edge(0, 2, -9.0)],
            9.0,
        );
        assert_eq!(labels[0], labels[1]);
        assert_ne!(labels[0], labels[2]);
    }

    #[test]
    fn agreeing_members_join_into_one_cluster() {
        let nodes = vec![Node::default(); 3];
        let labels = resolve(
            &nodes,
            &[edge(0, 1, 12.0), edge(1, 2, 10.0), edge(0, 2, 9.5)],
            9.0,
        );
        assert!(labels.iter().all(|&l| l == labels[0]));
    }

    #[test]
    fn a_blocked_pair_keeps_its_ends_apart_whatever_the_mean() {
        let nodes = vec![Node::default(); 3];
        let mut blocked = edge(0, 2, 30.0);
        blocked.blocked = true;
        let labels = resolve(&nodes, &[edge(0, 1, 30.0), edge(1, 2, 30.0), blocked], 9.0);
        assert_ne!(labels[0], labels[2]);
    }

    #[test]
    fn two_trusted_ids_of_one_kind_never_share_a_cluster() {
        let nodes = vec![with_id("anilist", "1"), with_id("anilist", "2")];
        let labels = resolve(&nodes, &[edge(0, 1, 20.0)], 9.0);
        assert_ne!(labels[0], labels[1]);
        let same = vec![with_id("anilist", "1"), with_id("anilist", "1")];
        let labels = resolve(&same, &[edge(0, 1, 20.0)], 9.0);
        assert_eq!(labels[0], labels[1]);
    }

    #[test]
    fn a_cluster_over_the_key_limit_is_frozen() {
        let many: Vec<String> = (0..HUB_MAX_KEYS).map(|i| format!("k{i}")).collect();
        let many: Vec<&str> = many.iter().map(String::as_str).collect();
        let nodes = vec![keyed(&many), keyed(&["other"])];
        let labels = resolve(&nodes, &[edge(0, 1, 20.0)], 9.0);
        assert_ne!(labels[0], labels[1]);
    }

    #[test]
    fn an_oversized_group_joins_nothing() {
        let nodes = vec![Node::default(); MAX_NODES + 1];
        let labels = resolve(&nodes, &[edge(0, 1, 20.0)], 9.0);
        assert_ne!(labels[0], labels[1]);
    }

    #[test]
    fn unrelated_pairs_resolve_as_separate_groups() {
        let nodes = vec![Node::default(); MAX_NODES * 2 + 2];
        let mut edges: Vec<Edge> = (0..=MAX_NODES)
            .map(|i| edge(2 * i, 2 * i + 1, 20.0))
            .collect();
        edges.push(edge(0, 3, -9.0));
        let labels = resolve_groups(&nodes, &edges, 9.0, 2.0);
        assert!((0..=MAX_NODES).all(|i| labels[2 * i] == labels[2 * i + 1]));
        assert_ne!(labels[0], labels[2]);
    }
}
