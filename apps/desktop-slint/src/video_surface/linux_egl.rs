//! Linux-only EGL/OpenGL video texture interop.
use super::CpuVideoSink;
use crate::{profile_scope::Scope, AppWindow};
use gst::prelude::*;
use gst_gl::prelude::*;
use slint::ComponentHandle;
use std::sync::{atomic::{AtomicBool, Ordering}, Arc, Mutex};

pub fn install(
    app: &AppWindow,
    pipeline: &gst::Pipeline,
    bus_sender: futures::channel::mpsc::UnboundedSender<gst::Message>,
) -> Result<gst::Element, String> {
    let (mut sink, gpu_sink_error) = match SlintOpenGlSink::new() {
        Ok(sink) => (Some(sink), None),
        Err(error) => (None, Some(error)),
    };
    let weak = app.as_weak();
    let pipeline = pipeline.clone();
    let redraw_pending = Arc::new(AtomicBool::new(false));
    let (cpu_sink, cpu_sink_error) = match CpuVideoSink::new(app.as_weak()) {
        Ok(sink) => (Some(sink), None),
        Err(error) => (None, Some(error)),
    };
    let cpu_active = Arc::new(AtomicBool::new(false));
    let element = if let Some(sink) = &sink {
        sink.element()
    } else {
        let cpu_sink = cpu_sink.as_ref().ok_or_else(|| {
            format!(
                "GStreamer OpenGL sink unavailable: {}; CPU fallback unavailable: {}",
                gpu_sink_error.as_deref().unwrap_or("unknown error"),
                cpu_sink_error.as_deref().unwrap_or("unknown error")
            )
        })?;
        cpu_sink.activate(&pipeline, bus_sender.clone())?;
        cpu_active.store(true, Ordering::Release);
        app.set_playback_status(
            format!(
                "Using bounded CPU video fallback; GStreamer OpenGL sink unavailable: {}",
                gpu_sink_error.as_deref().unwrap_or("unknown error")
            )
            .into(),
        );
        cpu_sink.element()
    };
    pipeline.set_property("video-sink", &element);

    app.window()
        .set_rendering_notifier(move |state, graphics_api| match state {
            slint::RenderingState::RenderingSetup => {
                if cpu_active.load(Ordering::Acquire) {
                    return;
                }
                let Some(sink) = sink.as_mut() else {
                    return;
                };
                let weak = weak.clone();
                let weak_for_callback = weak.clone();
                let redraw_pending = redraw_pending.clone();
                let connected = sink.connect(
                    graphics_api,
                    &pipeline,
                    bus_sender.clone(),
                    Box::new(move || {
                        if redraw_pending.swap(true, Ordering::AcqRel) {
                            return;
                        }
                        let weak = weak_for_callback.clone();
                        let _ = weak.upgrade_in_event_loop(move |app| {
                            app.window().request_redraw();
                        });
                    }),
                );
                if let Err(error) = connected {
                    let fallback = cpu_sink
                        .as_ref()
                        .ok_or_else(|| cpu_sink_error.clone().unwrap_or_else(|| "CPU video fallback is unavailable".into()))
                        .and_then(|cpu_sink| cpu_sink.activate(&pipeline, bus_sender.clone()).map(|()| cpu_sink));
                    match fallback {
                        Ok(cpu_sink) => {
                            pipeline.set_property("video-sink", cpu_sink.element());
                            cpu_active.store(true, Ordering::Release);
                            if let Some(app) = weak.upgrade() {
                                app.set_playback_status(format!("Using bounded CPU video fallback: {error}").into());
                            }
                        }
                        Err(fallback_error) => {
                            if let Some(app) = weak.upgrade() {
                                app.set_playback_status(format!("Video renderer unavailable: {error}; CPU fallback failed: {fallback_error}").into());
                            }
                        }
                    }
                }
            }
            slint::RenderingState::RenderingTeardown => {
                if let Some(sink) = &sink {
                    sink.deactivate();
                }
                if let Some(app) = weak.upgrade() {
                    app.set_video_frame(slint::Image::default());
                }
            }
            slint::RenderingState::BeforeRendering => {
                redraw_pending.store(false, Ordering::Release);
                if let Some(frame) = sink.as_ref().and_then(SlintOpenGlSink::fetch_next_frame) {
                    if let Some(app) = weak.upgrade() {
                        app.set_video_frame(frame);
                    }
                }
            }
            _ => {}
        })
        .map_err(|error| format!("Could not install Slint video renderer: {error}"))?;

    Ok(element)
}

struct SlintOpenGlSink {
    appsink: gst_app::AppSink,
    glsink: gst::Element,
    next_frame: Arc<Mutex<Option<(Scope, gst_video::VideoInfo, gst::Buffer)>>>,
    current_frame: Mutex<Option<(Scope, gst_gl::GLVideoFrame<gst_gl::gl_video_frame::Readable>)>>,
    gst_gl_context: Option<gst_gl::GLContext>,
}

impl SlintOpenGlSink {
    fn new() -> Result<Self, String> {
        let appsink = gst_app::AppSink::builder()
            .caps(
                &gst_video::VideoCapsBuilder::new()
                    .features([gst_gl::CAPS_FEATURE_MEMORY_GL_MEMORY])
                    .format(gst_video::VideoFormat::Rgba)
                    .field("texture-target", "2D")
                    .field("pixel-aspect-ratio", gst::Fraction::new(1, 1))
                    .build(),
            )
            .enable_last_sample(false)
            .max_buffers(1u32)
            .build();
        let glsink = gst::ElementFactory::make("glsinkbin")
            .property("sink", &appsink)
            .build()
            .map_err(|error| format!("GStreamer glsinkbin is unavailable: {error}"))?;

        Ok(Self {
            appsink,
            glsink,
            next_frame: Default::default(),
            current_frame: Default::default(),
            gst_gl_context: None,
        })
    }

    fn element(&self) -> gst::Element {
        self.glsink.clone()
    }

    fn connect(
        &mut self,
        graphics_api: &slint::GraphicsAPI<'_>,
        pipeline: &gst::Pipeline,
        bus_sender: futures::channel::mpsc::UnboundedSender<gst::Message>,
        frame_ready: Box<dyn Fn() + Send>,
    ) -> Result<(), String> {
        let egl = match graphics_api {
            slint::GraphicsAPI::NativeOpenGL { get_proc_address } => {
                glutin_egl_sys::egl::Egl::load_with(|symbol| {
                    get_proc_address(&std::ffi::CString::new(symbol).expect("valid EGL symbol"))
                })
            }
            api => return Err(format!("Slint selected unsupported graphics API: {api:?}")),
        };

        let (context, display) = unsafe {
            let platform = gst_gl::GLPlatform::EGL;
            let native_display = egl.GetCurrentDisplay();
            if native_display.is_null() {
                return Err("Slint has no current EGL display".into());
            }
            let display = gst_gl_egl::GLDisplayEGL::with_egl_display(native_display as usize)
                .map_err(|error| format!("Could not wrap Slint EGL display: {error}"))?;
            let native_context = egl.GetCurrentContext();
            if native_context.is_null() {
                return Err("Slint has no current EGL context".into());
            }
            let context = gst_gl::GLContext::new_wrapped(
                &display,
                native_context as _,
                platform,
                gst_gl::GLContext::current_gl_api(platform).0,
            )
            .ok_or_else(|| "Could not wrap Slint OpenGL context".to_owned())?;
            (context, display)
        };
        context
            .activate(true)
            .map_err(|error| format!("Could not activate GStreamer OpenGL context: {error}"))?;
        context
            .fill_info()
            .map_err(|error| format!("Could not initialize GStreamer OpenGL context: {error}"))?;
        self.gst_gl_context = Some(context.clone());

        let bus = pipeline.bus().ok_or("GStreamer playbin has no bus")?;
        let context_for_bus = context.clone();
        bus.set_sync_handler(move |_, message| {
            match message.view() {
                gst::MessageView::NeedContext(request) => {
                    let kind = request.context_type();
                    if kind == *gst_gl::GL_DISPLAY_CONTEXT_TYPE {
                        if let Some(element) = message
                            .src()
                            .and_then(|source| source.downcast_ref::<gst::Element>())
                        {
                            let context = gst::Context::new(kind, true);
                            context.set_gl_display(&display);
                            element.set_context(&context);
                        }
                    } else if kind == "gst.gl.app_context" {
                        if let Some(element) = message
                            .src()
                            .and_then(|source| source.downcast_ref::<gst::Element>())
                        {
                            let mut context = gst::Context::new(kind, true);
                            context
                                .get_mut()
                                .expect("new context is writable")
                                .structure_mut()
                                .set("context", &context_for_bus);
                            element.set_context(&context);
                        }
                    }
                }
                _ => {
                    let _ = bus_sender.unbounded_send(message.to_owned());
                }
            }
            gst::BusSyncReply::Drop
        });

        let next_frame = self.next_frame.clone();
        self.appsink.set_callbacks(
            gst_app::AppSinkCallbacks::builder()
                .new_sample(move |appsink| {
                    let scope = Scope::capture();
                    let sample = appsink
                        .pull_sample()
                        .map_err(|_| gst::FlowError::Flushing)?;
                    let buffer = sample.buffer_owned().ok_or(gst::FlowError::Error)?;
                    let Some(memory) = (buffer.n_memory() > 0).then(|| buffer.peek_memory(0))
                    else {
                        return Err(gst::FlowError::Error);
                    };
                    let Some(memory) = memory.downcast_memory_ref::<gst_gl::GLBaseMemory>() else {
                        return Err(gst::FlowError::Error);
                    };
                    let context = memory.context().clone();
                    let mut buffer = buffer;
                    if let Some(meta) = buffer.meta::<gst_gl::GLSyncMeta>() {
                        meta.set_sync_point(&context);
                    } else {
                        let meta = gst_gl::GLSyncMeta::add(buffer.make_mut(), &context);
                        meta.set_sync_point(&context);
                    }
                    let Some(info) = sample
                        .caps()
                        .and_then(|caps| gst_video::VideoInfo::from_caps(caps).ok())
                    else {
                        return Err(gst::FlowError::NotNegotiated);
                    };
                    *next_frame.lock().expect("video mailbox poisoned") = Some((scope, info, buffer));
                    frame_ready();
                    Ok(gst::FlowSuccess::Ok)
                })
                .build(),
        );
        Ok(())
    }

    fn fetch_next_frame(&self) -> Option<slint::Image> {
        if let Some((scope, info, buffer)) = self.next_frame.lock().ok()?.take() {
            if scope.is_current() {
                let sync = buffer.meta::<gst_gl::GLSyncMeta>()?;
                sync.wait(self.gst_gl_context.as_ref()?);
                if let Ok(frame) = gst_gl::GLVideoFrame::from_buffer_readable(buffer, &info) {
                    *self.current_frame.lock().ok()? = Some((scope, frame));
                }
            }
        }
        let current = self.current_frame.lock().ok()?;
        let (scope, frame) = current.as_ref()?;
        if !scope.is_current() { return None; }
        let texture = frame.texture_id(0).ok()?.try_into().ok()?;
        Some(unsafe {
            slint::BorrowedOpenGLTextureBuilder::new_gl_2d_rgba_texture(
                texture,
                [frame.width(), frame.height()].into(),
            )
            .build()
        })
    }

    fn deactivate(&self) {
        if let Ok(mut frame) = self.current_frame.lock() {
            frame.take();
        }
        if let Ok(mut frame) = self.next_frame.lock() {
            frame.take();
        }
        if let Some(context) = &self.gst_gl_context {
            let _ = context.activate(false);
        }
    }
}
