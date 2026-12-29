//! Running many starts of a search side by side on a graphics card.
//!
//! The CPU search changes one thing at a time and is hard to beat at that. Here
//! many things change in each step, without breaking what matters:
//!
//! - Moving: areas that do not touch each other move together. Each could leave
//!   its zone on its own and keeps all its neighbours, so zones stay whole. Each
//!   is compared with the averages its zones have now, as in k-means, and then
//!   the goal cannot get worse. That holds for similar values and Poisson rates,
//!   but not for equal totals, where many moves can overshoot.
//! - Merging: every small zone picks its cheapest neighbour, and many of the
//!   cheapest mergers happen in the same round.
//!
//! The card counts in 32 bits, so the CPU works out all scores again.

use crate::{error::{Error, input}, graph::Graph};
use bytemuck::{Pod, Zeroable, cast_slice};
use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};
use wgpu::{BufferUsages as Usage, util::DeviceExt};

/// Storage buffers the program needs at once.
const STORAGE: u32 = 10;
/// Bytes that one area of one start takes, over all buffers.
const AREA_BYTES: u64 = 32;
const LEVELS: u64 = 2048;
const FLAGS: usize = 6;
const MERGED: usize = 3;
const SETTLED: usize = 5;
const MERGING: [&str; 7] =
    ["merge_reset", "merge_offer", "merge_choose", "merge_count", "merge_limit", "merge_join", "merge_rename"];
const MOVING: [&str; 4] = ["move_begin", "move_offer", "move_choose", "move_apply"];

/// Two numbers for each area whose sums say how well a zone fits, as whole
/// numbers so that adding them up is exact.
pub(crate) struct Table {
    pub rows: Vec<[i32; 2]>,
    pub scales: [f32; 2],
    pub rates: bool,
}

impl Table {
    pub fn new(rows: &[[f64; 2]], rates: bool) -> Self {
        // The largest powers of two with which no sum can overflow.
        let scales = [0, 1].map(|i| {
            let size: f64 = rows.iter().map(|r| r[i].abs()).sum();
            2f64.powf((f64::from(1 << 30) / size.max(1.0)).log2().floor())
        });
        let rows = rows.iter().map(|r| [0, 1].map(|i| (r[i] * scales[i]).round() as i32)).collect();
        Self { rows, scales: scales.map(|s| s as f32), rates }
    }
}

/// One start of a search.
pub(crate) struct Start {
    pub zones: usize,
    /// Merge until about this many zones are left.
    pub stop: usize,
    pub salt: u32,
    pub goal: f64,
    pub border: f64,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct StartData {
    zones: u32,
    stop: u32,
    salt: u32,
    goal: f32,
    border: f32,
    scales: [f32; 2],
    rates: u32,
}

struct Card {
    device: wgpu::Device,
    queue: wgpu::Queue,
    layout: wgpu::BindGroupLayout,
    merging: Vec<wgpu::ComputePipeline>,
    moving: Vec<wgpu::ComputePipeline>,
}

fn adapter() -> Option<&'static wgpu::Adapter> {
    static FOUND: OnceLock<Option<wgpu::Adapter>> = OnceLock::new();
    let find = || {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let options = wgpu::RequestAdapterOptions { power_preference: wgpu::PowerPreference::HighPerformance, ..Default::default() };
        let adapter = pollster::block_on(instance.request_adapter(&options)).ok()?;
        let info = adapter.get_info();
        // Graphics built into a processor are slower than its cores here,
        // except on Apple computers.
        let strong = info.device_type == wgpu::DeviceType::DiscreteGpu
            || (info.device_type == wgpu::DeviceType::IntegratedGpu && info.backend == wgpu::Backend::Metal);
        (strong && adapter.limits().max_storage_buffers_per_shader_stage >= STORAGE).then_some(adapter)
    };
    FOUND.get_or_init(|| catch_unwind(find).unwrap_or(None)).as_ref()
}

/// Name of the graphics card that searches can use, if there is a suitable one.
pub fn graphics_card() -> Option<String> {
    adapter().map(|a| a.get_info().name)
}

impl Card {
    fn open() -> Result<Self, Error> {
        let Some(adapter) = adapter() else { return input("this computer has no suitable graphics card") };
        let wanted = wgpu::DeviceDescriptor { required_limits: adapter.limits(), ..Default::default() };
        let (device, queue) = pollster::block_on(adapter.request_device(&wanted))
            .map_err(|e| Error::Input(format!("the graphics card could not be used: {e}")))?;
        let entries: Vec<_> = (0..=STORAGE)
            .map(|binding| wgpu::BindGroupLayoutEntry {
                binding,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: match binding {
                        0 => wgpu::BufferBindingType::Uniform,
                        _ => wgpu::BufferBindingType::Storage { read_only: binding < 5 },
                    },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            })
            .collect();
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: None, entries: &entries });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("zone design"),
            source: wgpu::ShaderSource::Wgsl(include_str!("gpu.wgsl").into()),
        });
        let pipeline = |name: &&str| {
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(name),
                layout: Some(&pipeline_layout),
                module: &module,
                entry_point: Some(name),
                compilation_options: Default::default(),
                cache: None,
            })
        };
        let (merging, moving) = (MERGING.iter().map(pipeline).collect(), MOVING.iter().map(pipeline).collect());
        Ok(Self { device, queue, layout, merging, moving })
    }
}

/// Kept open between searches, because opening it takes about a second.
static CARD: Mutex<Option<Card>> = Mutex::new(None);

/// Runs work on the card, turning any failure, such as too little memory, into
/// a message. The card is opened afresh after one.
pub(crate) fn with_batches<T>(
    graph: &Graph,
    work: impl FnOnce(&mut Batches) -> Result<T, Error>,
) -> Result<T, Error> {
    let mut card = CARD.lock().unwrap_or_else(|e| e.into_inner());
    let done = catch_unwind(AssertUnwindSafe(|| {
        if card.is_none() {
            *card = Some(Card::open()?);
        }
        work(&mut Batches::new(card.as_ref().expect("opened above"), graph))
    }));
    done.unwrap_or_else(|_| {
        *card = None;
        input("the graphics card stopped working on this search; try again, or turn off \"Use graphics card\"")
    })
}

/// Work on one map.
pub(crate) struct Batches<'a> {
    card: &'a Card,
    areas: usize,
    offsets: wgpu::Buffer,
    edges: wgpu::Buffer,
}

impl<'a> Batches<'a> {
    fn new(card: &'a Card, graph: &Graph) -> Self {
        let mut offsets = vec![0u32];
        let mut edges: Vec<[u32; 4]> = Vec::new();
        for unit in 0..graph.len() as u32 {
            let around = graph.neighbours(unit);
            for (i, (to, border)) in graph.borders(unit).enumerate() {
                let theirs = graph.neighbours(to);
                let touch = around.iter().take(32).enumerate().filter(|(j, n)| *j == i || theirs.binary_search(n).is_ok());
                edges.push([to, (border as f32).to_bits(), touch.fold(0, |bits, (j, _)| bits | 1 << j), 0]);
            }
            offsets.push(edges.len() as u32);
        }
        if edges.is_empty() {
            edges.push([0; 4]);
        }
        let fixed = |bytes: &[u8]| {
            card.device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: None, contents: bytes, usage: Usage::STORAGE })
        };
        Self { card, areas: graph.len(), offsets: fixed(cast_slice(&offsets)), edges: fixed(cast_slice(&edges)) }
    }

    /// Starts that fit on the card together, with room left for the screen and
    /// other programs.
    pub fn capacity(&self) -> usize {
        let limits = self.card.device.limits();
        let largest = limits.max_storage_buffer_binding_size.min(limits.max_buffer_size);
        let areas = self.areas as u64;
        let fits = (largest / (8 * areas)).min((512 << 20) / (AREA_BYTES * areas)).min(largest / (4 * (LEVELS + FLAGS as u64)));
        fits.clamp(1, 512) as usize
    }

    pub fn batch(&self, table: &Table, starts: &[Start]) -> Batch<'_> {
        let device = &self.card.device;
        let count = starts.len();
        let init = |bytes: &[u8], usage: Usage| {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: None, contents: bytes, usage })
        };
        let empty = |size: usize| {
            let usage = Usage::STORAGE | Usage::COPY_SRC | Usage::COPY_DST;
            device.create_buffer(&wgpu::BufferDescriptor { label: None, size: size as u64, usage, mapped_at_creation: false })
        };
        let data: Vec<StartData> = starts
            .iter()
            .map(|s| StartData {
                zones: s.zones as u32,
                stop: s.stop as u32,
                salt: s.salt,
                goal: s.goal as f32,
                border: s.border as f32,
                scales: table.scales,
                rates: table.rates.into(),
            })
            .collect();
        let cells = count * self.areas;
        let buffers = [
            init(cast_slice(&[self.areas as u32, count as u32, 0, 0]), Usage::UNIFORM),
            init(cast_slice(&data), Usage::STORAGE),
            self.offsets.clone(),
            self.edges.clone(),
            init(cast_slice(&table.rows), Usage::STORAGE),
            empty(cells * 4),
            empty(cells * 8),
            empty(cells * 4),
            empty(cells * 4),
            empty(cells * 8),
            empty(count * (FLAGS + LEVELS as usize) * 4),
        ];
        let entries: Vec<_> = (0..)
            .zip(&buffers)
            .map(|(binding, b)| wgpu::BindGroupEntry { binding, resource: b.as_entire_binding() })
            .collect();
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout: &self.card.layout, entries: &entries });
        let [.., zones, sums, _, _, _, state] = buffers;
        Batch { card: self.card, areas: self.areas, count, group, zones, sums, state }
    }
}

/// Starts being worked on together.
pub(crate) struct Batch<'a> {
    card: &'a Card,
    areas: usize,
    count: usize,
    group: wgpu::BindGroup,
    zones: wgpu::Buffer,
    sums: wgpu::Buffer,
    state: wgpu::Buffer,
}

impl Batch<'_> {
    /// Puts the zone of every area in place, and forgets earlier progress.
    pub fn load<'z>(&self, table: &Table, zonings: impl Iterator<Item = (&'z [u32], usize)>) {
        for (i, (zone_of, zones)) in zonings.enumerate() {
            let mut sums = vec![[0i32; 2]; zones];
            for (&z, row) in zone_of.iter().zip(&table.rows) {
                (0..2).for_each(|k| sums[z as usize][k] += row[k]);
            }
            let at = (i * self.areas * 4) as u64;
            self.card.queue.write_buffer(&self.zones, at, cast_slice(zone_of));
            self.card.queue.write_buffer(&self.sums, 2 * at, cast_slice(&sums));
        }
        self.card.queue.write_buffer(&self.state, 0, cast_slice(&vec![0u32; self.count * FLAGS]));
    }

    /// Merges cheap neighbours until each start is down to its `stop`, or
    /// nearly. The zone numbers left have gaps.
    pub fn merge(&self, stopped: impl Fn() -> bool) {
        self.repeat(&self.card.merging, MERGED, 400, 4, stopped);
    }

    /// Moves areas until nothing improves. Says which starts got that far.
    pub fn improve(&self, most_steps: usize, stopped: impl Fn() -> bool) -> Vec<bool> {
        self.repeat(&self.card.moving, SETTLED, most_steps, 0, stopped)
    }

    pub fn zone_of(&self) -> Vec<u32> {
        self.read(&self.zones, self.count * self.areas)
    }

    /// Repeats the steps until every start has raised `flag`. `single` is the
    /// step that runs once for each start and not once for each area.
    fn repeat(&self, steps: &[wgpu::ComputePipeline], flag: usize, most: usize, single: usize, stopped: impl Fn() -> bool) -> Vec<bool> {
        // Sent in short pieces: systems reset a card that is busy for seconds,
        // and the screen would freeze.
        let (mut done, mut piece) = (0, 1);
        loop {
            let clock = Instant::now();
            let mut encoder = self.card.device.create_command_encoder(&Default::default());
            {
                let mut pass = encoder.begin_compute_pass(&Default::default());
                pass.set_bind_group(0, &self.group, &[]);
                for _ in 0..piece {
                    for (i, step) in steps.iter().enumerate() {
                        pass.set_pipeline(step);
                        // Resetting also covers the counts, which small maps have fewer areas than.
                        let width = if flag == MERGED && i == 0 { self.areas.max(LEVELS as usize) } else { self.areas };
                        let groups = if i == single { 1 } else { width.div_ceil(64) };
                        pass.dispatch_workgroups(groups as u32, self.count as u32, 1);
                    }
                }
            }
            self.card.queue.submit([encoder.finish()]);
            done += piece;
            let flags: Vec<bool> = self.read(&self.state, self.count * FLAGS).chunks(FLAGS).map(|f| f[flag] == 1).collect();
            if flags.iter().all(|f| *f) || done >= most || stopped() {
                return flags;
            }
            if clock.elapsed() < Duration::from_millis(25) {
                piece = (2 * piece).min(16);
            } else if clock.elapsed() > Duration::from_millis(200) {
                piece = (piece / 2).max(1);
            }
        }
    }

    fn read(&self, from: &wgpu::Buffer, count: usize) -> Vec<u32> {
        let device = &self.card.device;
        let size = (count * 4) as u64;
        let usage = Usage::MAP_READ | Usage::COPY_DST;
        let copy = device.create_buffer(&wgpu::BufferDescriptor { label: None, size, usage, mapped_at_creation: false });
        let mut encoder = device.create_command_encoder(&Default::default());
        encoder.copy_buffer_to_buffer(from, 0, &copy, 0, size);
        self.card.queue.submit([encoder.finish()]);
        copy.slice(..).map_async(wgpu::MapMode::Read, |done| done.expect("results from the graphics card"));
        device.poll(wgpu::PollType::wait_indefinitely()).expect("an answer from the graphics card");
        let view = copy.slice(..).get_mapped_range().expect("results from the graphics card");
        cast_slice(&view).to_vec()
    }
}
