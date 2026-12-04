//! Embedded video surface. Linux can share GL textures; other platforms use
//! the same bounded system-memory sink as the Linux fallback.
use std::sync::{atomic::{AtomicBool, Ordering}, Arc, Mutex};
use gst::prelude::*;
use slint::ComponentHandle;
use crate::{profile_scope::Scope, AppWindow};

#[cfg(slint_gstreamer_egl)]
mod linux_egl;
#[cfg(slint_gstreamer_egl)]
pub use linux_egl::install;

#[cfg(not(slint_gstreamer_egl))]
pub fn install(
    app: &AppWindow,
    pipeline: &gst::Pipeline,
    bus_sender: futures::channel::mpsc::UnboundedSender<gst::Message>,
) -> Result<gst::Element, String> {
    let sink = CpuVideoSink::new(app.as_weak())?;
    sink.activate(pipeline, bus_sender)?;
    let element = sink.element();
    pipeline.set_property("video-sink", &element);
    eprintln!("Using portable GStreamer CPU video surface (1280x720 RGBA)");
    Ok(element)
}

const CPU_FRAME_MAX_WIDTH: u32 = 1280;
const CPU_FRAME_MAX_HEIGHT: u32 = 720;

struct CpuVideoSink {
    bin: gst::Bin,
}

impl CpuVideoSink {
    fn new(window: slint::Weak<AppWindow>) -> Result<Self, String> {
        let output_caps = gst::Caps::builder("video/x-raw")
            .field("format", "RGBA")
            .field("width", CPU_FRAME_MAX_WIDTH as i32)
            .field("height", CPU_FRAME_MAX_HEIGHT as i32)
            .field("pixel-aspect-ratio", gst::Fraction::new(1, 1))
            .build();
        let convert = gst::ElementFactory::make("videoconvert")
            .build()
            .map_err(|error| format!("GStreamer videoconvert is unavailable: {error}"))?;
        let scale = gst::ElementFactory::make("videoscale")
            .build()
            .map_err(|error| format!("GStreamer videoscale is unavailable: {error}"))?;
        if scale.find_property("add-borders").is_some() {
            scale.set_property("add-borders", true);
        }
        let filter = gst::ElementFactory::make("capsfilter")
            .property("caps", &output_caps)
            .build()
            .map_err(|error| format!("Could not create CPU video caps filter: {error}"))?;
        let appsink = gst_app::AppSink::builder()
            .caps(&output_caps)
            .enable_last_sample(false)
            .max_buffers(1)
            .drop(true)
            .build();
        let appsink_element = appsink.clone().upcast::<gst::Element>();
        let bin = gst::Bin::new();
        bin.add_many([&convert, &scale, &filter, &appsink_element])
            .map_err(|error| format!("Could not assemble CPU video sink: {error}"))?;
        gst::Element::link_many([&convert, &scale, &filter, &appsink_element])
            .map_err(|error| format!("Could not link CPU video sink: {error}"))?;
        let sink_pad = convert
            .static_pad("sink")
            .ok_or("CPU video converter has no sink pad")?;
        let ghost_pad = gst::GhostPad::with_target(&sink_pad)
            .map_err(|error| format!("Could not create CPU video sink pad: {error}"))?;
        bin.add_pad(&ghost_pad)
            .map_err(|error| format!("Could not expose CPU video sink pad: {error}"))?;
        let latest = Arc::new(Mutex::new(
            None::<(Scope, slint::SharedPixelBuffer<slint::Rgba8Pixel>)>,
        ));
        let event_pending = Arc::new(AtomicBool::new(false));
        let sample_latest = latest.clone();
        let sample_pending = event_pending.clone();
        let sample_window = window.clone();
        appsink.set_callbacks(
            gst_app::AppSinkCallbacks::builder()
                .new_sample(move |appsink| {
                    let scope = Scope::capture();
                    let sample = appsink
                        .pull_sample()
                        .map_err(|_| gst::FlowError::Flushing)?;
                    let Some(info) = sample
                        .caps()
                        .and_then(|caps| gst_video::VideoInfo::from_caps(caps).ok())
                    else {
                        return Err(gst::FlowError::NotNegotiated);
                    };
                    let Some(image) = cpu_frame_image(&sample, &info) else {
                        return Ok(gst::FlowSuccess::Ok);
                    };
                    if let Ok(mut latest) = sample_latest.lock() {
                        *latest = Some((scope, image));
                    }
                    if !sample_pending.swap(true, Ordering::AcqRel) {
                        let latest = sample_latest.clone();
                        let pending = sample_pending.clone();
                        let window = sample_window.clone();
                        if window
                            .upgrade_in_event_loop(move |window| {
                                // Release the notification slot before taking the frame so a
                                // concurrent sample can schedule another event.
                                pending.store(false, Ordering::Release);
                                if let Ok(mut latest) = latest.lock() {
                                    if let Some((scope, buffer)) = latest.take() {
                                        if scope.is_current() {
                                            window.set_video_frame(slint::Image::from_rgba8(buffer));
                                        }
                                    }
                                }
                            })
                            .is_err()
                        {
                            sample_pending.store(false, Ordering::Release);
                        }
                    }
                    Ok(gst::FlowSuccess::Ok)
                })
                .build(),
        );
        Ok(Self { bin })
    }

    fn element(&self) -> gst::Element {
        self.bin.clone().upcast()
    }

    fn activate(
        &self,
        pipeline: &gst::Pipeline,
        bus_sender: futures::channel::mpsc::UnboundedSender<gst::Message>,
    ) -> Result<(), String> {
        let bus = pipeline.bus().ok_or("GStreamer playbin has no bus")?;
        bus.set_sync_handler(move |_, message| {
            let _ = bus_sender.unbounded_send(message.to_owned());
            gst::BusSyncReply::Drop
        });
        Ok(())
    }
}

fn cpu_frame_image(
    sample: &gst::Sample,
    info: &gst_video::VideoInfo,
) -> Option<slint::SharedPixelBuffer<slint::Rgba8Pixel>> {
    let width = info.width();
    let height = info.height();
    if width == 0 || height == 0 || width > CPU_FRAME_MAX_WIDTH || height > CPU_FRAME_MAX_HEIGHT {
        return None;
    }
    let row_bytes = (width as usize).checked_mul(4)?;
    let stride = usize::try_from(*info.stride().first()?).ok()?;
    let buffer = sample.buffer()?;
    let map = buffer.map_readable().ok()?;
    if !cpu_frame_layout_valid(width, height, stride, map.size()) {
        return None;
    }
    let mut pixels_buffer = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(width, height);
    let output = pixels_buffer.make_mut_slice();
    let width_usize = width as usize;
    for (y, row) in map
        .as_slice()
        .chunks_exact(stride)
        .take(height as usize)
        .enumerate()
    {
        for (x, pixel) in row[..row_bytes].chunks_exact(4).enumerate() {
            output[y * width_usize + x] = slint::Rgba8Pixel {
                r: pixel[0],
                g: pixel[1],
                b: pixel[2],
                a: pixel[3],
            };
        }
    }
    Some(pixels_buffer)
}

fn cpu_frame_layout_valid(width: u32, height: u32, stride: usize, buffer_size: usize) -> bool {
    if width == 0 || height == 0 || width > CPU_FRAME_MAX_WIDTH || height > CPU_FRAME_MAX_HEIGHT {
        return false;
    }
    let Some(row_bytes) = (width as usize).checked_mul(4) else {
        return false;
    };
    let Some(required_bytes) = stride.checked_mul(height as usize) else {
        return false;
    };
    stride >= row_bytes
        && buffer_size >= required_bytes
        && row_bytes
            .checked_mul(height as usize)
            .is_some_and(|bytes| bytes <= 8 * 1024 * 1024)
}

#[cfg(test)]
mod tests {
    use super::{cpu_frame_layout_valid, CPU_FRAME_MAX_HEIGHT, CPU_FRAME_MAX_WIDTH};

    #[test]
    fn cpu_frame_layout_accepts_bounded_rgba_and_stride_padding() {
        assert!(cpu_frame_layout_valid(1280, 720, 5120, 5120 * 720));
        assert!(cpu_frame_layout_valid(640, 480, 2564, 2564 * 480));
    }

    #[test]
    fn cpu_frame_layout_rejects_oversized_truncated_and_invalid_frames() {
        assert!(!cpu_frame_layout_valid(
            CPU_FRAME_MAX_WIDTH + 1,
            720,
            5124,
            5124 * 720
        ));
        assert!(!cpu_frame_layout_valid(
            1280,
            CPU_FRAME_MAX_HEIGHT + 1,
            5120,
            5120 * 721
        ));
        assert!(!cpu_frame_layout_valid(640, 480, 2559, 2559 * 480));
        assert!(!cpu_frame_layout_valid(640, 480, 2560, 2560 * 480 - 1));
        assert!(!cpu_frame_layout_valid(0, 480, 0, 0));
    }
}

