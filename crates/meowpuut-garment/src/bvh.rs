//! A bounding-volume tree over boxes, built from stable-sorted Morton codes
//! (OUTFITS §2.3 rule 4): the same boxes give the same tree and the same
//! visiting order everywhere.

use crate::math::V3;

const LEAF: usize = 4;

#[derive(Clone, Copy, Debug)]
pub struct Aabb {
    pub lo: V3,
    pub hi: V3,
}

impl Aabb {
    pub fn of(points: &[V3]) -> Aabb {
        let (mut lo, mut hi) = (points[0], points[0]);
        for p in &points[1..] {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        Aabb { lo, hi }
    }

    pub fn grown(self, by: f64) -> Aabb {
        Aabb { lo: [self.lo[0] - by, self.lo[1] - by, self.lo[2] - by], hi: [self.hi[0] + by, self.hi[1] + by, self.hi[2] + by] }
    }

    fn join(self, o: Aabb) -> Aabb {
        let mut out = self;
        for k in 0..3 {
            out.lo[k] = out.lo[k].min(o.lo[k]);
            out.hi[k] = out.hi[k].max(o.hi[k]);
        }
        out
    }

    fn overlaps(&self, o: &Aabb) -> bool {
        (0..3).all(|k| self.lo[k] <= o.hi[k] && o.lo[k] <= self.hi[k])
    }

    /// Squared distance from `p` to the box.
    fn dist2(&self, p: V3) -> f64 {
        let mut d = 0.0;
        for k in 0..3 {
            let e = (self.lo[k] - p[k]).max(p[k] - self.hi[k]).max(0.0);
            d += e * e;
        }
        d
    }
}

struct Node {
    bounds: Aabb,
    /// Items `order[from..to]` under this node.
    from: u32,
    to: u32,
    /// The second child; the first is the next node. 0 for a leaf.
    right: u32,
}

pub struct Bvh {
    nodes: Vec<Node>,
    order: Vec<u32>,
}

fn spread(x: u64) -> u64 {
    let mut x = x & 0x1f_ffff;
    x = (x | x << 32) & 0x1f_0000_0000_ffff;
    x = (x | x << 16) & 0x1f_0000_ff00_00ff;
    x = (x | x << 8) & 0x100f_00f0_0f00_f00f;
    x = (x | x << 4) & 0x10c3_0c30_c30c_30c3;
    (x | x << 2) & 0x1249_2492_4924_9249
}

impl Bvh {
    pub fn build(boxes: &[Aabb]) -> Bvh {
        let mut order: Vec<u32> = (0..boxes.len() as u32).collect();
        let mut nodes = Vec::new();
        if boxes.is_empty() {
            return Bvh { nodes, order };
        }
        let all = boxes.iter().fold(boxes[0], |a, b| a.join(*b));
        let size = [all.hi[0] - all.lo[0], all.hi[1] - all.lo[1], all.hi[2] - all.lo[2]].map(|s| if s > 0.0 { s } else { 1.0 });
        let codes: Vec<u64> = boxes
            .iter()
            .map(|b| {
                let cell = |k: usize| (((b.lo[k] + b.hi[k]) * 0.5 - all.lo[k]) / size[k] * 2_097_151.0) as u64;
                spread(cell(0)) | spread(cell(1)) << 1 | spread(cell(2)) << 2
            })
            .collect();
        order.sort_by_key(|i| (codes[*i as usize], *i));
        Self::node(boxes, &order, 0, boxes.len(), &mut nodes);
        Bvh { nodes, order }
    }

    fn node(boxes: &[Aabb], order: &[u32], from: usize, to: usize, nodes: &mut Vec<Node>) -> Aabb {
        let at = nodes.len();
        nodes.push(Node { bounds: boxes[order[from] as usize], from: from as u32, to: to as u32, right: 0 });
        let bounds = if to - from <= LEAF {
            order[from..to].iter().fold(boxes[order[from] as usize], |a, i| a.join(boxes[*i as usize]))
        } else {
            let mid = (from + to) / 2;
            let left = Self::node(boxes, order, from, mid, nodes);
            nodes[at].right = nodes.len() as u32;
            left.join(Self::node(boxes, order, mid, to, nodes))
        };
        nodes[at].bounds = bounds;
        bounds
    }

    /// Calls `hit` for every item whose box overlaps `area`, in tree order.
    pub fn overlapping(&self, area: &Aabb, hit: &mut impl FnMut(u32)) {
        if self.nodes.is_empty() {
            return;
        }
        let mut stack = vec![0u32];
        while let Some(n) = stack.pop() {
            let node = &self.nodes[n as usize];
            if !node.bounds.overlaps(area) {
                continue;
            }
            if node.right == 0 {
                for i in &self.order[node.from as usize..node.to as usize] {
                    hit(*i);
                }
            } else {
                stack.push(node.right);
                stack.push(n + 1);
            }
        }
    }

    /// The item with the least `dist2(item)` (squared distance to `p`), the
    /// first found in tree order on a tie.
    pub fn nearest(&self, p: V3, dist2: &mut impl FnMut(u32) -> f64) -> (u32, f64) {
        let mut best = (u32::MAX, f64::INFINITY);
        let mut stack = vec![0u32];
        while let Some(n) = stack.pop() {
            let node = &self.nodes[n as usize];
            if node.bounds.dist2(p) >= best.1 {
                continue;
            }
            if node.right == 0 {
                for i in &self.order[node.from as usize..node.to as usize] {
                    let d = dist2(*i);
                    if d < best.1 {
                        best = (*i, d);
                    }
                }
            } else {
                let (l, r) = (n + 1, node.right);
                if self.nodes[l as usize].bounds.dist2(p) <= self.nodes[r as usize].bounds.dist2(p) {
                    stack.push(r);
                    stack.push(l);
                } else {
                    stack.push(l);
                    stack.push(r);
                }
            }
        }
        best
    }
}
