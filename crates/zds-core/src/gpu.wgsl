// Searches many starts side by side. See gpu.rs for the method.
struct Size { areas: u32, starts: u32 }
struct Start {
  zones: u32, stop: u32, salt: u32,
  // Weight of the goal and of the border, as in the CPU search.
  goal: f32, border: f32,
  // Sums are whole numbers; dividing by these gives their true values.
  scale_x: f32, scale_y: f32,
  rates: u32,
}
// `touch` has a bit for each neighbour of the same area that `to` also touches.
struct Edge { to: u32, border: f32, touch: u32, pad: u32 }
@group(0) @binding(0) var<uniform> size: Size;
@group(0) @binding(1) var<storage, read> starts: array<Start>;
@group(0) @binding(2) var<storage, read> offsets: array<u32>;
@group(0) @binding(3) var<storage, read> edges: array<Edge>;
@group(0) @binding(4) var<storage, read> values: array<vec2<i32>>;
@group(0) @binding(5) var<storage, read_write> zone: array<u32>;
@group(0) @binding(6) var<storage, read_write> sums: array<atomic<i32>>;
// Merging: the cost of each zone's cheapest merger. Moving: 1 for areas that move.
@group(0) @binding(7) var<storage, read_write> key: array<atomic<u32>>;
// The zone it would merge with, and later the zone it became part of.
@group(0) @binding(8) var<storage, read_write> mate: array<atomic<u32>>;
// Each area's best offer: its value and the zone.
@group(0) @binding(9) var<storage, read_write> offer: array<vec2<u32>>;
@group(0) @binding(10) var<storage, read_write> state: array<atomic<u32>>;

const NONE = 0xffffffffu;
const LEVELS = 2048u;
// Places in `state`, for each start. The counts of costs come after all of these.
const FLAGS = 6u;
const ALL = 0u;
const LIMIT = 1u;
const ROUND = 2u;
const MERGED = 3u;
const MOVED = 4u;
const SETTLED = 5u;

fn flag(start: u32, which: u32) -> u32 { return atomicLoad(&state[start * FLAGS + which]); }
fn level(start: u32, i: u32) -> u32 { return size.starts * FLAGS + start * LEVELS + i; }
fn total(start: u32, z: u32) -> vec2<f32> {
  let i = 2u * (start * size.areas + z);
  return vec2(f32(atomicLoad(&sums[i])) / starts[start].scale_x, f32(atomicLoad(&sums[i + 1u])) / starts[start].scale_y);
}
fn value(start: u32, area: u32) -> vec2<f32> {
  let v = values[area];
  return vec2(f32(v.x) / starts[start].scale_x, f32(v.y) / starts[start].scale_y);
}
fn add(start: u32, z: u32, v: vec2<i32>) {
  let i = 2u * (start * size.areas + z);
  atomicAdd(&sums[i], v.x);
  atomicAdd(&sums[i + 1u], v.y);
}
fn hash(a: u32) -> u32 {
  var x = a * 747796405u + 2891336453u;
  x = ((x >> ((x >> 28u) + 4u)) ^ x) * 277803737u;
  return (x >> 22u) ^ x;
}

// How much the goal worsens when two zones become one. For values, x counts
// areas and y adds them up; for rates, x is expected cases and y is cases.
fn joining(rates: u32, a: vec2<f32>, b: vec2<f32>) -> f32 {
  if (rates == 0u) {
    let d = a.y / a.x - b.y / b.x;
    return a.x * b.x / (a.x + b.x) * d * d;
  }
  if (a.x <= 0.0 || b.x <= 0.0) { return 0.0; }
  let joint = (a.y + b.y) / (a.x + b.x);
  var cost = 0.0;
  if (a.y > 0.0) { cost += a.y * log(a.y / a.x / joint); }
  if (b.y > 0.0) { cost += b.y * log(b.y / b.x / joint); }
  return max(2.0 * cost, 0.0);
}
// How badly an area fits a zone, comparable between zones.
fn misfit(rates: u32, v: vec2<f32>, z: vec2<f32>) -> f32 {
  if (rates == 0u) {
    let d = v.y - z.y / z.x;
    return d * d;
  }
  if (z.x <= 0.0) { return 0.0; }
  let rate = z.y / z.x;
  return 2.0 * (v.x * rate - v.y * log(max(rate, 1e-30)));
}

fn merging_over(start: u32) -> bool { return flag(start, MERGED) == 1u; }

@compute @workgroup_size(64) fn merge_reset(@builtin(global_invocation_id) g: vec3<u32>) {
  if (merging_over(g.y)) { return; }
  if (g.x < LEVELS) { atomicStore(&state[level(g.y, g.x)], 0u); }
  if (g.x == 0u) { atomicStore(&state[g.y * FLAGS + ALL], 0u); }
  if (g.x >= size.areas) { return; }
  let i = g.y * size.areas + g.x;
  atomicStore(&key[i], NONE);
  atomicStore(&mate[i], NONE);
}

@compute @workgroup_size(64) fn merge_offer(@builtin(global_invocation_id) g: vec3<u32>) {
  if (g.x >= size.areas || merging_over(g.y)) { return; }
  let base = g.y * size.areas;
  let own = zone[base + g.x];
  let s = starts[g.y];
  let first = offsets[g.x];
  let last = offsets[g.x + 1u];
  var best = vec2(NONE, NONE);
  for (var i = first; i < last; i++) {
    let other = zone[base + edges[i].to];
    if (other == own) { continue; }
    var border = 0.0;
    for (var j = first; j < last; j++) {
      if (zone[base + edges[j].to] == other) { border += edges[j].border; }
    }
    // In a fixed order, so that both zones work out the same cost.
    let cost = joining(s.rates, total(g.y, min(own, other)), total(g.y, max(own, other))) * s.goal - border * s.border;
    // As whole numbers in the same order as the costs, also below zero.
    let bits = bitcast<u32>(cost);
    let k = select(bits | 0x80000000u, ~bits, bits >= 0x80000000u);
    if (k < best.x || (k == best.x && other < best.y)) { best = vec2(k, other); }
  }
  offer[base + g.x] = best;
  if (best.x != NONE) { atomicMin(&key[base + own], best.x); }
}

@compute @workgroup_size(64) fn merge_choose(@builtin(global_invocation_id) g: vec3<u32>) {
  if (g.x >= size.areas || merging_over(g.y)) { return; }
  let i = g.y * size.areas + g.x;
  let own = g.y * size.areas + zone[i];
  if (offer[i].x != NONE && offer[i].x == atomicLoad(&key[own])) { atomicMin(&mate[own], offer[i].y); }
}

@compute @workgroup_size(64) fn merge_count(@builtin(global_invocation_id) g: vec3<u32>) {
  if (g.x >= size.areas || merging_over(g.y)) { return; }
  let k = atomicLoad(&key[g.y * size.areas + g.x]);
  if (k == NONE) { return; }
  atomicAdd(&state[level(g.y, k >> 21u)], 1u);
  atomicAdd(&state[g.y * FLAGS + ALL], 1u);
}

// Finds the cost under which the cheapest half of the mergers lie.
@compute @workgroup_size(1) fn merge_limit(@builtin(global_invocation_id) g: vec3<u32>) {
  if (merging_over(g.y)) { return; }
  let at = g.y * FLAGS;
  let all = flag(g.y, ALL);
  let stop = starts[g.y].stop;
  atomicAdd(&state[at + ROUND], 1u);
  if (all <= stop) {
    atomicStore(&state[at + MERGED], 1u);
    return;
  }
  let wanted = max(min(all / 2u, all - stop), 1u);
  var found = 0u;
  var limit = 0u;
  for (var i = 0u; i < LEVELS; i++) {
    found += atomicLoad(&state[level(g.y, i)]);
    if (found >= wanted) {
      limit = i + 1u;
      break;
    }
  }
  atomicStore(&state[at + LIMIT], limit);
}

// Half of the zones, drawn afresh each round, stay; the others may join them.
fn stays(start: u32, z: u32) -> bool {
  return (hash(hash(z + starts[start].salt) + flag(start, ROUND)) & 1u) == 0u;
}

@compute @workgroup_size(64) fn merge_join(@builtin(global_invocation_id) g: vec3<u32>) {
  if (g.x >= size.areas || merging_over(g.y)) { return; }
  let i = g.y * size.areas + g.x;
  let k = atomicLoad(&key[i]);
  let to = atomicLoad(&mate[i]);
  if (k == NONE || to == NONE || (k >> 21u) >= flag(g.y, LIMIT) || stays(g.y, g.x) || !stays(g.y, to)) {
    atomicStore(&mate[i], g.x);
    return;
  }
  atomicStore(&mate[i], to);
  add(g.y, to, vec2(atomicExchange(&sums[2u * i], 0), atomicExchange(&sums[2u * i + 1u], 0)));
}

@compute @workgroup_size(64) fn merge_rename(@builtin(global_invocation_id) g: vec3<u32>) {
  if (g.x >= size.areas || merging_over(g.y)) { return; }
  let base = g.y * size.areas;
  zone[base + g.x] = atomicLoad(&mate[base + zone[base + g.x]]);
}

fn settled(start: u32) -> bool { return flag(start, SETTLED) == 1u; }

@compute @workgroup_size(1) fn move_begin(@builtin(global_invocation_id) g: vec3<u32>) {
  let at = g.y * FLAGS;
  if (atomicExchange(&state[at + MOVED], 0u) == 0u && flag(g.y, ROUND) > 0u) { atomicStore(&state[at + SETTLED], 1u); }
  atomicAdd(&state[at + ROUND], 1u);
}

@compute @workgroup_size(64) fn move_offer(@builtin(global_invocation_id) g: vec3<u32>) {
  if (g.x >= size.areas || settled(g.y)) { return; }
  let base = g.y * size.areas;
  offer[base + g.x] = vec2(0u, 0u);
  let own = zone[base + g.x];
  let first = offsets[g.x];
  let count = offsets[g.x + 1u] - first;
  // The few areas with more neighbours are left to the CPU.
  if (count == 0u || count > 32u) { return; }
  let every = NONE >> (32u - count);
  var around: array<u32, 32>;
  var inside = 0u;
  var own_border = 0.0;
  for (var i = 0u; i < count; i++) {
    around[i] = zone[base + edges[first + i].to];
    if (around[i] == own) {
      inside |= 1u << i;
      own_border += edges[first + i].border;
    }
  }
  if (inside == every || inside == 0u) { return; }
  // The zone stays whole if the neighbours left behind reach each other
  // directly. Those that need a longer way round are left to the CPU.
  var reached = inside & (~inside + 1u);
  loop {
    let before = reached;
    var rest = reached;
    loop {
      if (rest == 0u) { break; }
      reached |= edges[first + firstTrailingBit(rest)].touch & inside;
      rest &= rest - 1u;
    }
    if (reached == before) { break; }
  }
  if (reached != inside) { return; }
  let s = starts[g.y];
  let v = value(g.y, g.x);
  let now = misfit(s.rates, v, total(g.y, own));
  var best = 0.0;
  var to = 0u;
  var left = every & ~inside;
  loop {
    if (left == 0u) { break; }
    let other = around[firstTrailingBit(left)];
    var border = 0.0;
    var rest = left;
    loop {
      if (rest == 0u) { break; }
      let i = firstTrailingBit(rest);
      rest &= rest - 1u;
      if (around[i] == other) {
        border += edges[first + i].border;
        left &= ~(1u << i);
      }
    }
    let gain = (now - misfit(s.rates, v, total(g.y, other))) * s.goal + (border - own_border) * s.border;
    if (gain > best) {
      best = gain;
      to = other;
    }
  }
  if (best > 1e-7) { offer[base + g.x] = vec2(bitcast<u32>(best), to); }
}

// Of areas that touch, only the one with the best offer moves. The others are
// then sure to stay, which keeps every zone whole.
@compute @workgroup_size(64) fn move_choose(@builtin(global_invocation_id) g: vec3<u32>) {
  if (g.x >= size.areas || settled(g.y)) { return; }
  let base = g.y * size.areas;
  let own = offer[base + g.x].x;
  var moves = own > 0u;
  for (var i = offsets[g.x]; moves && i < offsets[g.x + 1u]; i++) {
    let other = offer[base + edges[i].to].x;
    moves = other < own || (other == own && edges[i].to > g.x);
  }
  atomicStore(&key[base + g.x], u32(moves));
}

@compute @workgroup_size(64) fn move_apply(@builtin(global_invocation_id) g: vec3<u32>) {
  if (g.x >= size.areas || settled(g.y)) { return; }
  let i = g.y * size.areas + g.x;
  if (atomicLoad(&key[i]) == 0u) { return; }
  let v = values[g.x];
  add(g.y, zone[i], -v);
  add(g.y, offer[i].y, v);
  zone[i] = offer[i].y;
  atomicAdd(&state[g.y * FLAGS + MOVED], 1u);
}
