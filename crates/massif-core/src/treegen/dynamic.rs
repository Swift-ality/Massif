//! Trees of the Dynamic Trees mod: laid in its own blocks (branches of a
//! radius, leaves of a hydration, rooty soil under the trunk), so that once
//! exported they are the mod's trees, felled, grown and withered by it.
//!
//! This is what the mod does when a world is generated, done here: a shape
//! of a species (a "JoCode", the mod's own, in `assets/dynamic_trees`) is
//! drawn as branches, each made as thick as those it carries, leaves are
//! stamped at the twigs and settled by the mod's rules of hydration, and
//! what nothing holds rots away. It ports `JoCode.generate`,
//! `InflatorNode`, `CellKits`, `LeafClusters`, `TreeHelper.ageVolume`,
//! `Species.handleRot` and the features that make a trunk or a top. Dynamic
//! Trees is under the MIT licence (see `THIRD_PARTY_NOTICES.md`).
//!
//! Places are (x, y, z) with the soil at (0, 0, 0) and the foot of the
//! trunk over it. Sides are in the game's order: down, up, north, south,
//! west, east.

use super::{Crown, SOURCE, TreeParams};
use crate::objects::ObjectDef;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::OnceLock;

/// The mod's namespace.
pub const NAMESPACE: &str = "dynamictrees";

/// (y, z, x): in the order an object keeps its blocks.
type At = (i32, i32, i32);

const SIDES: [At; 6] = [(-1, 0, 0), (1, 0, 0), (0, -1, 0), (0, 1, 0), (0, 0, -1), (0, 0, 1)];
/// The eight places around a trunk, (x, z), anticlockwise from the north:
/// the opposite one is four further on.
const AROUND: [(&str, i32, i32); 8] = [("n", 0, -1), ("nw", -1, -1), ("w", -1, 0), ("sw", -1, 1), ("s", 0, 1), ("se", 1, 1), ("e", 1, 0), ("ne", 1, -1)];
const FOOT: At = (1, 0, 0);
/// The thickest branch that fits in a block; a thicker trunk has shells
/// around it.
const BLOCK_RADIUS: u8 = 8;
const THICKEST: u8 = 24;
const FORK: u8 = 6;
const RETURN: u8 = 7;

fn add(a: At, b: At) -> At {
    (a.0 + b.0, a.1 + b.1, a.2 + b.2)
}

fn opposite(side: usize) -> usize {
    side ^ 1
}

/// How leaves live around a species' twigs.
struct Kit {
    /// The leaves stamped around a twig: its size, the twig's place in it,
    /// then the hydrations, layer by layer from the bottom.
    size: [i32; 3],
    centre: [i32; 3],
    cluster: &'static str,
    /// Rules, the first that holds: hydration, how many neighbours of it,
    /// what the leaves then have.
    rules: &'static [(u8, u8, u8)],
    /// What leaves of a hydration give, by the side asked from: below,
    /// above, around.
    leaves: [[u8; 5]; 3],
    /// What a twig gives by side, and one with a branch under it.
    twig: [u8; 6],
    top_twig: [u8; 6],
}

const DECIDUOUS: Kit = Kit {
    size: [5, 4, 5],
    centre: [2, 1, 2],
    cluster: "0000001110011100111000000 0111013431140411343101110 0111012321134311232101110 0000001110011100111000000",
    rules: &[(5, 1, 4), (4, 2, 3), (3, 2, 2), (4, 1, 1), (3, 1, 1), (2, 1, 1)],
    leaves: [[0, 1, 2, 3, 4]; 3],
    twig: [5; 6],
    top_twig: [5; 6],
};
const CONIFER: Kit = Kit {
    size: [5, 2, 5],
    centre: [2, 0, 2],
    cluster: "0010001210120210121000100 0000000100011100010000000",
    rules: &[(5, 1, 4), (4, 1, 3), (3, 1, 2), (2, 1, 1)],
    leaves: [[0; 5], [0, 1, 2, 2, 4], [0, 1, 2, 0, 2]],
    twig: [2, 2, 3, 3, 3, 3],
    top_twig: [2, 5, 3, 3, 3, 3],
};
const ACACIA: Kit = Kit {
    size: [7, 2, 7],
    centre: [3, 0, 3],
    cluster: "0011100012221012343211240421123432101222100011100 0000000001110001222100122210012221000111000000000",
    rules: &[(5, 1, 4), (4, 2, 3), (4, 1, 2), (3, 1, 2), (2, 1, 1)],
    leaves: [[0; 5], [0, 0, 0, 3, 3], [0, 1, 2, 3, 4]],
    twig: [0, 3, 5, 5, 5, 5],
    top_twig: [0, 3, 5, 5, 5, 5],
};
const DARK_OAK: Kit = Kit {
    size: [7, 5, 7],
    centre: [3, 1, 3],
    cluster: "0000000001110001000100100010010001000111000000000 0011100012221012343211240421123432101222100011100 0000000001110001222100124210012221000111000000000 0000000000000000111000012100001110000000000000000 0000000000000000000000001000000000000000000000000",
    rules: &[(5, 1, 4), (4, 2, 3), (4, 1, 2), (3, 1, 2), (2, 1, 1)],
    leaves: [[0, 1, 2, 3, 3], [0, 1, 2, 3, 3], [0, 1, 2, 3, 4]],
    twig: [5; 6],
    top_twig: [5; 6],
};

/// A species of the mod, as its tree pack describes it.
pub struct Kind {
    /// Its id in the mod, `mega_spruce`.
    pub id: &'static str,
    /// Its wood and leaves: `oak` for `oak_branch` and `oak_leaves`.
    pub family: &'static str,
    kit: &'static Kit,
    /// Leaves under more than this many others die.
    smother: u8,
    tapering: f32,
    max_radius: u8,
    /// How high over its foot leaves are laid, and how far along its
    /// branches the mod follows them.
    leaf_height: i32,
    depth: u32,
    /// A tuft of leaves at its top.
    topper: bool,
    /// Its foot widens.
    flare: bool,
    /// How many vines hang from it, and how long at most.
    vines: (usize, u64),
    codes: &'static str,
}

macro_rules! codes {
    ($id:literal) => {
        include_str!(concat!("../../assets/dynamic_trees/", $id, ".txt"))
    };
}

const PLAIN: Kind = Kind { id: "oak", family: "oak", kit: &DECIDUOUS, smother: 4, tapering: 0.3, max_radius: 8, leaf_height: 32, depth: 32, topper: false, flare: false, vines: (0, 0), codes: codes!("oak") };

/// The species grown: the mod's trees of the overworld whose branches and
/// leaves follow its common rules (mangroves, azaleas and the Nether's
/// fungi have ones of their own).
static KINDS: [Kind; 11] = [
    PLAIN,
    Kind { id: "swamp_oak", vines: (24, 7), codes: codes!("swamp_oak"), ..PLAIN },
    Kind { id: "birch", family: "birch", tapering: 0.1, codes: codes!("birch"), ..PLAIN },
    Kind { id: "tall_birch", family: "birch", tapering: 0.05, codes: codes!("tall_birch"), ..PLAIN },
    Kind { id: "spruce", family: "spruce", kit: &CONIFER, smother: 3, tapering: 0.25, topper: true, codes: codes!("spruce"), ..PLAIN },
    Kind { id: "mega_spruce", family: "spruce", kit: &CONIFER, smother: 3, tapering: 0.25, max_radius: 24, topper: true, codes: codes!("mega_spruce"), ..PLAIN },
    Kind { id: "jungle", family: "jungle", tapering: 0.2, depth: 64, vines: (16, 16), codes: codes!("jungle"), ..PLAIN },
    Kind { id: "mega_jungle", family: "jungle", tapering: 0.17, max_radius: 24, leaf_height: 40, depth: 64, flare: true, vines: (16, 16), codes: codes!("mega_jungle"), ..PLAIN },
    Kind { id: "dark_oak", family: "dark_oak", kit: &DARK_OAK, smother: 3, max_radius: 24, flare: true, codes: codes!("dark_oak"), ..PLAIN },
    Kind { id: "acacia", family: "acacia", kit: &ACACIA, smother: 2, tapering: 0.15, codes: codes!("acacia"), ..PLAIN },
    Kind { id: "cherry", family: "cherry", smother: 5, codes: codes!("cherry"), ..PLAIN },
];

/// The woods the mod has trees of.
pub const WOODS: [&str; 7] = ["oak", "spruce", "birch", "jungle", "acacia", "dark_oak", "cherry"];

/// A shape of a species: the radius of the circle it was grown in, its
/// code, and how high its branches go.
struct Shape {
    radius: i32,
    code: &'static str,
    height: i32,
}

/// The shapes of species `k`, from the lowest to the highest.
fn shapes(k: usize) -> &'static [Shape] {
    static ALL: [OnceLock<Vec<Shape>>; KINDS.len()] = [const { OnceLock::new() }; KINDS.len()];
    ALL[k].get_or_init(|| {
        let mut out: Vec<Shape> = KINDS[k]
            .codes
            .lines()
            .filter_map(|l| l.trim().split_once(':'))
            .filter_map(|(r, code)| {
                let radius = r.trim().parse().ok()?;
                let code = code.trim();
                // (A few shapes are not whole trees by the mod's own rules.)
                let t = Tree::grow(&KINDS[k], radius, code, 0)?;
                Some(Shape { radius, code, height: t.branches.keys().map(|p| p.0).max()? })
            })
            .collect();
        out.sort_by(|a, b| (a.height, a.radius, a.code).cmp(&(b.height, b.radius, b.code)));
        out.dedup_by(|a, b| a.code == b.code);
        out
    })
}

/// The mod's species for the tree `p` describes: by its leaves, the mod's
/// tall one when the tree is taller than the common one grows, a swamp oak
/// for an oak that weeps. `None` when the mod has none: a palm, a dead or
/// bare tree, a bush, another wood.
fn kind_of(p: &TreeParams) -> Option<usize> {
    if !p.form.is_alive() || p.leaf_density <= 0.0 || p.crown == Crown::Palm || p.height < LOWEST {
        return None;
    }
    let of = |id: &str| KINDS.iter().position(|k| k.id == id);
    let or_tall = |id: &str, tall: &str| {
        let k = of(id)?;
        let highest = shapes(k).last().map_or(0, |s| s.height);
        if p.height > (highest + 4) as f32 { of(tall) } else { Some(k) }
    };
    match p.leaves.as_str() {
        "oak" if p.crown == Crown::Weeping => of("swamp_oak"),
        "birch" => or_tall("birch", "tall_birch"),
        "spruce" => or_tall("spruce", "mega_spruce"),
        "jungle" => or_tall("jungle", "mega_jungle"),
        wood if WOODS.contains(&wood) => of(wood),
        _ => None,
    }
}

/// A tree lower than this is a bush: the game's blocks make it.
const LOWEST: f32 = 4.0;

/// Whether the mod has a tree for what `p` describes.
pub fn has(p: &TreeParams) -> bool {
    kind_of(p).is_some()
}

/// How many shapes about as high a tree of a height is picked from.
const CHOICE: usize = 24;

/// The shapes of species `k` about as high as `p` asks.
fn choice(k: usize, p: &TreeParams) -> &'static [Shape] {
    let all = shapes(k);
    let n = CHOICE.min(all.len());
    // (Leaves stand some two blocks over the highest branch.)
    let want = p.height - 2.0;
    let far = |i: usize| (all[i].height as f32 - want).abs();
    let first = (0..=all.len() - n).min_by(|&a, &b| (far(a) + far(a + n - 1)).total_cmp(&(far(b) + far(b + n - 1)))).unwrap_or(0);
    &all[first..first + n]
}

/// The shape of `p`: of those about as high as it asks, one by its seed,
/// seeds in a row giving different ones.
fn shape_of(k: usize, p: &TreeParams) -> &'static Shape {
    let some = choice(k, p);
    let n = some.len();
    // (Seven steps on for each seed: high and low ones in turn.)
    let step = if n.is_multiple_of(7) { 5 } else { 7 };
    &some[(p.seed % n as u64) as usize * step % n]
}

/// The radius of the crown of the trees of `p`, in blocks, about.
pub fn crown(p: &TreeParams) -> Option<f32> {
    let some = choice(kind_of(p)?, p);
    Some(some.iter().map(|s| s.radius as f32).sum::<f32>() / some.len() as f32 + 1.5)
}

/// The mod's tree for `p`, or `None` when it has none.
pub fn grow(p: &TreeParams, name: &str) -> Option<ObjectDef> {
    let k = kind_of(p)?;
    let s = shape_of(k, p);
    Some(Tree::grow(&KINDS[k], s.radius, s.code, p.seed)?.object(name))
}

struct Tree {
    kind: &'static Kind,
    /// Each branch's radius, in sixteenths of a block.
    branches: BTreeMap<At, u8>,
    /// Each leaf's hydration, 1 to 4.
    leaves: BTreeMap<At, u8>,
    /// The shells of a trunk wider than a block: the side the trunk is on.
    shells: BTreeMap<At, &'static str>,
    /// The side each vine holds to.
    vines: BTreeMap<At, &'static str>,
    ends: Vec<At>,
}

/// The branches followed from the foot, and what is known on the way.
struct Walk {
    /// Leaves to lay, twigs (16) and branches (32).
    map: HashMap<At, u8>,
    half: i32,
    side: i32,
    radius: f32,
    last: Option<At>,
    top: Option<At>,
}

impl Walk {
    fn put(&mut self, leaf_height: i32, p: At, v: u8, larger: bool) {
        let inside = |a: i32| (-self.half..self.side - self.half).contains(&a);
        if inside(p.1) && inside(p.2) && (0..leaf_height).contains(&(p.0 - 1)) {
            let old = self.map.entry(p).or_insert(0);
            if !larger || v >= *old {
                *old = v;
            }
        }
    }
}

impl Tree {
    fn grow(kind: &'static Kind, radius: i32, code: &str, seed: u64) -> Option<Tree> {
        const DIGITS: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let steps: Vec<u8> = code.chars().filter_map(|c| DIGITS.find(c)).flat_map(|n| [(n >> 3) as u8, (n & 7) as u8]).collect();
        let mut t = Tree { kind, branches: BTreeMap::new(), leaves: BTreeMap::new(), shells: BTreeMap::new(), vines: BTreeMap::new(), ends: Vec::new() };
        t.draw(&steps, 0, (0, 0, 0));
        t.branches.get(&FOOT)?;
        let side = radius * 2 + kind.kit.size[0];
        let mut walk = Walk { map: HashMap::new(), half: side / 2, side, radius: 1.0, last: None, top: None };
        if !t.follow(&mut walk, FOOT, 0, 0) {
            return None;
        }
        t.lay_leaves(walk.map);
        let all: BTreeSet<At> = t.leaves.keys().copied().collect();
        t.age(all, 3);
        t.rot();
        if t.ends.is_empty() || !t.branches.contains_key(&FOOT) {
            return None;
        }
        t.finish(seed);
        Some(t)
    }

    /// Draw the branches of `code` from step `i` on; gives the step after.
    fn draw(&mut self, code: &[u8], mut i: usize, mut at: At) -> usize {
        let mut stopped = false;
        while i < code.len() {
            match code[i] {
                FORK if !stopped => i = self.draw(code, i + 1, at),
                FORK => {
                    // (A fork past where the branch met the ground.)
                    let mut depth = 1;
                    i += 1;
                    while i < code.len() && depth > 0 {
                        depth += i32::from(code[i] == FORK) - i32::from(code[i] == RETURN);
                        i += 1;
                    }
                }
                RETURN => return i + 1,
                side => {
                    at = add(at, SIDES[side as usize]);
                    stopped |= at.0 < 1;
                    if !stopped {
                        self.branches.insert(at, 1);
                    }
                    i += 1;
                }
            }
        }
        i
    }

    /// Make the branches from `at` on as thick as those they carry, and
    /// note where leaves go. `false` where they run in a loop, or deeper
    /// than the mod follows them.
    fn follow(&mut self, w: &mut Walk, at: At, from: usize, depth: u32) -> bool {
        if depth >= self.kind.depth {
            return false;
        }
        w.radius = 1.0;
        if w.top.is_none() && !self.branches.contains_key(&add(at, SIDES[1])) {
            w.top = Some(at);
        }
        for (side, d) in SIDES.iter().enumerate() {
            let next = add(at, *d);
            if side != from && self.branches.contains_key(&next) && !self.follow(w, next, opposite(side), depth + 1) {
                return false;
            }
        }
        let mut area = w.radius * w.radius;
        let mut twig = true;
        for (side, d) in SIDES.iter().enumerate().filter(|(side, _)| *side != from) {
            let next = add(at, *d);
            debug_assert!(side < 6);
            if Some(next) == w.last {
                twig = false;
            } else if let Some(&r) = self.branches.get(&next) {
                area += r as f32 * r as f32;
            }
        }
        let kit = self.kind.kit;
        if twig {
            w.put(self.kind.leaf_height, at, 16, false);
            let [lx, _, lz] = kit.size;
            for (i, v) in kit.cluster.bytes().filter(|b| *b != b' ').enumerate() {
                let i = i as i32;
                let p = (i / (lx * lz) - kit.centre[1], i / lx % lz - kit.centre[2], i % lx - kit.centre[0]);
                w.put(self.kind.leaf_height, add(at, p), v - b'0', true);
            }
        } else {
            // (1.5: the mod's allowance for trees that have not lived.)
            let mut r = (area.sqrt() + self.kind.tapering * 1.5).min(self.kind.max_radius as f32);
            let trunk = w.top.is_some_and(|t| at.1 == t.1 && at.2 == t.2 && at.0 <= t.0);
            if !trunk {
                r = r.min(BLOCK_RADIUS as f32);
            }
            w.radius = r.max(2.0);
            self.set_radius(at, w.radius as u8);
            w.put(self.kind.leaf_height, at, 32, false);
        }
        let near = |p: At| (p.0 - at.0).pow(2) + (p.1 - at.1).pow(2) + (p.2 - at.2).pow(2) == 1;
        if !w.last.is_some_and(near) {
            self.ends.push(at);
        }
        w.last = Some(at);
        true
    }

    fn set_radius(&mut self, at: At, radius: u8) {
        self.branches.insert(at, radius);
        if radius > BLOCK_RADIUS {
            for (k, (_, x, z)) in AROUND.iter().enumerate() {
                let p = add(at, (0, *z, *x));
                if !self.branches.contains_key(&p) && !self.leaves.contains_key(&p) {
                    self.shells.insert(p, AROUND[(k + 4) & 7].0);
                }
            }
        }
    }

    /// Lay the leaves noted, those under too many others left out.
    fn lay_leaves(&mut self, mut map: HashMap<At, u8>) {
        let top = map.keys().map(|p| p.0).max().unwrap_or(0);
        let columns: BTreeSet<(i32, i32)> = map.keys().map(|p| (p.1, p.2)).collect();
        for (z, x) in columns {
            let mut over = 0;
            for y in (1..=top).rev() {
                let v = map.get(&(y, z, x)).copied().unwrap_or(0);
                if v == 0 {
                    over = 0;
                } else if v & 15 != 0 {
                    over += 1;
                    if over > self.kind.smother {
                        map.insert((y, z, x), 0);
                    }
                } else if v & 16 != 0 {
                    over += 1;
                    map.insert((y + 1, z, x), 4);
                }
            }
        }
        for (p, v) in map {
            if v & 15 != 0 && !self.branches.contains_key(&p) && !self.shells.contains_key(&p) {
                self.leaves.insert(p, v & 15);
            }
        }
    }

    /// The hydration leaves at `at` get from what is around them; 0 where
    /// they dry out.
    fn hydration(&self, at: At) -> u8 {
        let kit = self.kind.kit;
        let mut near = [0u8; 8];
        for (side, d) in SIDES.iter().enumerate() {
            let p = add(at, *d);
            // The side of the neighbour that is turned to the leaves.
            let face = opposite(side);
            let gives = if let Some(&h) = self.leaves.get(&p) {
                kit.leaves[face.min(2)][h as usize]
            } else if self.branches.get(&p) == Some(&1) {
                if self.branches.contains_key(&add(p, SIDES[0])) { kit.top_twig[face] } else { kit.twig[face] }
            } else {
                0
            };
            near[gives as usize] += 1;
        }
        kit.rules.iter().find(|(h, n, _)| near[*h as usize] >= *n).map_or(0, |r| r.2)
    }

    fn free(&self, p: At) -> bool {
        p.0 > 1 && !self.branches.contains_key(&p) && !self.leaves.contains_key(&p) && !self.shells.contains_key(&p)
    }

    /// Let the leaves of `active` live `rounds` turns: dry out, or spread
    /// where the sky is open over them.
    fn age(&mut self, mut active: BTreeSet<At>, rounds: usize) {
        let top = self.branches.keys().chain(self.leaves.keys()).map(|p| p.0).max().unwrap_or(0) + 1;
        for _ in 0..rounds {
            let mut again = BTreeSet::new();
            for p in active {
                let Some(&old) = self.leaves.get(&p) else { continue };
                let new = self.hydration(p);
                if new == 0 {
                    self.leaves.remove(&p);
                } else {
                    self.leaves.insert(p, new);
                    // (Leaves of the least hydration spread one time in four.)
                    if new > 1 || (p.0 * 7 + p.1 * 13 + p.2 * 31) & 3 == 0 {
                        for d in SIDES {
                            let q = add(p, d);
                            if self.free(q) && (q.0 + 1..=top).all(|y| self.free((y, q.1, q.2))) {
                                let h = self.hydration(q);
                                if h > 0 {
                                    self.leaves.insert(q, h);
                                }
                            }
                        }
                    }
                }
                if new != old {
                    again.insert(p);
                    again.extend(SIDES.map(|d| add(p, d)));
                }
            }
            active = again;
        }
    }

    /// Whether something holds the branch at `at`: another branch (or the
    /// soil) and one thing more, leaves for a twig.
    fn held(&self, at: At) -> bool {
        let twig = self.branches.get(&at) == Some(&1);
        let (mut wood, mut any) = (0, 0);
        for d in SIDES {
            let p = add(at, d);
            if self.branches.contains_key(&p) || p == (0, 0, 0) {
                wood += 1;
                any += 1;
            } else if twig && self.leaves.contains_key(&p) {
                any += 1;
            }
        }
        wood >= 1 && any >= 2
    }

    /// The twigs nothing holds rot away, back to what is held.
    fn rot(&mut self) {
        for end in std::mem::take(&mut self.ends) {
            let mut queue = vec![end];
            let mut rotted = false;
            while let Some(p) = queue.pop() {
                if self.branches.contains_key(&p) && !self.held(p) {
                    self.branches.remove(&p);
                    rotted = true;
                    queue.extend(SIDES.map(|d| add(p, d)));
                }
            }
            if rotted {
                let near = self.leaves.keys().copied().filter(|p| (p.0 - end.0).abs().max((p.1 - end.1).abs()).max((p.2 - end.2).abs()) <= 4).collect();
                self.age(near, 2);
            } else if self.branches.get(&end) == Some(&1) {
                self.ends.push(end);
            }
        }
    }

    /// Its top, its foot, its leaves settled so that the game dries none
    /// out, and its vines.
    fn finish(&mut self, seed: u64) {
        let mut tuft = [None; 3];
        if self.kind.topper {
            // (The first of the highest, as the mod picks it.)
            let mut top = self.ends[0];
            for &e in &self.ends {
                if e.0 > top.0 {
                    top = e;
                }
            }
            for (k, h) in [4, 3, 1].into_iter().enumerate() {
                let p = (top.0 + 1 + k as i32, top.1, top.2);
                if !self.branches.contains_key(&p) {
                    self.leaves.insert(p, h);
                    tuft[k] = Some(p);
                }
            }
        }
        if self.kind.flare {
            let r = self.branches.get(&(3, 0, 0)).copied().unwrap_or(0);
            if r > 6 {
                self.set_radius((2, 0, 0), (r + 1).min(THICKEST));
                self.set_radius(FOOT, (r + 2).min(THICKEST));
            }
        }
        for _ in 0..64 {
            let mut settled = true;
            for p in self.leaves.keys().copied().collect::<Vec<_>>() {
                if tuft.contains(&Some(p)) {
                    continue;
                }
                let h = self.hydration(p);
                if h == 0 {
                    self.leaves.remove(&p);
                    settled = false;
                } else if self.leaves.insert(p, h) != Some(h) {
                    settled = false;
                }
            }
            if settled {
                break;
            }
        }
        let (many, long) = self.kind.vines;
        if many == 0 {
            return;
        }
        let spots: Vec<(At, usize)> = self.leaves.keys().filter(|p| p.0 > 3).flat_map(|&p| (2..6).map(move |s| (add(p, SIDES[s]), opposite(s)))).filter(|(p, _)| self.free(*p)).collect();
        for k in 0..many.min(spots.len()) {
            let draw = |salt: u64| mix(seed ^ (k as u64) << 8 ^ salt);
            let (mut p, side) = spots[(draw(1) % spots.len() as u64) as usize];
            for _ in 0..1 + draw(2) % long {
                if p.0 < 3 || !self.free(p) || self.vines.contains_key(&p) {
                    break;
                }
                self.vines.insert(p, ["", "", "north", "south", "west", "east"][side]);
                p.0 -= 1;
            }
        }
    }

    fn object(&self, name: &str) -> ObjectDef {
        let family = self.kind.family;
        let mut blocks: BTreeMap<At, String> = BTreeMap::new();
        for (p, side) in &self.vines {
            let holds = |s: &str| s == *side;
            blocks.insert(*p, format!("minecraft:vine[east={},north={},south={},up=false,west={}]", holds("east"), holds("north"), holds("south"), holds("west")));
        }
        blocks.extend(self.leaves.iter().map(|(p, h)| (*p, format!("{NAMESPACE}:{family}_leaves[distance={h},persistent=false,waterlogged=false]"))));
        blocks.extend(self.shells.iter().map(|(p, side)| (*p, format!("{NAMESPACE}:trunk_shell[coredir={side},waterlogged=false]"))));
        blocks.extend(self.branches.iter().map(|(p, r)| (*p, format!("{NAMESPACE}:{family}_branch[radius={r},waterlogged=false]"))));
        // The export makes it of the ground it stands in (see `rooty`).
        blocks.insert((0, 0, 0), rooty("minecraft:grass_block"));
        let low = blocks.keys().fold((0, 0, 0), |a, p| (a.0.min(p.0), a.1.min(p.1), a.2.min(p.2)));
        let high = blocks.keys().fold((0, 0, 0), |a, p| (a.0.max(p.0), a.1.max(p.1), a.2.max(p.2)));
        let (w, h, l) = (high.2 - low.2 + 1, high.0 - low.0 + 1, high.1 - low.1 + 1);
        let mut palette = vec!["minecraft:air".to_owned()];
        let mut data = vec![0u16; (w * h * l) as usize];
        for (p, state) in blocks {
            let k = palette.iter().position(|s| *s == state).unwrap_or_else(|| {
                palette.push(state);
                palette.len() - 1
            });
            data[(((p.0 - low.0) * l + p.1 - low.1) * w + p.2 - low.2) as usize] = k as u16;
        }
        let mut def = ObjectDef::new(name, [w as u16, h as u16, l as u16], palette, data);
        def.anchor = [-low.2 as u16, (1 - low.0) as u16, -low.1 as u16];
        def.source = SOURCE.to_owned();
        def
    }
}

/// A number from a number (SplitMix64's).
fn mix(n: u64) -> u64 {
    let n = n.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let n = (n ^ (n >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    let n = (n ^ (n >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    n ^ (n >> 31)
}

/// The grounds the mod's trees root in, in every version of it.
const SOILS: [&str; 27] = [
    "grass_block", "dirt", "coarse_dirt", "rooted_dirt", "podzol", "mycelium", "moss_block", "mud", "clay", "gravel", "sand", "red_sand", "terracotta", "white_terracotta", "orange_terracotta", "yellow_terracotta", "brown_terracotta", "red_terracotta",
    "light_gray_terracotta", "netherrack", "soul_sand", "soul_soil", "crimson_nylium", "warped_nylium", "end_stone", "farmland", "dirt_path",
];

/// The soil a tree of the mod stands on in ground `state`: the mod's own of
/// that ground, of dirt where it has none.
pub fn rooty(state: &str) -> String {
    let name = state.split('[').next().unwrap_or(state);
    let soil = match name.strip_prefix("minecraft:") {
        Some("farmland" | "dirt_path") | None => "dirt",
        Some(s) if SOILS.contains(&s) => s,
        Some(_) => "dirt",
    };
    format!("{NAMESPACE}:rooty_{soil}[fertility=0,is_variant=false]")
}

/// Whether `state` is the soil under a tree of the mod.
pub fn is_rooty(state: &str) -> bool {
    state.strip_prefix(NAMESPACE).is_some_and(|s| s.starts_with(":rooty_"))
}

/// Whether `state` is the wood of a tree of the mod (or the soil it stands
/// on): without one block of it, what it carries falls.
pub fn is_wood(state: &str) -> bool {
    is_rooty(state) || state.strip_prefix(NAMESPACE).is_some_and(|s| s.split('[').next().is_some_and(|s| s.ends_with("_branch") || s == ":trunk_shell"))
}

/// The radius of the branch `state`, in sixteenths of a block; `None` for
/// any other block.
pub fn branch_radius(state: &str) -> Option<u8> {
    let (name, props) = state.strip_prefix(NAMESPACE)?.split_once('[')?;
    if !name.ends_with("_branch") {
        return None;
    }
    props.trim_end_matches(']').split(',').find_map(|p| p.strip_prefix("radius="))?.parse().ok()
}

/// The game's block that looks like block `state` of the mod, for its
/// colour and textures: `dynamictrees:oak_branch[radius=3]` is oak wood. The
/// state itself when it is not one of the mod's.
pub fn look(state: &str) -> std::borrow::Cow<'_, str> {
    let Some(rest) = state.strip_prefix(NAMESPACE).and_then(|s| s.strip_prefix(':')) else { return state.into() };
    let name = rest.split('[').next().unwrap_or(rest);
    if let Some(wood) = name.strip_suffix("_branch") {
        format!("minecraft:{wood}_wood[axis=y]").into()
    } else if name.ends_with("_leaves") {
        format!("minecraft:{name}[distance=1,persistent=true,waterlogged=false]").into()
    } else if let Some(soil) = name.strip_prefix("rooty_") {
        format!("minecraft:{soil}").into()
    } else if name == "trunk_shell" {
        // (It does not say of which tree: the conifers' are the most.)
        "minecraft:spruce_wood[axis=y]".into()
    } else {
        state.into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::treegen::{Engine, Form, TreePreset, TreeScale};

    fn cells(def: &ObjectDef) -> BTreeMap<At, &str> {
        let [w, h, l] = def.size.map(|s| s as usize);
        let mut out = BTreeMap::new();
        for (i, &k) in def.blocks.iter().enumerate().filter(|(_, k)| **k != 0) {
            assert!(i < w * h * l);
            out.insert(((i / (w * l)) as i32 - def.anchor[1] as i32 + 1, (i / w % l) as i32 - def.anchor[2] as i32, (i % w) as i32 - def.anchor[0] as i32), def.palette[k as usize].as_str());
        }
        out
    }

    /// Every species has shapes, and each is a tree the mod keeps: its soil
    /// under its foot, every branch joined to it, every leaf hydrated as the
    /// mod's rules say.
    #[test]
    fn every_shape_is_a_tree_the_mod_keeps() {
        for (k, kind) in KINDS.iter().enumerate() {
            let all = shapes(k);
            assert!(all.len() >= 80, "{}: {} shapes", kind.id, all.len());
            for s in all {
                let t = Tree::grow(kind, s.radius, s.code, 3).unwrap();
                let mut seen = BTreeSet::from([FOOT]);
                let mut queue = vec![FOOT];
                while let Some(p) = queue.pop() {
                    queue.extend(SIDES.map(|d| add(p, d)).into_iter().filter(|q| t.branches.contains_key(q) && seen.insert(*q)));
                }
                assert_eq!(seen.len(), t.branches.len(), "{} {}: a branch on its own", kind.id, s.code);
                assert!(t.branches.values().all(|r| (1..=kind.max_radius + 2).contains(r)));
                let dry = t.leaves.iter().filter(|(p, h)| t.hydration(**p) != **h).count();
                assert!(dry <= if kind.topper { 3 } else { 0 }, "{} {}: {dry} leaves the game would change", kind.id, s.code);
                assert!(t.shells.keys().all(|p| !t.leaves.contains_key(p) && !t.branches.contains_key(p)));
                let def = t.object("t");
                let c = cells(&def);
                assert!(is_rooty(c[&(0, 0, 0)]) && branch_radius(c[&FOOT]).is_some());
            }
        }
    }

    /// The generator's species become the mod's: taller ones its tall
    /// species, and what it has no tree for stays the game's.
    #[test]
    fn settings_pick_the_mods_species() {
        let at = |p: TreePreset, s: TreeScale| kind_of(&TreeParams { engine: Engine::Dynamic, ..p.params_at(s) }).map(|k| KINDS[k].id);
        assert_eq!(at(TreePreset::Oak, TreeScale::Game), Some("oak"));
        assert_eq!(at(TreePreset::Spruce, TreeScale::Game), Some("spruce"));
        assert_eq!(at(TreePreset::GiantSequoia, TreeScale::Grand), Some("mega_spruce"));
        assert_eq!(at(TreePreset::Cherry, TreeScale::Game), Some("cherry"));
        assert_eq!(at(TreePreset::Palm, TreeScale::Game), None);
        assert_eq!(at(TreePreset::Dead, TreeScale::Game), None);
        let p = TreeParams { engine: Engine::Dynamic, ..TreePreset::Oak.params_at(TreeScale::Game) };
        let oak = crate::treegen::grow(&p, "Oak");
        assert!(oak.palette[1..].iter().all(|s| s.starts_with("dynamictrees:")), "{:?}", oak.palette);
        assert_eq!(oak, crate::treegen::grow(&p, "Oak"), "the same tree for the same seed");
        assert_ne!(oak.blocks, crate::treegen::grow(&TreeParams { seed: p.seed + 1, ..p.clone() }, "Oak").blocks);
        // Fallen, it is a tree of the game's logs.
        let fallen = crate::treegen::grow(&TreeParams { form: Form::Fallen, ..p }, "Oak");
        assert!(fallen.palette.iter().all(|s| !s.starts_with("dynamictrees:")));
    }

    #[test]
    fn taller_settings_give_taller_trees() {
        let mean = |h: f32| {
            let p = TreeParams { engine: Engine::Dynamic, height: h, ..TreePreset::Spruce.params_at(TreeScale::Game) };
            (0..8).map(|k| grow(&TreeParams { seed: k, ..p.clone() }, "t").unwrap().size[1] as f32).sum::<f32>() / 8.0
        };
        let (low, mid, high) = (mean(5.0), mean(11.0), mean(28.0));
        assert!(low < mid && mid < high, "{low} {mid} {high}");
    }

    #[test]
    fn the_soil_is_the_grounds() {
        assert_eq!(rooty("minecraft:podzol[snowy=false]"), "dynamictrees:rooty_podzol[fertility=0,is_variant=false]");
        assert_eq!(rooty("minecraft:stone"), "dynamictrees:rooty_dirt[fertility=0,is_variant=false]");
        assert_eq!(look("dynamictrees:oak_branch[radius=3,waterlogged=false]"), "minecraft:oak_wood[axis=y]");
        assert_eq!(branch_radius("dynamictrees:dark_oak_branch[radius=17,waterlogged=false]"), Some(17));
    }
}
