//! Asynchronous alpha sampling for the desktop input region.
use anyhow::Result;
use std::{
    collections::VecDeque,
    sync::mpsc::{self, Receiver, TryRecvError},
};

type MapResult = Result<(), wgpu::BufferAsyncError>;

pub struct AlphaMask {
    size: [u32; 2],
    pipeline: wgpu::ComputePipeline,
    words: wgpu::Buffer,
    reads: VecDeque<(wgpu::Buffer, Receiver<MapResult>)>,
    free: Vec<wgpu::Buffer>,
}

impl AlphaMask {
    pub fn new(device: &wgpu::Device, size: [u32; 2]) -> Self {
        let module = device.create_shader_module(wgpu::include_wgsl!("mask.wgsl"));
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("moeland input mask"),
            layout: None,
            module: &module,
            entry_point: None,
            compilation_options: wgpu::PipelineCompilationOptions {
                constants: &[("width", size[0] as f64), ("height", size[1] as f64)],
                ..Default::default()
            },
            cache: None,
        });
        let cells = u64::from(size[0].div_ceil(2)) * u64::from(size[1].div_ceil(2));
        let words = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("alpha bits"),
            size: cells.div_ceil(32) * 4,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        Self {
            size,
            pipeline,
            words,
            reads: VecDeque::new(),
            free: vec![],
        }
    }

    pub fn encode(
        &mut self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        source: &wgpu::TextureView,
    ) {
        let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(source),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: self.words.as_entire_binding(),
                },
            ],
        });
        {
            let mut pass = encoder.begin_compute_pass(&Default::default());
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &bindings, &[]);
            pass.dispatch_workgroups((self.words.size() as u32).div_ceil(4 * 64), 1, 1);
        }
        let staging = self.free.pop().unwrap_or_else(|| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("alpha readback"),
                size: self.words.size(),
                usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        });
        encoder.copy_buffer_to_buffer(&self.words, 0, &staging, 0, self.words.size());
        let (tx, rx) = mpsc::channel();
        encoder.map_buffer_on_submit(&staging, wgpu::MapMode::Read, .., move |result| {
            // A resize or destroyed viewer may have already dropped the receiver.
            let _ = tx.send(result);
        });
        self.reads.push_back((staging, rx));
    }
    pub fn pending(&self) -> bool {
        !self.reads.is_empty()
    }

    pub fn poll(&mut self, device: &wgpu::Device) -> Result<Option<Vec<[i32; 4]>>> {
        if !self.pending() {
            return Ok(None);
        }
        device.poll(wgpu::PollType::Poll)?;
        let mut result = None;
        while let Some((_, rx)) = self.reads.front() {
            match rx.try_recv() {
                Ok(ready) => ready?,
                Err(TryRecvError::Empty) => break,
                Err(e) => return Err(e.into()),
            }
            let (buffer, _) = self.reads.pop_front().unwrap();
            result = Some(regions(self.size, &buffer.slice(..).get_mapped_range()));
            buffer.unmap();
            self.free.push(buffer);
        }
        Ok(result)
    }
}

// Merge runs horizontally and extend identical spans on successive rows.
fn regions([width, height]: [u32; 2], bits: &[u8]) -> Vec<[i32; 4]> {
    let (cols, rows) = (width.div_ceil(2), height.div_ceil(2));
    let mut rectangles: Vec<[i32; 4]> = vec![];
    let mut runs = vec![None::<usize>; cols as usize];
    for y in 0..rows {
        let solid = |x: u32| {
            let index = y * cols + x;
            bits[(index / 8) as usize] & (1 << (index % 8)) != 0
        };
        let mut x = 0;
        while x < cols {
            if !solid(x) {
                x += 1;
                continue;
            }
            let start = x;
            while x < cols && solid(x) {
                x += 1;
            }
            let w = ((x * 2).min(width) - start * 2) as i32;
            let h = (height - y * 2).min(2) as i32;
            let top = (y * 2) as i32;
            let slot = &mut runs[start as usize];
            if let Some(i) = *slot
                && rectangles[i][2] == w
                && rectangles[i][1] + rectangles[i][3] == top
            {
                rectangles[i][3] += h;
            } else {
                *slot = Some(rectangles.len());
                rectangles.push([(start * 2) as i32, top, w, h]);
            }
        }
    }
    rectangles
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn merges_without_filling_transparent_holes() {
        assert_eq!(
            regions([5, 5], &[0b11011011, 1]),
            vec![[0, 0, 4, 4], [0, 4, 5, 1]]
        );
        assert!(regions([3, 3], &[0]).is_empty());
    }
}
