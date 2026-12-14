//! Optional PipeWire production stream. All stream operations run on the
//! Wayland event thread. No GPU waits or Rust callbacks on the realtime thread.
use anyhow::{Context, Result, bail, ensure};
use moeland_viewer::Viewer;
use pipewire as pw;
use pw::{
    loop_::Timeout,
    main_loop::MainLoopRc,
    properties::properties,
    spa::{
        param::{
            ParamType,
            format::{FormatProperties as F, MediaSubtype, MediaType},
            video::VideoFormat,
        },
        pod::{Object, Pod, Property, Value, object, property, serialize::PodSerializer},
        sys,
        utils::{Direction, Fraction, Rectangle, SpaTypes},
    },
    stream::{StreamFlags, StreamListener, StreamRc, StreamState},
};
use serde::Deserialize;
use serde_json::{Value as Json, json};
use std::{
    cell::Cell,
    io::Cursor,
    os::fd::BorrowedFd,
    rc::Rc,
    sync::mpsc::{self, Receiver, TryRecvError},
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    pub enabled: bool,
    width: u32,
    height: u32,
    fps: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            enabled: false,
            width: 768,
            height: 1080,
            fps: 30,
        }
    }
}

impl Settings {
    pub fn validate(self) -> Result<()> {
        ensure!(
            (64..=4096).contains(&self.width)
                && (64..=4096).contains(&self.height)
                && self.width * self.height <= 3840 * 2160,
            "PipeWire size must be 64..4096 per side and at most 3840×2160 pixels"
        );
        ensure!((1..=60).contains(&self.fps), "PipeWire fps must be 1..60");
        Ok(())
    }

    fn stride(self) -> u32 {
        self.width * 4
    }

    fn padded_stride(self) -> u32 {
        self.stride()
            .next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT)
    }

    fn format(self) -> Object {
        object!(
            SpaTypes::ObjectParamFormat,
            ParamType::EnumFormat,
            property!(F::MediaType, Id, MediaType::Video),
            property!(F::MediaSubtype, Id, MediaSubtype::Raw),
            property!(F::VideoFormat, Id, VideoFormat::RGBA),
            property!(
                F::VideoSize,
                Rectangle,
                Rectangle {
                    width: self.width,
                    height: self.height
                }
            ),
            property!(
                F::VideoFramerate,
                Fraction,
                Fraction {
                    num: self.fps,
                    denom: 1
                }
            ),
        )
    }

    // Leave memory allocation to PipeWire. The consumer advertises a mask
    // of accepted memory types, not a fixed SPA_DATA_MemFd value.
    fn buffers(self) -> Object {
        let int = |key, value: u32| Property::new(key, Value::Int(value as i32));
        object!(
            SpaTypes::ObjectParamBuffers,
            ParamType::Buffers,
            int(sys::SPA_PARAM_BUFFERS_buffers, 4),
            int(sys::SPA_PARAM_BUFFERS_blocks, 1),
            int(sys::SPA_PARAM_BUFFERS_stride, self.stride()),
            int(sys::SPA_PARAM_BUFFERS_size, self.stride() * self.height),
        )
    }
}

fn serialize(object: Object) -> Result<Vec<u8>> {
    Ok(
        PodSerializer::serialize(Cursor::new(Vec::new()), &Value::Object(object))
            .map_err(|e| anyhow::anyhow!("PipeWire parameter serialization: {e:?}"))?
            .0
            .into_inner(),
    )
}

pub struct Output {
    // Listener must unregister before the stream is dropped.
    _listener: StreamListener<()>,
    stream: StreamRc,
    main: MainLoopRc,
    failure: Rc<Cell<Option<pw::Error>>>,
    settings: Settings,
    capture: Option<Capture>,
    frames: u64,
    next: Instant,
    dirty: bool,
}

impl Output {
    pub fn open(settings: Settings) -> Result<Self> {
        settings.validate()?;
        let main = MainLoopRc::new(None)?;
        let context = pw::context::ContextRc::new(&main, None)?;
        let core = context.connect_rc(None).context("connecting to PipeWire")?;
        let stream = StreamRc::new(
            core,
            "moeland",
            properties! {
                *pw::keys::NODE_NAME => "moeland",
                *pw::keys::NODE_DESCRIPTION => "moeland",
                *pw::keys::MEDIA_TYPE => "Video",
                *pw::keys::MEDIA_CLASS => "Stream/Output/Video",
                *pw::keys::MEDIA_CATEGORY => "Playback",
                *pw::keys::MEDIA_ROLE => "Production",
            },
        )?;
        let failure = Rc::new(Cell::new(None));
        let report = failure.clone();
        let buffers = serialize(settings.buffers())?;
        ensure!(
            Pod::from_bytes(&buffers).is_some(),
            "invalid PipeWire buffer parameters"
        );
        let listener = stream
            .add_local_listener::<()>()
            .param_changed(move |stream, _, id, param| {
                if id == ParamType::Format.as_raw()
                    && param.is_some()
                    && let Err(e) = stream.update_params(&mut [Pod::from_bytes(&buffers).unwrap()])
                {
                    report.set(Some(e));
                }
            })
            .register()?;
        let format = serialize(settings.format())?;
        stream.connect(
            Direction::Output,
            None,
            StreamFlags::DRIVER | StreamFlags::MAP_BUFFERS,
            &mut [Pod::from_bytes(&format).context("invalid PipeWire format")?],
        )?;
        let output = Self {
            _listener: listener,
            stream,
            main,
            failure,
            settings,
            capture: None,
            frames: 0,
            next: Instant::now(),
            dirty: true,
        };
        // Report failed registration to the command that enabled the source.
        let deadline = Instant::now() + Duration::from_secs(2);
        while output.stream.state() == StreamState::Connecting {
            let wait = deadline
                .checked_duration_since(Instant::now())
                .context("PipeWire registration timed out")?;
            output.dispatch(Timeout::Finite(wait))?;
        }
        output.dispatch(Timeout::None)?;
        Ok(output)
    }

    pub fn fd(&self) -> BorrowedFd<'_> {
        self.main.loop_().fd()
    }

    fn dispatch(&self, timeout: Timeout) -> Result<()> {
        let rc = self.main.loop_().iterate(timeout);
        if rc < 0 && rc != -(rustix::io::Errno::INTR.raw_os_error()) {
            return Err(std::io::Error::from_raw_os_error(-rc).into());
        }
        if let Some(error) = self.failure.take() {
            return Err(error).context("negotiating PipeWire buffers");
        }
        match self.stream.state() {
            StreamState::Error(reason) => bail!("PipeWire stream: {reason}"),
            StreamState::Unconnected => bail!("PipeWire disconnected"),
            _ => Ok(()),
        }
    }

    pub fn status(&self) -> Json {
        json!({"node":self.stream.node_id(), "name":"moeland", "streaming":self.stream.state()==StreamState::Streaming,
            "width":self.settings.width,"height":self.settings.height,"fps":self.settings.fps,"frames":self.frames})
    }

    pub fn reset(&mut self) {
        self.capture = None;
        self.dirty = true;
        self.next = Instant::now();
    }

    pub fn delay(&self) -> Option<Duration> {
        self.capture.as_ref().map(|c| {
            if c.pending.is_some() {
                Duration::from_millis(2)
            } else {
                self.next.saturating_duration_since(Instant::now())
            }
        })
    }

    pub fn update(&mut self, viewer: &mut Viewer, changed: bool, hidden: bool) -> Result<()> {
        self.dispatch(Timeout::None)?;
        if self.stream.state() != StreamState::Streaming {
            self.reset();
            return Ok(());
        }
        self.dirty |= changed;
        let capture = self
            .capture
            .get_or_insert_with(|| Capture::new(viewer, self.settings));
        if capture.pending.is_some() {
            if !capture.ready()? {
                return Ok(());
            }
        } else {
            let now = Instant::now();
            if now < self.next {
                return Ok(());
            }
            // Keep a steady cadence across late wakeups, skipping missed frames.
            let interval = Duration::from_secs_f64(1. / self.settings.fps as f64);
            self.next += interval;
            if self.next <= now {
                self.next = now + interval;
            }
            if !hidden && (self.dirty || !capture.mapped) {
                capture.render(viewer, self.settings)?;
                self.dirty = false;
                return Ok(());
            }
        }
        // Never block for a slow consumer. A static pose keeps its last
        // mapped readback, so duplicate frames require no further GPU work.
        if let Some(mut buffer) = self.stream.dequeue_buffer() {
            let data = buffer
                .datas_mut()
                .first_mut()
                .context("empty PipeWire buffer")?;
            let size = self.settings.stride() * self.settings.height;
            let dest = data
                .data()
                .context("unmapped PipeWire buffer")?
                .get_mut(..size as usize)
                .context("undersized PipeWire buffer")?;
            if hidden {
                dest.fill(0);
            } else {
                let src = capture.staging.slice(..).get_mapped_range();
                pack(&src, dest, self.settings);
            }
            let chunk = data.chunk_mut();
            *chunk.offset_mut() = 0;
            *chunk.size_mut() = size;
            *chunk.stride_mut() = self.settings.stride() as i32;
            drop(buffer);
            self.frames += 1;
        }
        self.stream.trigger_process()?;
        Ok(())
    }
}

fn pack(src: &[u8], dst: &mut [u8], settings: Settings) {
    if settings.padded_stride() == settings.stride() {
        dst.copy_from_slice(src);
    } else {
        for (row, padded) in dst
            .chunks_exact_mut(settings.stride() as usize)
            .zip(src.chunks_exact(settings.padded_stride() as usize))
        {
            row.copy_from_slice(&padded[..row.len()]);
        }
    }
}

struct Capture {
    device: wgpu::Device,
    queue: wgpu::Queue,
    texture: wgpu::Texture,
    staging: wgpu::Buffer,
    mapped: bool,
    pending: Option<Receiver<Result<(), wgpu::BufferAsyncError>>>,
}

impl Capture {
    fn new(viewer: &Viewer, settings: Settings) -> Self {
        let (device, queue) = viewer.gpu();
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("OBS portrait"),
            size: wgpu::Extent3d {
                width: settings.width,
                height: settings.height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let staging = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("OBS readback"),
            size: (settings.padded_stride() * settings.height) as u64,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            device,
            queue,
            texture,
            staging,
            mapped: false,
            pending: None,
        }
    }

    fn render(&mut self, viewer: &mut Viewer, settings: Settings) -> Result<()> {
        if self.mapped {
            self.staging.unmap();
            self.mapped = false;
        }
        let mut encoder = self.device.create_command_encoder(&Default::default());
        viewer
            .scene_mut()
            .encode_committed(&mut encoder, &self.texture)?;
        encoder.copy_texture_to_buffer(
            self.texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &self.staging,
                layout: wgpu::TexelCopyBufferLayout {
                    bytes_per_row: Some(settings.padded_stride()),
                    ..Default::default()
                },
            },
            self.texture.size(),
        );
        let (tx, rx) = mpsc::channel();
        encoder.map_buffer_on_submit(&self.staging, wgpu::MapMode::Read, .., move |result| {
            // Disabling the stream can drop the receiver during the copy.
            let _ = tx.send(result);
        });
        self.queue.submit([encoder.finish()]);
        self.pending = Some(rx);
        Ok(())
    }

    fn ready(&mut self) -> Result<bool> {
        self.device.poll(wgpu::PollType::Poll)?;
        match self.pending.as_ref().unwrap().try_recv() {
            Ok(result) => result?,
            Err(TryRecvError::Empty) => return Ok(false),
            Err(e) => return Err(e.into()),
        }
        self.mapped = true;
        self.pending = None;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_bound_gpu_allocations_and_frame_period() {
        let settings: Settings = toml::from_str("").unwrap();
        assert!(!settings.enabled);
        settings.validate().unwrap();
        for invalid in [
            "fps=0",
            "fps=61",
            "width=0",
            "height=4294967295",
            "width=4096\nheight=4096",
        ] {
            assert!(
                toml::from_str::<Settings>(invalid)
                    .unwrap()
                    .validate()
                    .is_err()
            );
        }
        assert!(toml::from_str::<Settings>("enable=true").is_err());
    }

    #[test]
    fn obs_gets_tightly_packed_rgba_even_for_unaligned_widths() {
        for width in [64, 65, 750, 768] {
            let settings = Settings {
                width,
                height: 64,
                ..Settings::default()
            };
            let stride = settings.stride() as usize;
            let padded = settings.padded_stride() as usize;
            let mut source = vec![0xff; padded * 64];
            for (index, row) in source.chunks_exact_mut(padded).enumerate() {
                row[..stride].fill(index as u8);
            }
            let mut result = vec![0; stride * 64];
            pack(&source, &mut result, settings);
            for (index, row) in result.chunks_exact(stride).enumerate() {
                assert!(row.iter().all(|&v| v == index as u8));
            }
        }
    }

    #[test]
    fn advertises_fixed_alpha_format() {
        let settings = Settings {
            width: 720,
            height: 1280,
            fps: 60,
            enabled: true,
        };
        let bytes = serialize(settings.format()).unwrap();
        let mut format = pw::spa::param::video::VideoInfoRaw::new();
        format.parse(Pod::from_bytes(&bytes).unwrap()).unwrap();
        assert_eq!(format.format(), VideoFormat::RGBA);
        assert_eq!([format.size().width, format.size().height], [720, 1280]);
        assert_eq!([format.framerate().num, format.framerate().denom], [60, 1]);
    }
}
